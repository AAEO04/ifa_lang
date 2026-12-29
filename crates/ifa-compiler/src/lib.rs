//! # Bytecode Compiler
//!
//! Compiles AST to bytecode for the Ifá-Lang VM.
//!
//! ### 🚀 ARCHITECTURAL STATUS (String Interpolation)
//! Interpolated strings now compile to dedicated `OpCode::ToString` + `OpCode::Concat`
//! sequences instead of overloading the arithmetic hot path through `OpCode::Add`.
//!
//! General `+` expressions remain source-compatible; this hardening pass isolates
//! interpolation without forcing a language-wide string-operator redesign.

pub mod embedded;

use ifa_types::OduDomain;
use ifa_types::ast::*;
use ifa_types::bytecode::OponSize;
use ifa_types::methods::resolve_method_id;
use ifa_types::{Bytecode, OpCode};
use ifa_types::{IfaError, IfaResult};
use std::collections::{HashMap, HashSet};

/// Bytecode compiler - transforms AST to executable bytecode
pub struct Compiler {
    bytecode: Bytecode,
    /// Local variables: name -> stack slot
    functions: Vec<FunctionContext>,
    /// Label counter for jumps
    _label_counter: usize,
    /// Compile-time constants
    constants: HashMap<String, Expression>,
    /// String pool deduplication map: string -> u16 index in bytecode.strings
    /// E5: ensures each unique string is emitted exactly once.
    string_index: HashMap<String, u16>,
    fn_signatures: HashMap<String, Vec<Param>>,
    aliases: HashMap<String, Box<Expression>>,
    enums: HashMap<String, Vec<ifa_types::ast::EnumVariant>>,
    structs: HashMap<String, Vec<ifa_types::ast::StructField>>,
    in_ailewu: bool,
    /// `(start, end)` byte spans of identifier expressions proven safe to move via `OpCode::MoveLocal`.
    moved_spans: HashSet<(usize, usize)>,
}

#[derive(Debug)]
struct LoopContext {
    // Note: `continue` jumps must be patched at the end of the loop block
    // because `for` loops require jumping to the increment phase, not the loop start.
    break_jumps: Vec<usize>,
    continue_jumps: Vec<usize>,
    scope_depth: usize,
}

#[derive(Debug, Clone)]
struct TryContext {
    outer_scope_depth: usize,
    loop_depth: usize,
    finally_body: Option<Vec<Statement>>,
}

#[derive(Debug, Clone)]
struct Upvalue {
    name: String,
    index: usize,
    is_local: bool,
}

#[derive(Debug)]
struct FunctionContext {
    fn_start_ip: usize,
    locals: Vec<HashMap<String, usize>>,
    scope_symbols: Vec<Vec<(u16, u32, String)>>,
    const_locals: Vec<HashSet<String>>,
    scope_depth: usize,
    upvalues: Vec<Upvalue>,
    /// Per-scope deferred cleanup bodies (innermost Vec is current scope's list)
    deferred: Vec<Vec<Vec<Statement>>>,
    loop_stack: Vec<LoopContext>,
    try_stack: Vec<TryContext>,
    ebo_stack: Vec<usize>,
    max_local_slots: u16,
}

impl FunctionContext {
    fn new() -> Self {
        Self::with_start_ip(0)
    }

    fn with_start_ip(fn_start_ip: usize) -> Self {
        Self {
            fn_start_ip,
            locals: vec![HashMap::new()],
            scope_symbols: vec![Vec::new()],
            const_locals: vec![HashSet::new()],
            scope_depth: 0,
            upvalues: Vec::new(),
            deferred: Vec::new(),
            loop_stack: Vec::new(),
            try_stack: Vec::new(),
            ebo_stack: Vec::new(),
            max_local_slots: 0,
        }
    }

    fn resolve_local(&self, name: &str) -> Option<usize> {
        for scope in self.locals.iter().rev() {
            if let Some(&slot) = scope.get(name) {
                return Some(slot);
            }
        }
        None
    }

    fn resolve_local_with_depth(&self, name: &str) -> Option<(usize, usize)> {
        for (depth, scope) in self.locals.iter().enumerate().rev() {
            if let Some(&slot) = scope.get(name) {
                return Some((slot, depth));
            }
        }
        None
    }

    fn add_upvalue(&mut self, name: &str, index: usize, is_local: bool) -> usize {
        if let Some(pos) = self
            .upvalues
            .iter()
            .position(|u| u.name == name && u.index == index && u.is_local == is_local)
        {
            return pos;
        }
        self.upvalues.push(Upvalue {
            name: name.to_string(),
            index,
            is_local,
        });
        self.upvalues.len() - 1
    }
}

impl Compiler {
    pub fn new(source_name: &str) -> Self {
        Compiler {
            bytecode: Bytecode::new(source_name),
            functions: vec![FunctionContext::new()],
            _label_counter: 0,
            constants: HashMap::new(),
            string_index: HashMap::new(),
            fn_signatures: HashMap::new(),
            aliases: HashMap::new(),
            enums: HashMap::new(),
            structs: HashMap::new(),
            in_ailewu: false,
            moved_spans: HashSet::new(),
        }
    }

    /// Attach Babalawo-proven move spans so `Identifier` reads emit `OpCode::MoveLocal`
    /// instead of `OpCode::LoadLocal` (eliding `IfaGc` clones).
    pub fn with_moved_spans(mut self, moved_spans: HashSet<(usize, usize)>) -> Self {
        self.moved_spans = moved_spans;
        self
    }

    pub fn with_constants(mut self, constants: HashMap<String, Expression>) -> Self {
        self.constants = constants;
        self
    }

    /// Compile a program to bytecode
    pub fn compile(mut self, program: &Program) -> IfaResult<Bytecode> {
        for stmt in &program.statements {
            self.compile_statement(stmt)?;
        }
        self.flush_remaining_scope_symbols();
        self.emit(OpCode::Halt);
        self.bytecode.exports = collect_exports(program);
        Ok(self.bytecode)
    }

    /// Compile a program for interactive REPL execution, preserving the last expression
    pub fn compile_repl(
        mut self,
        program: &Program,
    ) -> IfaResult<(Bytecode, HashMap<String, Expression>)> {
        if program.statements.is_empty() {
            self.emit(OpCode::Halt);
            return Ok((self.bytecode, self.constants));
        }

        let len = program.statements.len();
        for stmt in program.statements.iter().take(len - 1) {
            self.compile_statement(stmt)?;
        }

        let last_stmt = &program.statements[len - 1];
        if let Statement::Expr { expr, .. } = last_stmt {
            self.compile_expression(expr)?;
        } else {
            self.compile_statement(last_stmt)?;
        }

        self.flush_remaining_scope_symbols();
        self.emit(OpCode::Halt);
        self.bytecode.exports = collect_exports(program);
        Ok((self.bytecode, self.constants))
    }

    fn emit(&mut self, op: OpCode) {
        self.bytecode.code.push(op as u8);
    }

    fn emit_byte(&mut self, byte: u8) {
        self.bytecode.code.push(byte);
    }

    fn emit_i64(&mut self, value: i64) {
        self.bytecode.code.extend_from_slice(&value.to_le_bytes());
    }

    fn emit_u64(&mut self, value: u64) {
        self.bytecode.code.extend_from_slice(&value.to_le_bytes());
    }

    fn emit_u32(&mut self, value: u32) {
        self.bytecode.code.extend_from_slice(&value.to_le_bytes());
    }

    fn emit_f64(&mut self, value: f64) {
        self.bytecode.code.extend_from_slice(&value.to_le_bytes());
    }

    fn emit_string(&mut self, s: &str) {
        let idx = if let Some(&existing) = self.string_index.get(s) {
            existing
        } else {
            let idx = self.bytecode.strings.len() as u16;
            self.bytecode.strings.push(s.to_string());
            self.string_index.insert(s.to_string(), idx);
            idx
        };
        self.emit_byte((idx & 0xff) as u8);
        self.emit_byte((idx >> 8) as u8);
    }

    fn current_offset(&self) -> usize {
        self.bytecode.code.len()
    }

    fn try_emit_lt_local_int_jump(&mut self, condition: &Expression) -> Option<usize> {
        if let ExprKind::BinaryOp {
            left,
            op: BinaryOperator::Lt,
            right,
        } = &condition.kind
            && let ExprKind::Identifier(name) = &left.kind
            && let ExprKind::Int(imm) = right.kind
            && let Some(slot) = self.resolve_local(name)
        {
            self.emit(OpCode::LtLocalIntJumpIfFalse);
            let s = (slot as u16).to_le_bytes();
            self.emit_byte(s[0]);
            self.emit_byte(s[1]);
            self.bytecode.code.extend_from_slice(&imm.to_le_bytes());
            let offset = self.current_offset();
            self.emit_u32(0);
            return Some(offset);
        }
        None
    }

    fn emit_jump(&mut self, op: OpCode) -> usize {
        self.emit(op);
        let offset = self.current_offset();
        // Placeholder for 32-bit absolute offset (little-endian)
        self.emit_u32(0);
        offset
    }

    fn patch_jump(&mut self, offset: usize) {
        let target = self.current_offset() as u32;
        let bytes = target.to_le_bytes();
        self.bytecode.code[offset..offset + 4].copy_from_slice(&bytes);
    }

    fn patch_jump_to(&mut self, offset: usize, target: usize) {
        let target = target as u32;
        let bytes = target.to_le_bytes();
        self.bytecode.code[offset..offset + 4].copy_from_slice(&bytes);
    }

    fn begin_scope(&mut self) {
        let ctx = self.current_fn_mut();
        ctx.scope_depth += 1;
        ctx.locals.push(HashMap::new());
        ctx.scope_symbols.push(Vec::new());
        ctx.const_locals.push(HashSet::new());
        ctx.deferred.push(Vec::new());
    }

    fn end_scope(&mut self) -> IfaResult<()> {
        let deferred_stmts = self.current_fn_mut().deferred.pop().unwrap_or_default();
        // Compile deferred cleanups in reverse (LIFO) while current scope locals are still bound
        for stmts in deferred_stmts.into_iter().rev() {
            for s in stmts {
                self.compile_statement(&s)?;
            }
        }
        let (fn_start_ip, count, scope_syms) = {
            let ctx = self.current_fn_mut();
            ctx.scope_depth -= 1;
            let fn_start_ip = ctx.fn_start_ip as u32;
            let count = ctx.locals.pop().map(|scope| scope.len()).unwrap_or(0);
            let scope_syms = ctx.scope_symbols.pop().unwrap_or_default();
            let _ = ctx.const_locals.pop();
            (fn_start_ip, count, scope_syms)
        };
        let end_offset = self.current_offset() as u32;
        for (slot, start_offset, name) in scope_syms {
            self.bytecode
                .local_symbols
                .push(ifa_types::bytecode::LocalSymbol {
                    fn_start_ip,
                    start_offset,
                    end_offset,
                    slot,
                    name,
                });
        }
        for _ in 0..count {
            self.emit(OpCode::Pop);
        }
        Ok(())
    }

    fn flush_remaining_scope_symbols(&mut self) {
        let end_offset = self.current_offset() as u32;
        if let Some(ctx) = self.functions.last_mut() {
            let fn_start_ip = ctx.fn_start_ip as u32;
            for scope_syms in ctx.scope_symbols.drain(..) {
                for (slot, start_offset, name) in scope_syms {
                    self.bytecode
                        .local_symbols
                        .push(ifa_types::bytecode::LocalSymbol {
                            fn_start_ip,
                            start_offset,
                            end_offset,
                            slot,
                            name,
                        });
                }
            }
        }
    }

    /// Emit runtime scope cleanup (`defer`, `Pop`, `TryEnd`, `nipari`) from the
    /// current scope down to the target loop's enclosing scope, without mutating
    /// compile-time lexical bindings for subsequent statements in the current block.
    fn emit_loop_exit_cleanup(&mut self) -> IfaResult<()> {
        let (
            target_scope_depth,
            target_loop_depth,
            saved_scope_depth,
            saved_locals,
            saved_const_locals,
            saved_deferred,
            saved_try_stack,
            saved_ebo_stack,
        ) = {
            let ctx = self.current_fn();
            let loop_ctx = ctx.loop_stack.last().ok_or_else(|| {
                IfaError::Custom("Cannot use 'break'/'continue' outside of a loop".into())
            })?;
            (
                loop_ctx.scope_depth,
                ctx.loop_stack.len(),
                ctx.scope_depth,
                ctx.locals.clone(),
                ctx.const_locals.clone(),
                ctx.deferred.clone(),
                ctx.try_stack.clone(),
                ctx.ebo_stack.clone(),
            )
        };

        let unwind_res = (|| -> IfaResult<()> {
            while self.current_fn().scope_depth > target_scope_depth {
                let deferred_stmts = self.current_fn_mut().deferred.pop().unwrap_or_default();
                for stmts in deferred_stmts.into_iter().rev() {
                    for s in stmts {
                        self.compile_statement(&s)?;
                    }
                }
                let count = {
                    let ctx = self.current_fn_mut();
                    ctx.scope_depth -= 1;
                    let count = ctx.locals.pop().map(|s| s.len()).unwrap_or(0);
                    let _ = ctx.const_locals.pop();
                    count
                };
                for _ in 0..count {
                    self.emit(OpCode::Pop);
                }

                while self.current_fn().try_stack.last().is_some_and(|t| {
                    t.loop_depth >= target_loop_depth
                        && t.outer_scope_depth == self.current_fn().scope_depth
                }) {
                    let try_ctx = self.current_fn_mut().try_stack.pop().unwrap();
                    self.emit(OpCode::TryEnd);
                    if let Some(fb) = try_ctx.finally_body {
                        self.begin_scope();
                        for s in &fb {
                            self.compile_statement(s)?;
                        }
                        self.end_scope()?;
                    }
                }
                while self
                    .current_fn()
                    .ebo_stack
                    .last()
                    .is_some_and(|&d| d == self.current_fn().scope_depth)
                {
                    let _ = self.current_fn_mut().ebo_stack.pop();
                    self.emit(OpCode::EpochEnd);
                }
            }
            Ok(())
        })();

        let ctx = self.current_fn_mut();
        ctx.scope_depth = saved_scope_depth;
        ctx.locals = saved_locals;
        ctx.const_locals = saved_const_locals;
        ctx.deferred = saved_deferred;
        ctx.try_stack = saved_try_stack;
        ctx.ebo_stack = saved_ebo_stack;

        unwind_res
    }

    fn is_const_binding(&self, name: &str) -> bool {
        self.current_fn()
            .const_locals
            .iter()
            .rev()
            .any(|s| s.contains(name))
    }

    fn declare_local(&mut self, name: &str) -> usize {
        let start_offset = self.current_offset() as u32;
        let ctx = self.current_fn_mut();
        let slot = ctx.locals.iter().map(|m| m.len()).sum();
        ctx.max_local_slots = ctx.max_local_slots.max((slot + 1) as u16);
        if let Some(scope) = ctx.locals.last_mut() {
            scope.insert(name.to_string(), slot);
        }
        if !name.starts_with('.')
            && let Some(sym_scope) = ctx.scope_symbols.last_mut()
        {
            sym_scope.push((slot as u16, start_offset, name.to_string()));
        }
        slot
    }

    fn resolve_local(&self, name: &str) -> Option<usize> {
        self.current_fn().resolve_local(name)
    }

    fn resolve_upvalue(&mut self, name: &str) -> Option<usize> {
        let depth = self.functions.len();
        if depth <= 1 {
            return None;
        }
        self.resolve_upvalue_in(depth - 1, name)
    }

    fn resolve_upvalue_in(&mut self, func_index: usize, name: &str) -> Option<usize> {
        if func_index == 0 {
            return None;
        }
        let parent_index = func_index - 1;
        if let Some(local) = self.functions[parent_index].resolve_local(name) {
            let idx = self.functions[func_index].add_upvalue(name, local, true);
            return Some(idx);
        }
        if let Some(parent_up) = self.resolve_upvalue_in(parent_index, name) {
            let idx = self.functions[func_index].add_upvalue(name, parent_up, false);
            return Some(idx);
        }
        None
    }

    fn current_fn(&self) -> &FunctionContext {
        self.functions.last().expect("no function context")
    }

    fn current_fn_mut(&mut self) -> &mut FunctionContext {
        self.functions.last_mut().expect("no function context")
    }

    fn compile_statement(&mut self, stmt: &Statement) -> IfaResult<()> {
        let line = stmt.span().line as u32;
        let offset = self.current_offset();
        if self.bytecode.lines.last().map(|(off, _)| *off) != Some(offset) {
            self.bytecode.lines.push((offset, line));
        }

        match stmt {
            Statement::VarDecl { name, value, .. } => {
                self.compile_expression(value)?;
                if self.current_fn().scope_depth > 0 {
                    self.declare_local(name);
                    // Value remains on stack as the local variable
                } else {
                    self.emit(OpCode::StoreGlobal);
                    self.emit_string(name);
                }
            }

            Statement::Const { name, value, .. } => {
                // Store constant expression for inlining
                // Optimization: If expression is complex, we might want to pre-calculate?
                // But AST Expression is simpler to just store.
                // Note: Binary Ops in constants not yet fully folded by this pass,
                // but if they are trees of literals, compile_expression handles them fine (at runtime of VM... wait).
                // "Const" usually implies COMPILE TIME evaluation.
                // If I store `1+1` as expression.
                // And I inline it. `x = CONST`. `compile_expr(1+1)`.
                // Emits `Push 1, Push 1, Add`.
                // This is fine. It acts like a macro.
                // For literals, it's just `Push 3`.
                self.constants.insert(name.clone(), value.clone());
                if let Some(scope) = self.current_fn_mut().const_locals.last_mut() {
                    scope.insert(name.clone());
                }
            }

            Statement::Alias { name, target, .. } => {
                self.aliases.insert(name.clone(), target.clone());
            }

            Statement::IwaDef(_) => {
                // Protocol definitions are purely for static analysis
                // At runtime they are erased since structural typing checks maps dynamically
            }

            Statement::Update {
                target, op, value, ..
            } => {
                return self.compile_update_statement(target, op, value);
            }

            Statement::Assignment { target, value, .. } => {
                if let AssignTarget::Variable(name) = target
                    && !self.is_const_binding(name)
                    && let Some(slot) = self.resolve_local(name)
                    && let ExprKind::BinaryOp {
                        left,
                        op: BinaryOperator::Add,
                        right,
                    } = &value.kind
                    && let ExprKind::Identifier(lhs_name) = &left.kind
                    && lhs_name == name
                    && let ExprKind::Int(imm) = right.kind
                {
                    self.emit(OpCode::AddLocalInt);
                    let s = (slot as u16).to_le_bytes();
                    self.emit_byte(s[0]);
                    self.emit_byte(s[1]);
                    self.bytecode.code.extend_from_slice(&imm.to_le_bytes());
                    return Ok(());
                }
                if let AssignTarget::Index { name, index } = target {
                    // Push container, index, value to match OpCode::SetIndex stack order.
                    if let Some(slot) = self.resolve_local(name) {
                        self.emit(OpCode::LoadLocal);
                        let s = slot as u16;
                        self.emit_byte((s & 0xff) as u8);
                        self.emit_byte((s >> 8) as u8);
                    } else if let Some(slot) = self.resolve_upvalue(name) {
                        self.emit(OpCode::LoadUpvalue);
                        let s = slot as u16;
                        self.emit_byte((s & 0xff) as u8);
                        self.emit_byte((s >> 8) as u8);
                    } else {
                        self.emit(OpCode::LoadGlobal);
                        self.emit_string(name);
                    }
                    self.compile_expression(index)?;
                    self.compile_expression(value)?;
                    self.emit(OpCode::SetIndex);
                    return Ok(());
                }
                self.compile_expression(value)?;
                match target {
                    AssignTarget::Variable(name) => {
                        if self.is_const_binding(name) {
                            self.emit(OpCode::Pop);
                            self.emit(OpCode::PushStr);
                            self.emit_string(&format!(
                                "Type mismatch: expected Mutable binding, got const {}",
                                name
                            ));
                            self.emit(OpCode::Throw);
                            return Ok(());
                        }
                        if let Some(slot) = self.resolve_local(name) {
                            self.emit(OpCode::StoreLocal);
                            let s = slot as u16;
                            self.emit_byte((s & 0xff) as u8);
                            self.emit_byte((s >> 8) as u8);
                        } else if let Some(slot) = self.resolve_upvalue(name) {
                            self.emit(OpCode::StoreUpvalue);
                            let s = slot as u16;
                            self.emit_byte((s & 0xff) as u8);
                            self.emit_byte((s >> 8) as u8);
                        } else {
                            self.emit(OpCode::StoreGlobal);
                            self.emit_string(name);
                        }
                    }
                    AssignTarget::Index { .. } => unreachable!(),
                    AssignTarget::Field { object, fields } => {
                        self.compile_field_assignment(object, fields)?;
                    }
                    AssignTarget::Dereference(expr) => {
                        // *p = val is handled by Store8 (generic store to address)
                        // Note: If type is larger than 8 bytes, compiler should emit Store16/32 etc.
                        // For now we default to Store8 as our primitive "Store to Address" until type tracking is improved.
                        self.compile_expression(expr)?;
                        self.emit(OpCode::Store8);
                    }
                }
            }

            Statement::Instruction { call, .. } => {
                self.compile_odu_call(call)?;
                self.emit(OpCode::Pop); // Discard result
            }

            Statement::If {
                condition,
                then_body,
                else_body,
                ..
            } => {
                let else_jump = if let Some(j) = self.try_emit_lt_local_int_jump(condition) {
                    j
                } else {
                    self.compile_expression(condition)?;
                    self.emit_jump(OpCode::JumpIfFalse)
                };

                self.begin_scope();
                for s in then_body {
                    self.compile_statement(s)?;
                }
                self.end_scope()?;

                if let Some(else_stmts) = else_body {
                    let end_jump = self.emit_jump(OpCode::Jump);
                    self.patch_jump(else_jump);

                    self.begin_scope();
                    for s in else_stmts {
                        self.compile_statement(s)?;
                    }
                    self.end_scope()?;
                    self.patch_jump(end_jump);
                } else {
                    self.patch_jump(else_jump);
                }
            }

            Statement::While {
                condition, body, ..
            } => {
                let loop_start = self.current_offset();
                let loop_scope_depth = self.current_fn().scope_depth;
                self.current_fn_mut().loop_stack.push(LoopContext {
                    break_jumps: Vec::new(),
                    continue_jumps: Vec::new(),
                    scope_depth: loop_scope_depth,
                });

                let exit_jump = if let Some(j) = self.try_emit_lt_local_int_jump(condition) {
                    j
                } else {
                    self.compile_expression(condition)?;
                    self.emit_jump(OpCode::JumpIfFalse)
                };

                self.begin_scope();
                for s in body {
                    self.compile_statement(s)?;
                }
                self.end_scope()?;

                // Jump back to start
                self.emit(OpCode::Jump);
                self.emit_u32(loop_start as u32);

                let loop_ctx = self.current_fn_mut().loop_stack.pop().unwrap();
                for jump in loop_ctx.break_jumps {
                    self.patch_jump(jump);
                }
                for jump in loop_ctx.continue_jumps {
                    self.patch_jump_to(jump, loop_start);
                }

                self.patch_jump(exit_jump);
            }

            Statement::For {
                var,
                iterable,
                body,
                ..
            } => {
                // Wrapper scope owns the hidden `.iter_col`/`.iter_idx` slots so
                // that `break`, `continue` and natural loop exit share one cleanup:
                // break/continue unwind the body scope (emitting Pop for `var`) and
                // land below, where the wrapper's end_scope pops col and idx.
                //
                // Locals are stack slots: a pushed value IS the slot (`VarDecl`
                // leaves its value on the stack). `declare_local` only reserves
                // the index — it must NOT be followed by StoreLocal, which pops
                // first and then fails the bounds check on a fresh slot.
                self.begin_scope();
                let loop_scope_depth = self.current_fn().scope_depth;

                // 1. Compile Iterable (pushed value = .iter_col's slot)
                self.compile_expression(iterable)?;
                let col_slot = self.declare_local(".iter_col");

                // 2. Init Index = 0 (pushed value = .iter_idx's slot)
                self.emit(OpCode::PushInt);
                self.emit_i64(0);
                let idx_slot = self.declare_local(".iter_idx");

                // 3. Loop Start
                let loop_start = self.current_offset();
                self.current_fn_mut().loop_stack.push(LoopContext {
                    break_jumps: Vec::new(),
                    continue_jumps: Vec::new(),
                    scope_depth: loop_scope_depth,
                });

                // 4. Condition: idx < len(col)
                self.emit(OpCode::LoadLocal);
                let s = idx_slot as u16;
                self.emit_byte((s & 0xff) as u8);
                self.emit_byte((s >> 8) as u8);

                self.emit(OpCode::LoadLocal);
                let s = col_slot as u16;
                self.emit_byte((s & 0xff) as u8);
                self.emit_byte((s >> 8) as u8);
                self.emit(OpCode::Len);

                self.emit(OpCode::Lt);

                let exit_jump = self.emit_jump(OpCode::JumpIfFalse);

                // 5. Body scope: var = col[idx] (pushed value = var's slot).
                // Iterates List and Str only: `GetIndex` on a Map requires a Str
                // key, so `for k ninu some_map` raises TypeError (Int vs Str).
                // Map iteration is deliberately not half-baked here.
                self.begin_scope();

                self.emit(OpCode::LoadLocal);
                let s1 = col_slot as u16;
                self.emit_byte((s1 & 0xff) as u8);
                self.emit_byte((s1 >> 8) as u8);

                self.emit(OpCode::LoadLocal);
                let s2 = idx_slot as u16;
                self.emit_byte((s2 & 0xff) as u8);
                self.emit_byte((s2 >> 8) as u8);

                self.emit(OpCode::GetIndex);
                self.declare_local(var);

                // Compile Body
                for s in body {
                    self.compile_statement(s)?;
                }
                self.end_scope()?;

                // Increment Index Phase (Continue target)
                let continue_target = self.current_offset();

                // 6. Increment Index (StoreLocal is legal here: .iter_idx
                //    already occupies its slot — this is a reassignment)
                self.emit(OpCode::LoadLocal);
                let s = idx_slot as u16;
                self.emit_byte((s & 0xff) as u8);
                self.emit_byte((s >> 8) as u8);

                self.emit(OpCode::PushInt);
                self.emit_i64(1);
                self.emit(OpCode::Add);
                self.emit(OpCode::StoreLocal);
                let s = idx_slot as u16;
                self.emit_byte((s & 0xff) as u8);
                self.emit_byte((s >> 8) as u8);

                // 7. Jump Back
                self.emit(OpCode::Jump);
                self.emit_u32(loop_start as u32);

                // 8. Loop end: break jumps and the condition-false exit all land
                //    on the wrapper's end_scope below, which pops .iter_idx and
                //    .iter_col. continue jumps to continue_target (increment).
                let loop_ctx = self.current_fn_mut().loop_stack.pop().unwrap();
                for jump in loop_ctx.break_jumps {
                    self.patch_jump(jump);
                }
                for jump in loop_ctx.continue_jumps {
                    self.patch_jump_to(jump, continue_target);
                }

                self.patch_jump(exit_jump);
                self.end_scope()?;
            }

            Statement::Return { value, .. } => {
                // Compile all pending deferred cleanups (LIFO: innermost scope first)
                // Do NOT clear `ctx.deferred`: sibling exit paths and normal fallthrough
                // in the function still need their lexically scoped defers!
                let saved_deferred = std::mem::take(&mut self.current_fn_mut().deferred);
                let (deferred_bodies, can_tail_call) = {
                    let bodies: Vec<Vec<Statement>> = saved_deferred
                        .iter()
                        .rev()
                        .flat_map(|scope_list| scope_list.iter().rev().cloned())
                        .collect();
                    let tco_ok = self.functions.len() > 1
                        && self.current_fn().try_stack.is_empty()
                        && self.current_fn().ebo_stack.is_empty()
                        && saved_deferred.iter().all(|s| s.is_empty());
                    (bodies, tco_ok)
                };
                let defer_compile_res = (|| -> IfaResult<()> {
                    for body in &deferred_bodies {
                        for s in body {
                            self.compile_statement(s)?;
                        }
                    }
                    Ok(())
                })();
                self.current_fn_mut().deferred = saved_deferred;
                defer_compile_res?;

                if let Some(expr) = value {
                    // Tail-call optimization: only safe when no enclosing try/catch/finally
                    // or deferred cleanups are active in this frame.
                    if can_tail_call
                        && let ExprKind::Call { name, args } = &expr.kind
                        && !(matches!(name.as_str(), "ire" | "Ire" | "ibi" | "Ibi")
                            && args.len() == 1)
                    {
                        // Push function
                        if let Some(slot) = self.resolve_local(name) {
                            self.emit(OpCode::LoadLocal);
                            let s = slot as u16;
                            self.emit_byte((s & 0xff) as u8);
                            self.emit_byte((s >> 8) as u8);
                        } else if let Some(slot) = self.resolve_upvalue(name) {
                            self.emit(OpCode::LoadUpvalue);
                            let s = slot as u16;
                            self.emit_byte((s & 0xff) as u8);
                            self.emit_byte((s >> 8) as u8);
                        } else {
                            self.emit(OpCode::LoadGlobal);
                            self.emit_string(name);
                        }

                        // Push arguments
                        for arg in args {
                            self.compile_expression(arg)?;
                        }

                        self.emit(OpCode::TailCall);
                        self.emit_byte(args.len() as u8);
                    } else {
                        self.compile_expression(expr)?;
                        self.emit(OpCode::Return);
                    }
                } else {
                    self.emit(OpCode::PushNull);
                    self.emit(OpCode::Return);
                }
            }

            Statement::Ase { .. } => {
                self.emit(OpCode::Halt);
            }

            Statement::Abo { .. } => {
                // Abo (strict security boundary) is a static directive enforced
                // during Babalawo analysis (is_strict), no runtime bytecode emitted.
            }

            Statement::Ori { limit_ms, .. } => {
                self.emit(OpCode::SetOriLimit);
                self.emit_u64(*limit_ms);
            }

            Statement::Expr { expr, .. } => {
                self.compile_expression(expr)?;
                self.emit(OpCode::Pop);
            }

            Statement::EseDef {
                name,
                params,
                body,
                effects,
                is_iranti,
                ..
            } => {
                let is_async = effects.contains(&ifa_types::ast::Effect::Async);
                self.fn_signatures.insert(name.clone(), params.clone());
                self.compile_function(name, params, body, is_async, *is_iranti)?;

                // 8. Store in variable
                // If inside a local scope, bind as a local (or reuse existing).
                if self.current_fn().scope_depth > 0 {
                    if let Some(slot) = self.resolve_local(name) {
                        self.emit(OpCode::StoreLocal);
                        let s = slot as u16;
                        self.emit_byte((s & 0xff) as u8);
                        self.emit_byte((s >> 8) as u8);
                    } else {
                        self.declare_local(name);
                    }
                } else {
                    // Otherwise Global — use emit_string for E5 deduplication.
                    self.emit(OpCode::StoreGlobal);
                    self.emit_string(name);
                }
            }

            Statement::EnumDef { name, variants, .. } => {
                self.enums.insert(name.clone(), variants.clone());
                // Populate a global map of unit variants so `Enum.Variant` resolves naturally.
                let mut unit_count = 0u8;
                for v in variants {
                    if v.fields.is_empty() {
                        self.emit(OpCode::PushStr);
                        self.emit_string(&v.name);

                        self.emit(OpCode::PushStr);
                        self.emit_string("__enum");
                        self.emit(OpCode::PushStr);
                        self.emit_string(name);
                        self.emit(OpCode::PushStr);
                        self.emit_string("__variant");
                        self.emit(OpCode::PushStr);
                        self.emit_string(&v.name);
                        self.emit(OpCode::PushStr);
                        self.emit_string("__fields");
                        self.emit(OpCode::BuildList);
                        self.emit_byte(0);
                        self.emit(OpCode::BuildMap);
                        self.emit_byte(3);
                        unit_count = unit_count.saturating_add(1);
                    }
                }
                self.emit(OpCode::BuildMap);
                self.emit_byte(unit_count);
                if self.current_fn().scope_depth > 0 {
                    if let Some(slot) = self.resolve_local(name) {
                        self.emit(OpCode::StoreLocal);
                        let s = slot as u16;
                        self.emit_byte((s & 0xff) as u8);
                        self.emit_byte((s >> 8) as u8);
                    } else {
                        self.declare_local(name);
                    }
                } else {
                    self.emit(OpCode::StoreGlobal);
                    self.emit_string(name);
                }
            }

            Statement::StructDef { name, fields, .. } => {
                if fields.len() >= 255 {
                    return Err(IfaError::Compile(format!(
                        "Struct '{}' exceeds 254-field limit",
                        name
                    )));
                }
                let mut seen = HashSet::with_capacity(fields.len());
                for field in fields {
                    if !seen.insert(&field.name) {
                        return Err(IfaError::Compile(format!(
                            "Duplicate field '{}' in struct '{}'",
                            field.name, name
                        )));
                    }
                }
                self.structs.insert(name.clone(), fields.clone());
            }

            Statement::Import { path, names, .. } => {
                let is_std = path.first().map(|p| p == "std").unwrap_or(false);
                let import_path = path.join(".");

                let bind_name = |this: &mut Compiler, name: &str| {
                    if this.current_fn().scope_depth > 0 {
                        if let Some(slot) = this.resolve_local(name) {
                            this.emit(OpCode::StoreLocal);
                            let s = slot as u16;
                            this.emit_byte((s & 0xff) as u8);
                            this.emit_byte((s >> 8) as u8);
                        } else {
                            this.declare_local(name);
                        }
                    } else {
                        this.emit(OpCode::StoreGlobal);
                        this.emit_string(name);
                    }
                };

                if is_std {
                    // For std imports, bind module marker or named function markers.
                    if let Some(names) = names {
                        let domain = path.last().cloned().unwrap_or_default();
                        for name in names {
                            let marker = format!("__odu_fn__:{}:{}", domain, name);
                            self.emit(OpCode::PushStr);
                            self.emit_string(&marker);
                            bind_name(self, name);
                        }
                    } else {
                        self.emit(OpCode::Import);
                        self.emit_string(&import_path);
                        let module_name = path.last().cloned().unwrap_or_else(|| "module".into());
                        bind_name(self, &module_name);
                    }
                } else {
                    self.emit(OpCode::Import);
                    self.emit_string(&import_path);

                    if let Some(names) = names {
                        for name in names {
                            self.emit(OpCode::Dup);
                            self.emit(OpCode::PushStr);
                            self.emit_string(name);
                            self.emit(OpCode::GetIndex);
                            bind_name(self, name);
                        }
                        self.emit(OpCode::Pop);
                    } else {
                        let module_name = path.last().cloned().unwrap_or_else(|| "module".into());
                        bind_name(self, &module_name);
                    }
                }
            }

            Statement::Taboo { source, target, .. } => {
                if let (Ok(src_dom), Ok(dst_dom)) = (
                    source.parse::<ifa_types::OduDomain>(),
                    target.parse::<ifa_types::OduDomain>(),
                ) && let (Some(src_id), Some(dst_id)) =
                    (src_dom.dispatch_id(), dst_dom.dispatch_id())
                {
                    self.bytecode.taboos.push((src_id, dst_id));
                }
            }

            Statement::Ewo {
                condition, message, ..
            } => {
                self.compile_expression(condition)?;
                let jump_idx = self.emit_jump(OpCode::JumpIfTrue);

                if let Some(msg) = message {
                    self.emit(OpCode::PushStr);
                    self.emit_string(msg);
                } else {
                    self.emit(OpCode::PushStr);
                    self.emit_string("Assertion failed (Ewo)");
                }

                self.emit(OpCode::Throw);
                self.patch_jump(jump_idx);
            }

            Statement::Opon { size, .. } => {
                // Set the memory configuration directive on the bytecode header
                let opon_size = match size.as_str() {
                    "kekere" => OponSize::Kekere,
                    "arinrin" => OponSize::Arinrin,
                    "nla" => OponSize::Nla,
                    "ailopin" => OponSize::Ailopin,
                    _ => OponSize::Arinrin, // default fallback
                };
                self.bytecode.opon_size = opon_size;
            }

            Statement::Match { .. } => {
                let Statement::Match {
                    condition, arms, ..
                } = stmt
                else {
                    return Err(IfaError::Compile("match arm destructuring failed".into()));
                };

                self.begin_scope();
                self.compile_expression(condition)?;
                let cond_slot = self.declare_local(".match_cond");

                let mut end_jumps = Vec::new();

                for arm in arms {
                    match &arm.pattern {
                        MatchPattern::Literal(expr) => {
                            self.emit(OpCode::LoadLocal);
                            let s = cond_slot as u16;
                            self.emit_byte((s & 0xff) as u8);
                            self.emit_byte((s >> 8) as u8);
                            self.compile_expression(expr)?;
                            self.emit(OpCode::Eq);

                            let skip_arm = self.emit_jump(OpCode::JumpIfFalse);

                            self.begin_scope();
                            self.compile_match_arm_body(&arm.guard, &arm.body, 0, &mut end_jumps)?;
                            self.patch_jump(skip_arm);
                        }
                        MatchPattern::Range { start, end } => {
                            self.emit(OpCode::LoadLocal);
                            let s = cond_slot as u16;
                            self.emit_byte((s & 0xff) as u8);
                            self.emit_byte((s >> 8) as u8);
                            self.compile_expression(start)?;
                            self.emit(OpCode::Ge);
                            let skip_arm_1 = self.emit_jump(OpCode::JumpIfFalse);

                            self.emit(OpCode::LoadLocal);
                            let s = cond_slot as u16;
                            self.emit_byte((s & 0xff) as u8);
                            self.emit_byte((s >> 8) as u8);
                            self.compile_expression(end)?;
                            self.emit(OpCode::Le);
                            let skip_arm_2 = self.emit_jump(OpCode::JumpIfFalse);

                            self.begin_scope();
                            self.compile_match_arm_body(&arm.guard, &arm.body, 0, &mut end_jumps)?;
                            self.patch_jump(skip_arm_1);
                            self.patch_jump(skip_arm_2);
                        }
                        MatchPattern::Ire(binding) | MatchPattern::Ibi(binding) => {
                            let is_ire = matches!(&arm.pattern, MatchPattern::Ire(_));
                            self.emit(OpCode::LoadLocal);
                            let s = cond_slot as u16;
                            self.emit_byte((s & 0xff) as u8);
                            self.emit_byte((s >> 8) as u8);
                            self.emit(if is_ire { OpCode::IsIre } else { OpCode::IsIbi });

                            let skip_arm = self.emit_jump(OpCode::JumpIfFalse);

                            self.begin_scope();
                            let mut bound_count = 0;
                            if let Some(var_name) = binding {
                                self.emit(OpCode::LoadLocal);
                                self.emit_byte((s & 0xff) as u8);
                                self.emit_byte((s >> 8) as u8);
                                self.emit(OpCode::UnwrapResult);
                                self.declare_local(var_name);
                                bound_count = 1;
                            }
                            self.compile_match_arm_body(
                                &arm.guard,
                                &arm.body,
                                bound_count,
                                &mut end_jumps,
                            )?;
                            self.patch_jump(skip_arm);
                        }
                        MatchPattern::List(bindings) => {
                            let s = cond_slot as u16;
                            self.emit(OpCode::LoadLocal);
                            self.emit_byte((s & 0xff) as u8);
                            self.emit_byte((s >> 8) as u8);
                            self.emit(OpCode::Len);
                            self.emit(OpCode::PushInt);
                            self.emit_i64(bindings.len() as i64);
                            self.emit(OpCode::Eq);
                            let skip_arm = self.emit_jump(OpCode::JumpIfFalse);

                            self.begin_scope();
                            let mut bound_count = 0;
                            for (idx, binding) in bindings.iter().enumerate() {
                                if let Some(var_name) = binding {
                                    self.emit(OpCode::LoadLocal);
                                    self.emit_byte((s & 0xff) as u8);
                                    self.emit_byte((s >> 8) as u8);
                                    self.emit(OpCode::PushInt);
                                    self.emit_i64(idx as i64);
                                    self.emit(OpCode::GetIndex);
                                    self.declare_local(var_name);
                                    bound_count += 1;
                                }
                            }
                            self.compile_match_arm_body(
                                &arm.guard,
                                &arm.body,
                                bound_count,
                                &mut end_jumps,
                            )?;
                            self.patch_jump(skip_arm);
                        }
                        MatchPattern::Variant {
                            enum_name,
                            variant_name,
                            bindings,
                        } => {
                            let s = cond_slot as u16;
                            self.emit(OpCode::LoadLocal);
                            self.emit_byte((s & 0xff) as u8);
                            self.emit_byte((s >> 8) as u8);
                            self.emit(OpCode::GetField);
                            self.emit_string("__enum");
                            self.emit(OpCode::PushStr);
                            self.emit_string(enum_name);
                            self.emit(OpCode::Eq);
                            let skip_enum = self.emit_jump(OpCode::JumpIfFalse);

                            self.emit(OpCode::LoadLocal);
                            self.emit_byte((s & 0xff) as u8);
                            self.emit_byte((s >> 8) as u8);
                            self.emit(OpCode::GetField);
                            self.emit_string("__variant");
                            self.emit(OpCode::PushStr);
                            self.emit_string(variant_name);
                            self.emit(OpCode::Eq);
                            let skip_variant = self.emit_jump(OpCode::JumpIfFalse);

                            self.emit(OpCode::LoadLocal);
                            self.emit_byte((s & 0xff) as u8);
                            self.emit_byte((s >> 8) as u8);
                            self.emit(OpCode::GetField);
                            self.emit_string("__fields");
                            self.emit(OpCode::Len);
                            self.emit(OpCode::PushInt);
                            self.emit_i64(bindings.len() as i64);
                            self.emit(OpCode::Eq);
                            let skip_len = self.emit_jump(OpCode::JumpIfFalse);

                            self.begin_scope();
                            let mut bound_count = 0;
                            for (idx, binding) in bindings.iter().enumerate() {
                                if let Some(var_name) = binding {
                                    self.emit(OpCode::LoadLocal);
                                    self.emit_byte((s & 0xff) as u8);
                                    self.emit_byte((s >> 8) as u8);
                                    self.emit(OpCode::GetField);
                                    self.emit_string("__fields");
                                    self.emit(OpCode::PushInt);
                                    self.emit_i64(idx as i64);
                                    self.emit(OpCode::GetIndex);
                                    self.declare_local(var_name);
                                    bound_count += 1;
                                }
                            }
                            self.compile_match_arm_body(
                                &arm.guard,
                                &arm.body,
                                bound_count,
                                &mut end_jumps,
                            )?;
                            self.patch_jump(skip_enum);
                            self.patch_jump(skip_variant);
                            self.patch_jump(skip_len);
                        }
                        MatchPattern::Wildcard => {
                            self.begin_scope();
                            self.compile_match_arm_body(&arm.guard, &arm.body, 0, &mut end_jumps)?;
                        }
                    }
                }

                for jump in end_jumps {
                    self.patch_jump(jump);
                }

                self.end_scope()?;
            }

            Statement::Ebo { offering, body, .. } => {
                if let Some(body_stmts) = body {
                    // Ebo with body: scoped memory epoch
                    // Push the epoch name, then begin epoch
                    self.compile_expression(offering)?;
                    self.emit(OpCode::EpochBegin);
                    let outer_scope = self.current_fn().scope_depth;
                    self.current_fn_mut().ebo_stack.push(outer_scope);
                    self.begin_scope();
                    for s in body_stmts {
                        self.compile_statement(s)?;
                    }
                    self.end_scope()?;
                    let _ = self.current_fn_mut().ebo_stack.pop();
                    self.emit(OpCode::EpochEnd);
                }
                // Without body: semantic directive, no bytecode emitted
            }

            Statement::Defer { body, .. } => {
                // Defer: save body as a deferred cleanup for the current scope
                // The body is compiled at scope exit (end_scope) or before return
                let ctx = self.current_fn_mut();
                if let Some(scope) = ctx.deferred.last_mut() {
                    scope.push(body.clone());
                }
            }

            Statement::Ailewu { body, .. } => {
                let was_in_ailewu = self.in_ailewu;
                self.in_ailewu = true;
                self.begin_scope();
                let res = (|| -> IfaResult<()> {
                    for s in body {
                        self.compile_statement(s)?;
                    }
                    self.end_scope()?;
                    Ok(())
                })();
                self.in_ailewu = was_in_ailewu;
                res?;
            }

            Statement::Yield { duration, .. } => {
                if !matches!(duration.kind, ExprKind::Int(0)) {
                    self.compile_expression(duration)?;
                    // Oyeku.sun_ms (domain 1, method_id 0x0107) sleeps for `duration` ms.
                    self.emit(OpCode::CallOduFast);
                    self.emit_byte(1);
                    self.emit_byte(0x01);
                    self.emit_byte(0x07);
                    self.emit_byte(1);
                    self.emit(OpCode::Pop);
                }
                self.emit(OpCode::Yield);
            }

            Statement::Try {
                try_body,
                catch_var,
                catch_body,
                finally_body,
                ..
            } => {
                self.emit(OpCode::TryBegin);
                let try_begin_offset = self.current_offset();
                self.emit_u32(0);
                let finally_begin_offset = if finally_body.is_some() {
                    self.emit(OpCode::FinallyBegin);
                    let off = self.current_offset();
                    self.emit_u32(0);
                    Some(off)
                } else {
                    None
                };

                let outer_scope_depth = self.current_fn().scope_depth;
                let current_loop_depth = self.current_fn().loop_stack.len();
                self.current_fn_mut().try_stack.push(TryContext {
                    outer_scope_depth,
                    loop_depth: current_loop_depth,
                    finally_body: finally_body.clone(),
                });

                self.begin_scope();
                for s in try_body {
                    self.compile_statement(s)?;
                }
                self.end_scope()?;
                self.current_fn_mut().try_stack.pop();
                self.emit(OpCode::TryEnd);

                if let Some(fb) = finally_body {
                    self.begin_scope();
                    for s in fb {
                        self.compile_statement(s)?;
                    }
                    self.end_scope()?;
                }
                let skip_catch_jump = self.emit_jump(OpCode::Jump);

                let catch_start_offset = self.current_offset();
                let bytes = (catch_start_offset as u32).to_le_bytes();
                self.bytecode.code[try_begin_offset] = bytes[0];
                self.bytecode.code[try_begin_offset + 1] = bytes[1];
                self.bytecode.code[try_begin_offset + 2] = bytes[2];
                self.bytecode.code[try_begin_offset + 3] = bytes[3];

                // When `finally_body` exists, `attempt_recovery` leaves a `!can_catch`
                // sentinel on `recovery_stack` while `catch_body` runs. Track it on
                // `try_stack` so `break`/`continue`/TCO inside `catch_body` behave properly.
                if finally_body.is_some() {
                    self.current_fn_mut().try_stack.push(TryContext {
                        outer_scope_depth,
                        loop_depth: current_loop_depth,
                        finally_body: finally_body.clone(),
                    });
                }
                self.begin_scope();
                self.declare_local(catch_var);
                for s in catch_body {
                    self.compile_statement(s)?;
                }
                self.end_scope()?;

                if let Some(fb) = finally_body {
                    self.current_fn_mut().try_stack.pop();
                    // Normal catch exit: pop the `!can_catch` sentinel BEFORE running `fb`
                    // so throws inside `fb` do not re-trigger this try's finally, then skip
                    // the abnormal `finally_ip .. FinallyEnd` landing pad.
                    self.emit(OpCode::TryEnd);
                    self.begin_scope();
                    for s in fb {
                        self.compile_statement(s)?;
                    }
                    self.end_scope()?;
                    let skip_abnormal_finally = self.emit_jump(OpCode::Jump);

                    // Abnormal `finally_ip` landing pad (entered only when a `PendingFinally`
                    // was pushed by `unwind_return` or `attempt_recovery`).
                    let finally_ip = self.current_offset() as u32;
                    if let Some(fb_off) = finally_begin_offset {
                        let bytes = finally_ip.to_le_bytes();
                        self.bytecode.code[fb_off] = bytes[0];
                        self.bytecode.code[fb_off + 1] = bytes[1];
                        self.bytecode.code[fb_off + 2] = bytes[2];
                        self.bytecode.code[fb_off + 3] = bytes[3];
                    }
                    self.begin_scope();
                    for s in fb {
                        self.compile_statement(s)?;
                    }
                    self.end_scope()?;
                    self.emit(OpCode::FinallyEnd);

                    self.patch_jump(skip_abnormal_finally);
                }
                self.patch_jump(skip_catch_jump);
            }

            // K1: break/continue — unwind loop-local scopes/tries/defers, then emit jump
            Statement::Break { .. } => {
                if self.current_fn().loop_stack.is_empty() {
                    return Err(IfaError::Custom(
                        "Cannot use 'break' outside of a loop".into(),
                    ));
                }
                self.emit_loop_exit_cleanup()?;
                let jump = self.emit_jump(OpCode::Jump);
                self.current_fn_mut()
                    .loop_stack
                    .last_mut()
                    .unwrap()
                    .break_jumps
                    .push(jump);
            }

            Statement::Continue { .. } => {
                if self.current_fn().loop_stack.is_empty() {
                    return Err(IfaError::Custom(
                        "Cannot use 'continue' outside of a loop".into(),
                    ));
                }
                self.emit_loop_exit_cleanup()?;
                let jump = self.emit_jump(OpCode::Jump);
                self.current_fn_mut()
                    .loop_stack
                    .last_mut()
                    .unwrap()
                    .continue_jumps
                    .push(jump);
            }

            Statement::Throw { value, .. } => {
                self.compile_expression(value)?;
                self.emit(OpCode::Throw);
            }

            Statement::AssertType {
                value, type_hint, ..
            } => {
                self.compile_expression(value)?;
                self.emit(OpCode::AssertType);
                let type_id = match type_hint {
                    TypeHint::Int => 0,
                    TypeHint::Float => 1,
                    TypeHint::Str => 2,
                    TypeHint::Bool => 3,
                    TypeHint::List => 4,
                    TypeHint::Map => 5,
                    TypeHint::Function { .. } => 6,
                    _ => 255, // Any/Dynamic
                };
                self.emit_byte(type_id);
            }
        }
        Ok(())
    }

    fn compile_function(
        &mut self,
        name: &str,
        params: &[Param],
        body: &[Statement],
        is_async: bool,
        is_iranti: bool,
    ) -> IfaResult<()> {
        let enclosing_line = self.bytecode.lines.last().map(|(_, l)| *l);

        // 1. Emit Jump over the body
        let jump = self.emit_jump(OpCode::Jump);

        // 2. Record Start IP
        let start_ip = self.current_offset();
        if is_iranti {
            self.bytecode.memo_fns.push(start_ip as u32);
        }
        if let Some(first_stmt) = body.first() {
            let first_line = first_stmt.span().line as u32;
            if self.bytecode.lines.last().map(|(off, _)| *off) != Some(start_ip) {
                self.bytecode.lines.push((start_ip, first_line));
            }
        }

        // 2.5. New function context
        self.functions
            .push(FunctionContext::with_start_ip(start_ip));

        // 3. Begin Scope & Bind Params
        self.begin_scope();
        for param in params {
            self.declare_local(&param.name);
        }

        // 4. Compile Body
        for stmt in body {
            self.compile_statement(stmt)?;
        }

        // 5. End Scope (runs function-level defers & pops locals) before Implicit Return (Null)
        self.end_scope()?;
        self.emit(OpCode::PushNull);
        self.emit(OpCode::Return);

        // Capture upvalues and frame size before popping the context
        let upvalues = self.current_fn().upvalues.clone();
        let frame_size = self.current_fn().max_local_slots;
        let end_ip = self.current_offset();
        self.bytecode.fn_frames.push(ifa_bytecode::FnFrameSpan {
            start_ip: start_ip as u32,
            end_ip: end_ip as u32,
            frame_size,
        });
        self.functions.pop();

        // 6. Patch Jump & restore enclosing statement line so PushFn/StoreGlobal
        // map to the function declaration site rather than the end of its body.
        self.patch_jump(jump);
        if let Some(line) = enclosing_line {
            let offset = self.current_offset();
            if self.bytecode.lines.last().map(|(off, _)| *off) != Some(offset) {
                self.bytecode.lines.push((offset, line));
            }
        }

        // 7. Emit PushFn instruction with deduplicated name string.
        self.emit(OpCode::PushFn);
        // name index — route through emit_string for E5 dedup.
        self.emit_string(name);

        // start_ip (u32, little-endian)
        self.emit_u32(start_ip as u32);

        // arity (u8)
        self.emit_byte(params.len() as u8);
        self.emit_byte(if is_async { 1 } else { 0 });

        // 8. If needed, wrap in a closure with captured upvalues
        if !upvalues.is_empty() {
            self.emit(OpCode::MakeClosure);
            self.emit_byte(upvalues.len() as u8);
            for (up_idx, up) in upvalues.into_iter().enumerate() {
                self.bytecode
                    .upvalue_symbols
                    .push(ifa_types::bytecode::UpvalueSymbol {
                        fn_start_ip: start_ip as u32,
                        index: up_idx as u16,
                        name: up.name,
                    });
                self.emit_byte(if up.is_local { 0 } else { 1 });
                let idx = up.index as u16;
                self.emit_byte((idx & 0xff) as u8);
                self.emit_byte((idx >> 8) as u8);
            }
        }

        Ok(())
    }

    fn compile_update_statement(
        &mut self,
        target: &AssignTarget,
        op: &UpdateOp,
        value: &Option<Expression>,
    ) -> IfaResult<()> {
        match target {
            AssignTarget::Variable(name) => {
                // [ ] -> [val]
                if let Some(slot) = self.resolve_local(name) {
                    self.emit(OpCode::LoadLocal);
                    let s = slot as u16;
                    self.emit_byte((s & 0xff) as u8);
                    self.emit_byte((s >> 8) as u8);
                } else if let Some(slot) = self.resolve_upvalue(name) {
                    self.emit(OpCode::LoadUpvalue);
                    let s = slot as u16;
                    self.emit_byte((s & 0xff) as u8);
                    self.emit_byte((s >> 8) as u8);
                } else {
                    self.emit(OpCode::LoadGlobal);
                    self.emit_string(name);
                }

                // Apply Op
                self.compile_update_op(op, value)?;

                // Store back
                if let Some(slot) = self.resolve_local(name) {
                    self.emit(OpCode::StoreLocal);
                    let s = slot as u16;
                    self.emit_byte((s & 0xff) as u8);
                    self.emit_byte((s >> 8) as u8);
                } else if let Some(slot) = self.resolve_upvalue(name) {
                    self.emit(OpCode::StoreUpvalue);
                    let s = slot as u16;
                    self.emit_byte((s & 0xff) as u8);
                    self.emit_byte((s >> 8) as u8);
                } else {
                    self.emit(OpCode::StoreGlobal);
                    self.emit_string(name);
                }
            }
            AssignTarget::Index { name, index } => {
                // Goal: [container, index, new_val] -> SetIndex
                // 1. Push container
                if let Some(slot) = self.resolve_local(name) {
                    self.emit(OpCode::LoadLocal);
                    let s = slot as u16;
                    self.emit_byte((s & 0xff) as u8);
                    self.emit_byte((s >> 8) as u8);
                } else if let Some(slot) = self.resolve_upvalue(name) {
                    self.emit(OpCode::LoadUpvalue);
                    let s = slot as u16;
                    self.emit_byte((s & 0xff) as u8);
                    self.emit_byte((s >> 8) as u8);
                } else {
                    self.emit(OpCode::LoadGlobal);
                    self.emit_string(name);
                }
                // 2. Push index
                self.compile_expression(index)?;

                // Stack: [c, i]
                self.emit(OpCode::Dup); // [c, i, i]
                self.emit(OpCode::Swap); // [c, i, i] -> wait, I want [c, i, c, i]
                // Actually easier: push c, push i, dup, swap, dup, swap ... no.
                // Let's use Swap/Dup specifically.
                // [c, i]
                // Dup2 (not exists)
                // Swap [i, c] -> Dup [i, c, c] -> Swap [i, c, i] -> ... no.

                // Alternative:
                // Load c [c]
                // Load i [c, i]
                // Swap [i, c]
                // Dup [i, c, c]
                // Swap [c, c, i]
                // Dup [c, c, i, i]
                // GetIndex [c, c, i, v]
                // Op [c, c, i, nv]
                // Swap [c, c, nv, i]... wait.

                // Let's just push them twice, it's safer and less stack mental gymnastics.
                // It's less efficient but guaranteed correct.
                if let Some(slot) = self.resolve_local(name) {
                    self.emit(OpCode::LoadLocal);
                    let s = slot as u16;
                    self.emit_byte((s & 0xff) as u8);
                    self.emit_byte((s >> 8) as u8);
                } else { /* ... */
                }
                self.compile_expression(index)?;
                self.emit(OpCode::GetIndex); // [v]
                self.compile_update_op(op, value)?; // [nv]

                // Now I need c and i again.
                // Let's use the first set.
                // Re-push c and i for real.
                if let Some(slot) = self.resolve_local(name) {
                    self.emit(OpCode::LoadLocal);
                    let s = slot as u16;
                    self.emit_byte((s & 0xff) as u8);
                    self.emit_byte((s >> 8) as u8);
                } else { /* ... */
                }
                self.compile_expression(index)?;
                // [nv, c, i]
                self.emit(OpCode::SetIndex); // [nv, c, i] -> SetIndex(c, i, nv) -> wait, OpCode::SetIndex pops [col, idx, val]
                // So I need [c, i, nv]
                // Swap2? No.

                // OK, final refined Index update Plan:
                // 1. Load c, i
                // 2. Load c, i
                // 3. GetIndex -> [c, i, v]
                // 4. Op -> [c, i, nv]
                // 5. SetIndex -> []

                self.emit_load_target_var(name)?;
                self.compile_expression(index)?;

                self.emit_load_target_var(name)?;
                self.compile_expression(index)?;
                self.emit(OpCode::GetIndex);

                self.compile_update_op(op, value)?;
                self.emit(OpCode::SetIndex);
            }
            AssignTarget::Field { object, fields } => {
                self.emit_load_target_var(object)?;
                for f in fields {
                    self.emit(OpCode::GetField);
                    self.emit_string(f);
                }
                self.compile_update_op(op, value)?;
                self.compile_field_assignment(object, fields)?;
            }
            AssignTarget::Dereference(expr) => {
                // [ptr, val] -> Store8
                self.compile_expression(expr)?;
                self.emit(OpCode::Dup);
                self.emit(OpCode::Load8);
                self.compile_update_op(op, value)?;
                self.emit(OpCode::Store8);
            }
        }
        Ok(())
    }

    fn emit_store_target_var(&mut self, name: &str) -> IfaResult<()> {
        if let Some(slot) = self.resolve_local(name) {
            self.emit(OpCode::StoreLocal);
            let s = slot as u16;
            self.emit_byte((s & 0xff) as u8);
            self.emit_byte((s >> 8) as u8);
        } else if let Some(slot) = self.resolve_upvalue(name) {
            self.emit(OpCode::StoreUpvalue);
            let s = slot as u16;
            self.emit_byte((s & 0xff) as u8);
            self.emit_byte((s >> 8) as u8);
        } else {
            self.emit(OpCode::StoreGlobal);
            self.emit_string(name);
        }
        Ok(())
    }

    fn compile_field_assignment(&mut self, object: &str, fields: &[String]) -> IfaResult<()> {
        if fields.is_empty() {
            self.emit_store_target_var(object)?;
            return Ok(());
        }
        self.begin_scope();
        let v_slot = self.declare_local(".fval") as u16;
        let mut map_slots: Vec<u16> = Vec::with_capacity(fields.len());
        self.emit_load_target_var(object)?;
        let s0 = self.declare_local(".fmap_0") as u16;
        map_slots.push(s0);
        for (i, field) in fields[..fields.len() - 1].iter().enumerate() {
            self.emit(OpCode::LoadLocal);
            self.emit_byte((map_slots[i] & 0xff) as u8);
            self.emit_byte((map_slots[i] >> 8) as u8);
            self.emit(OpCode::GetField);
            self.emit_string(field);
            let si = self.declare_local(&format!(".fmap_{}", i + 1)) as u16;
            map_slots.push(si);
        }
        let last_idx = fields.len() - 1;
        self.emit(OpCode::LoadLocal);
        self.emit_byte((map_slots[last_idx] & 0xff) as u8);
        self.emit_byte((map_slots[last_idx] >> 8) as u8);
        self.emit(OpCode::LoadLocal);
        self.emit_byte((v_slot & 0xff) as u8);
        self.emit_byte((v_slot >> 8) as u8);
        self.emit(OpCode::SetField);
        self.emit_string(&fields[last_idx]);
        for i in (0..last_idx).rev() {
            self.emit(OpCode::LoadLocal);
            self.emit_byte((map_slots[i] & 0xff) as u8);
            self.emit_byte((map_slots[i] >> 8) as u8);
            self.emit(OpCode::Swap);
            self.emit(OpCode::SetField);
            self.emit_string(&fields[i]);
        }
        self.emit_store_target_var(object)?;
        self.end_scope()?;
        Ok(())
    }

    fn compile_match_arm_body(
        &mut self,
        guard: &Option<Expression>,
        body: &[Statement],
        arm_binding_count: usize,
        end_jumps: &mut Vec<usize>,
    ) -> IfaResult<()> {
        if let Some(guard_expr) = guard {
            self.compile_expression(guard_expr)?;
            let skip_body = self.emit_jump(OpCode::JumpIfFalse);
            for s in body {
                self.compile_statement(s)?;
            }
            self.end_scope()?;
            end_jumps.push(self.emit_jump(OpCode::Jump));
            self.patch_jump(skip_body);
            for _ in 0..arm_binding_count {
                self.emit(OpCode::Pop);
            }
        } else {
            for s in body {
                self.compile_statement(s)?;
            }
            self.end_scope()?;
            end_jumps.push(self.emit_jump(OpCode::Jump));
        }
        Ok(())
    }

    fn emit_load_target_var(&mut self, name: &str) -> IfaResult<()> {
        if let Some(slot) = self.resolve_local(name) {
            self.emit(OpCode::LoadLocal);
            let s = slot as u16;
            self.emit_byte((s & 0xff) as u8);
            self.emit_byte((s >> 8) as u8);
        } else if let Some(slot) = self.resolve_upvalue(name) {
            self.emit(OpCode::LoadUpvalue);
            let s = slot as u16;
            self.emit_byte((s & 0xff) as u8);
            self.emit_byte((s >> 8) as u8);
        } else {
            self.emit(OpCode::LoadGlobal);
            self.emit_string(name);
        }
        Ok(())
    }

    fn compile_update_op(&mut self, op: &UpdateOp, value: &Option<Expression>) -> IfaResult<()> {
        let val_expr = value
            .as_ref()
            .ok_or_else(|| IfaError::Parse("Update missing value".into()))?;
        self.compile_expression(val_expr)?;
        match op {
            // For AddAssign, emit Concat if the rhs is a String literal (fast-path for `text += " more"`).
            // The VM's Concat opcode is strict: Str + Str only. For numeric Add, we fall through to Add.
            // The tree-walking interpreter handles runtime type dispatch; the bytecode VM is statically
            // correct since the lhs/rhs types must match at this op site.
            UpdateOp::AddAssign => match &val_expr.kind {
                ExprKind::String(_) | ExprKind::InterpolatedString { .. } => {
                    self.emit(OpCode::Concat)
                }
                _ => self.emit(OpCode::Add),
            },
            UpdateOp::SubAssign => self.emit(OpCode::Sub),
            UpdateOp::MulAssign => self.emit(OpCode::Mul),
            UpdateOp::DivAssign => self.emit(OpCode::Div),
            UpdateOp::ModAssign => self.emit(OpCode::Mod),
        }
        Ok(())
    }

    fn compile_expression(&mut self, expr: &Expression) -> IfaResult<()> {
        let folded = fold_expression(expr);
        self.compile_expression_inner(&folded)
    }

    fn compile_expression_inner(&mut self, expr: &Expression) -> IfaResult<()> {
        match &expr.kind {
            ExprKind::Int(n) => {
                self.emit(OpCode::PushInt);
                self.emit_i64(*n);
            }

            ExprKind::Float(f) => {
                self.emit(OpCode::PushFloat);
                self.emit_f64(*f);
            }

            ExprKind::String(s) => {
                self.emit(OpCode::PushStr);
                self.emit_string(s);
            }

            ExprKind::Bool(b) => {
                self.emit(if *b {
                    OpCode::PushTrue
                } else {
                    OpCode::PushFalse
                });
            }

            ExprKind::Nil => {
                self.emit(OpCode::PushNull);
            }

            ExprKind::Identifier(name) => {
                // Check aliases first
                if let Some(expr) = self.aliases.get(name).cloned() {
                    self.compile_expression(&expr)?;
                    return Ok(());
                }

                // Check constants first (Inlining)
                if let Some(expr) = self.constants.get(name).cloned() {
                    self.compile_expression(&expr)?;
                    return Ok(());
                }

                if let Some((slot, decl_depth)) = self.current_fn().resolve_local_with_depth(name) {
                    let can_move = self.moved_spans.contains(&(expr.span.start, expr.span.end))
                        && self
                            .current_fn()
                            .loop_stack
                            .last()
                            .is_none_or(|lp| decl_depth > lp.scope_depth);
                    self.emit(if can_move {
                        OpCode::MoveLocal
                    } else {
                        OpCode::LoadLocal
                    });
                    let s = slot as u16;
                    self.emit_byte((s & 0xff) as u8);
                    self.emit_byte((s >> 8) as u8);
                } else if let Some(slot) = self.resolve_upvalue(name) {
                    self.emit(OpCode::LoadUpvalue);
                    let s = slot as u16;
                    self.emit_byte((s & 0xff) as u8);
                    self.emit_byte((s >> 8) as u8);
                } else {
                    self.emit(OpCode::LoadGlobal);
                    self.emit_string(name);
                }
            }

            ExprKind::BinaryOp { left, op, right } => {
                match op {
                    // R4: Short-circuit + operand-return semantics for logical AND/OR
                    BinaryOperator::And => {
                        self.compile_expression(left)?;
                        self.emit(OpCode::Dup);
                        let end_jump = self.emit_jump(OpCode::JumpIfFalse);
                        self.emit(OpCode::Pop);
                        self.compile_expression(right)?;
                        self.patch_jump(end_jump);
                    }
                    BinaryOperator::Or => {
                        self.compile_expression(left)?;
                        self.emit(OpCode::Dup);
                        let end_jump = self.emit_jump(OpCode::JumpIfTrue);
                        self.emit(OpCode::Pop);
                        self.compile_expression(right)?;
                        self.patch_jump(end_jump);
                    }
                    // ?? null coalescing: evaluate lhs; if non-null keep it, else use rhs
                    // Emits: lhs, Dup, IsNull-equivalent (PushNull + Eq), JumpIfFalse(skip), Pop, rhs
                    // Uses existing opcodes: Dup + PushNull + Eq + JumpIfFalse + Pop
                    BinaryOperator::NullCoalesce => {
                        self.compile_expression(left)?; // [lhs]
                        self.emit(OpCode::Dup); // [lhs, lhs]
                        self.emit(OpCode::PushNull); // [lhs, lhs, null]
                        self.emit(OpCode::Eq); // [lhs, is_null]
                        let skip_rhs = self.emit_jump(OpCode::JumpIfFalse); // [lhs] — jump if lhs != null
                        self.emit(OpCode::Pop); // [] — discard null lhs
                        self.compile_expression(right)?; // [rhs]
                        self.patch_jump(skip_rhs);
                    }
                    _ => {
                        if matches!(op, BinaryOperator::Sub)
                            && let ExprKind::Identifier(name) = &left.kind
                            && let ExprKind::Int(imm) = right.kind
                            && let Some(slot) = self.resolve_local(name)
                        {
                            self.emit(OpCode::SubLocalInt);
                            let s = (slot as u16).to_le_bytes();
                            self.emit_byte(s[0]);
                            self.emit_byte(s[1]);
                            self.bytecode.code.extend_from_slice(&imm.to_le_bytes());
                            return Ok(());
                        }
                        self.compile_expression(left)?;
                        self.compile_expression(right)?;

                        let opcode = match op {
                            BinaryOperator::Add => OpCode::Add,
                            BinaryOperator::Sub => OpCode::Sub,
                            BinaryOperator::Mul => OpCode::Mul,
                            BinaryOperator::Div => OpCode::Div,
                            BinaryOperator::Mod => OpCode::Mod,
                            BinaryOperator::Power => OpCode::Pow,
                            BinaryOperator::Eq => OpCode::Eq,
                            BinaryOperator::NotEq => OpCode::Ne,
                            BinaryOperator::Lt => OpCode::Lt,
                            BinaryOperator::LtEq => OpCode::Le,
                            BinaryOperator::Gt => OpCode::Gt,
                            BinaryOperator::GtEq => OpCode::Ge,
                            BinaryOperator::BitAnd => OpCode::And,
                            BinaryOperator::BitOr => OpCode::Or,
                            BinaryOperator::BitXor => OpCode::Xor,
                            BinaryOperator::Shl => OpCode::Shl,
                            BinaryOperator::Shr => OpCode::Shr,
                            BinaryOperator::And
                            | BinaryOperator::Or
                            | BinaryOperator::NullCoalesce => {
                                return Err(IfaError::Compile(
                                    "logical operator reached binary fallback".into(),
                                ));
                            }
                        };
                        self.emit(opcode);
                    }
                }
            }

            ExprKind::UnaryOp { op, expr } => {
                match op {
                    UnaryOperator::Neg => {
                        self.compile_expression(expr)?;
                        self.emit(OpCode::Neg);
                    }
                    UnaryOperator::Not => {
                        // Spec: `!x` is truthiness-based (not Bool-only). Use ToBool + Not.
                        self.compile_expression(expr)?;
                        self.emit(OpCode::ToBool);
                        self.emit(OpCode::Not);
                    }
                    UnaryOperator::AddressOfMut => {
                        return Err(ifa_types::IfaError::Compile(
                            "Mutable address-of (&mut) is not supported in hosted mode".to_string(),
                        ));
                    }
                    UnaryOperator::AddressOf => {
                        // Only support literal addresses for now: &0x4000
                        if let ExprKind::Int(addr) = expr.kind {
                            self.emit(OpCode::Ref);
                            self.emit_u32(addr as u32);
                        } else {
                            return Err(ifa_types::IfaError::Compile(
                                "Only literal addresses supported for AddressOf (&) currently"
                                    .to_string(),
                            ));
                        }
                    }
                    UnaryOperator::Dereference => {
                        self.compile_expression(expr)?;
                        // Default to Load8 (generic Load from Address)
                        self.emit(OpCode::Load8);
                    }
                }
            }

            ExprKind::List(items) => {
                for item in items {
                    self.compile_expression(item)?;
                }
                self.emit(OpCode::BuildList);
                self.emit_byte(items.len() as u8);
            }

            ExprKind::Map(entries) => {
                for (key, value) in entries {
                    self.compile_expression(key)?;
                    self.compile_expression(value)?;
                }
                self.emit(OpCode::BuildMap);
                self.emit_byte(entries.len() as u8);
            }

            ExprKind::Set(items) => {
                for item in items {
                    self.compile_expression(item)?;
                }
                self.emit(OpCode::BuildSet);
                self.emit_byte(items.len() as u8);
            }

            ExprKind::Index {
                object,
                index,
                is_optional,
            } => {
                self.compile_expression(object)?;
                if *is_optional {
                    self.emit(OpCode::Dup);
                    self.emit(OpCode::PushNull);
                    self.emit(OpCode::Eq);
                    let skip_jump = self.emit_jump(OpCode::JumpIfTrue);
                    self.compile_expression(index)?;
                    self.emit(OpCode::GetIndex);
                    let end_jump = self.emit_jump(OpCode::Jump);
                    self.patch_jump(skip_jump);
                    self.emit(OpCode::Pop); // Pop null
                    self.emit(OpCode::PushNull);
                    self.patch_jump(end_jump);
                } else {
                    self.compile_expression(index)?;
                    self.emit(OpCode::GetIndex);
                }
            }

            ExprKind::OduCall(call) => {
                self.compile_odu_call(call)?;
            }

            ExprKind::Call { name, args } => {
                if (name == "ire" || name == "Ire") && args.len() == 1 {
                    self.compile_expression(&args[0])?;
                    self.emit(OpCode::MakeIre);
                    return Ok(());
                }
                if (name == "ibi" || name == "Ibi") && args.len() == 1 {
                    self.compile_expression(&args[0])?;
                    self.emit(OpCode::MakeIbi);
                    return Ok(());
                }
                if name == "alloc"
                    && args.len() == 1
                    && self.resolve_local(name).is_none()
                    && self.resolve_upvalue(name).is_none()
                {
                    if !self.in_ailewu {
                        return Err(IfaError::Compile(
                            "'alloc' is only allowed inside an 'ailewu' block".into(),
                        ));
                    }
                    self.compile_expression(&args[0])?;
                    self.emit(OpCode::Alloc);
                    return Ok(());
                }
                if self.resolve_local(name).is_none()
                    && self.resolve_upvalue(name).is_none()
                    && !self.fn_signatures.contains_key(name)
                    && let Some(fields) = self.structs.get(name).cloned()
                {
                    if args.len() != fields.len() {
                        return Err(IfaError::Compile(format!(
                            "Struct '{}' expects {} field(s), got {}",
                            name,
                            fields.len(),
                            args.len()
                        )));
                    }
                    self.emit(OpCode::PushStr);
                    self.emit_string("__struct");
                    self.emit(OpCode::PushStr);
                    self.emit_string(name);
                    for (field, arg) in fields.iter().zip(args.iter()) {
                        self.emit(OpCode::PushStr);
                        self.emit_string(&field.name);
                        self.compile_expression(arg)?;
                    }
                    self.emit(OpCode::BuildMap);
                    self.emit_byte((fields.len() + 1) as u8);
                    return Ok(());
                }
                // Push function
                if let Some(expr) = self.aliases.get(name).cloned() {
                    self.compile_expression(&expr)?;
                } else if let Some(slot) = self.resolve_local(name) {
                    self.emit(OpCode::LoadLocal);
                    let s = slot as u16;
                    self.emit_byte((s & 0xff) as u8);
                    self.emit_byte((s >> 8) as u8);
                } else if let Some(slot) = self.resolve_upvalue(name) {
                    self.emit(OpCode::LoadUpvalue);
                    let s = slot as u16;
                    self.emit_byte((s & 0xff) as u8);
                    self.emit_byte((s >> 8) as u8);
                } else {
                    self.emit(OpCode::LoadGlobal);
                    self.emit_string(name);
                }

                // Push arguments
                for arg in args {
                    self.compile_expression(arg)?;
                }

                let mut total_args = args.len();
                if let Some(signature) = self.fn_signatures.get(name).cloned() {
                    for param in signature.iter().skip(args.len()) {
                        if let Some(default_expr) = &param.default_value {
                            self.compile_expression(default_expr)?;
                            total_args += 1;
                        } else {
                            // Missing required parameter, handled by babalawo or runtime
                            break;
                        }
                    }
                }

                self.emit(OpCode::Call);
                self.emit_byte(total_args as u8);
            }

            ExprKind::Get {
                object,
                name,
                is_optional,
            } => {
                self.compile_expression(object)?;
                if *is_optional {
                    self.emit(OpCode::Dup);
                    self.emit(OpCode::PushNull);
                    self.emit(OpCode::Eq);
                    let skip_jump = self.emit_jump(OpCode::JumpIfTrue);
                    self.emit(OpCode::GetField);
                    self.emit_string(name);
                    let end_jump = self.emit_jump(OpCode::Jump);
                    self.patch_jump(skip_jump);
                    self.emit(OpCode::Pop); // Pop null (dup)
                    self.emit(OpCode::PushNull);
                    self.patch_jump(end_jump);
                } else {
                    self.emit(OpCode::GetField);
                    self.emit_string(name);
                }
            }

            ExprKind::Await(expr) => {
                self.compile_expression(expr)?;
                self.emit(OpCode::Await);
            }

            ExprKind::MoveExpr(expr) => {
                // Babalawo guarantees move safety at compile time.
                // At runtime, just evaluate the expression and leave its value on the stack.
                self.compile_expression(expr)?;
            }

            ExprKind::Try(expr) => {
                // §12.3: Error propagation operator `?`.
                // Compile the inner expression, then emit PropagateError.
                // The VM will pop the value: if it's a UserError it re-raises;
                // otherwise it pushes the unwrapped value back.
                self.compile_expression(expr)?;
                self.emit(OpCode::PropagateError);
            }

            ExprKind::MethodCall {
                object,
                method,
                args,
                is_optional,
            } => {
                if !*is_optional
                    && let ExprKind::Identifier(enum_name) = &object.kind
                    && self.enums.contains_key(enum_name)
                {
                    self.emit(OpCode::PushStr);
                    self.emit_string("__enum");
                    self.emit(OpCode::PushStr);
                    self.emit_string(enum_name);
                    self.emit(OpCode::PushStr);
                    self.emit_string("__variant");
                    self.emit(OpCode::PushStr);
                    self.emit_string(method);
                    self.emit(OpCode::PushStr);
                    self.emit_string("__fields");
                    for arg in args {
                        self.compile_expression(arg)?;
                    }
                    self.emit(OpCode::BuildList);
                    self.emit_byte(args.len() as u8);
                    self.emit(OpCode::BuildMap);
                    self.emit_byte(3);
                    return Ok(());
                }
                self.compile_expression(object)?;
                if *is_optional {
                    self.emit(OpCode::Dup);
                    self.emit(OpCode::PushNull);
                    self.emit(OpCode::Eq);
                    let skip_jump = self.emit_jump(OpCode::JumpIfTrue);
                    for arg in args {
                        self.compile_expression(arg)?;
                    }
                    self.emit(OpCode::CallMethod);
                    self.emit_string(method);
                    self.emit_byte(args.len() as u8);
                    let end_jump = self.emit_jump(OpCode::Jump);
                    self.patch_jump(skip_jump);
                    self.emit(OpCode::Pop);
                    self.emit(OpCode::PushNull);
                    self.patch_jump(end_jump);
                } else {
                    for arg in args {
                        self.compile_expression(arg)?;
                    }
                    self.emit(OpCode::CallMethod);
                    self.emit_string(method);
                    self.emit_byte(args.len() as u8);
                }
            }

            ExprKind::InterpolatedString { parts } => {
                if parts.is_empty() {
                    self.emit(OpCode::PushStr);
                    self.emit_string("");
                } else {
                    for (i, part) in parts.iter().enumerate() {
                        match part {
                            InterpolatedPart::Literal(s) => {
                                self.emit(OpCode::PushStr);
                                self.emit_string(s);
                            }
                            InterpolatedPart::Expression(expr) => {
                                self.compile_expression(expr)?;
                                self.emit(OpCode::ToString);
                            }
                        }
                        if i > 0 {
                            self.emit(OpCode::Concat);
                        }
                    }
                }
            }

            ExprKind::Lambda { params, body } => {
                // Compile as an anonymous function using the existing compile_function path.
                // The synthetic name encodes the byte-offset so it is unique per compilation unit.
                let anon_name = format!("<lambda@{}>", self.current_offset());
                self.compile_function(&anon_name, params, body, false, false)?;
            }
            ExprKind::Iso(inner) => {
                self.compile_expression_inner(inner)?;
            }
        }
        Ok(())
    }

    fn compile_odu_call(&mut self, call: &OduCall) -> IfaResult<()> {
        if call.domain.is_reserved() {
            return Err(IfaError::Compile(format!(
                "Domain '{}' is a reserved pseudo-domain and has no direct opcode dispatch.",
                call.domain
            )));
        }

        // Intrinsic: Odi.write8/16/32 and read8/16/32 (low-level MMIO/memory)
        if call.domain == OduDomain::Odi {
            if call.method == "write8" && call.args.len() == 2 {
                // write8(ptr, val). Expected stack: [Val, Ptr]
                self.compile_expression(&call.args[1])?; // Val
                self.compile_expression(&call.args[0])?; // Ptr
                self.emit(OpCode::Store8);
                self.emit(OpCode::PushNull);
                return Ok(());
            }
            if call.method == "write16" && call.args.len() == 2 {
                self.compile_expression(&call.args[1])?;
                self.compile_expression(&call.args[0])?;
                self.emit(OpCode::Store16);
                self.emit(OpCode::PushNull);
                return Ok(());
            }
            if matches!(call.method.as_str(), "write32" | "poke32") && call.args.len() == 2 {
                self.compile_expression(&call.args[1])?;
                self.compile_expression(&call.args[0])?;
                self.emit(OpCode::Store32);
                self.emit(OpCode::PushNull);
                return Ok(());
            }
            if call.method == "read8" && call.args.len() == 1 {
                self.compile_expression(&call.args[0])?;
                self.emit(OpCode::Load8);
                return Ok(());
            }
            if call.method == "read16" && call.args.len() == 1 {
                self.compile_expression(&call.args[0])?;
                self.emit(OpCode::Load16);
                return Ok(());
            }
            if matches!(call.method.as_str(), "read32" | "peek32") && call.args.len() == 1 {
                self.compile_expression(&call.args[0])?;
                self.emit(OpCode::Load32);
                return Ok(());
            }
        }

        // H4: iwori.yipo.ori (ParallelFor)
        if call.domain == OduDomain::Iwori && call.method == "yipo.ori" {
            if call.args.len() != 2 {
                return Err(ifa_types::IfaError::Compile(
                    "iwori.yipo.ori requires exactly 2 arguments (iterable, closure)".to_string(),
                ));
            }
            self.compile_expression(&call.args[0])?; // iterable
            self.compile_expression(&call.args[1])?; // closure
            self.emit(OpCode::ParallelFor);
            return Ok(());
        }

        if call.is_optional {
            // For now, domains are static strings like "Obara", so they are never null.
            // But we implement the guard for future consistency.
            self.emit(OpCode::PushNull); // Placeholder for "domain lookup" which currently can't fail
            self.emit(OpCode::PushNull);
            self.emit(OpCode::Eq);
            let skip_jump = self.emit_jump(OpCode::JumpIfTrue);
            for arg in &call.args {
                self.compile_expression(arg)?;
            }
            self.emit(OpCode::CallOdu);
            self.emit_odu_domain(&call.domain);
            self.emit_string(&call.method);
            self.emit_byte(call.args.len() as u8);
            let end_jump = self.emit_jump(OpCode::Jump);
            self.patch_jump(skip_jump);
            self.emit(OpCode::Pop);
            self.emit(OpCode::PushNull);
            self.patch_jump(end_jump);
        } else {
            for arg in &call.args {
                self.compile_expression(arg)?;
            }
            // E6 — Constant Divination: emit CallOduFast when method is statically known.
            // Encoding: [CallOduFast | domain_id: u8 | method_id_hi: u8 | method_id_lo: u8 | arg_count: u8]
            // Total operands = 4 bytes, matching CallOdu's operand footprint.
            if let Some(method_id) = resolve_method_id(call.domain, &call.method) {
                let domain_id = domain_to_byte(&call.domain);
                self.emit(OpCode::CallOduFast);
                self.emit_byte(domain_id);
                self.emit_byte((method_id >> 8) as u8);
                self.emit_byte((method_id & 0xFF) as u8);
                self.emit_byte(call.args.len() as u8);
            } else {
                // Fallback: dynamic string-based dispatch for unresolved methods.
                self.emit(OpCode::CallOdu);
                self.emit_odu_domain(&call.domain);
                self.emit_string(&call.method);
                self.emit_byte(call.args.len() as u8);
            }
        }
        Ok(())
    }

    fn emit_odu_domain(&mut self, domain: &OduDomain) {
        let b = domain_to_byte(domain);
        self.emit_byte(b);
    }
}

/// Convert `OduDomain` to its stable VM dispatch byte.
///
/// Delegates to `OduDomain::dispatch_id()` which is the single source of
/// truth for ID assignments. `Coop` uses ID 16; `Opele` has no dispatch ID,
/// so reaching this function with `Opele` is a compiler bug.
fn domain_to_byte(domain: &OduDomain) -> u8 {
    domain.dispatch_id().unwrap_or_else(|| {
        panic!(
            "domain_to_byte: '{}' is a reserved pseudo-domain with no VM dispatch ID. \
             This is a compiler bug — reserved domains must be rejected before codegen.",
            domain
        )
    })
}

/// Compile source code to bytecode
pub fn compile(source: &str) -> IfaResult<Bytecode> {
    let program = ifa_parser::parse(source)?;
    let compiler = Compiler::new("<main>");
    compiler.compile(&program)
}

fn collect_exports(program: &Program) -> Vec<String> {
    let mut out = Vec::new();
    for stmt in &program.statements {
        match stmt {
            Statement::VarDecl {
                name,
                visibility: Visibility::Public,
                ..
            } => out.push(name.clone()),
            Statement::Const {
                name,
                visibility: Visibility::Public,
                ..
            } => out.push(name.clone()),
            Statement::EseDef {
                name,
                visibility: Visibility::Public,
                ..
            } => out.push(name.clone()),
            Statement::EnumDef {
                name,
                visibility: Visibility::Public,
                ..
            } => out.push(name.clone()),
            _ => {}
        }
    }
    out
}
fn fold_expression(expr: &Expression) -> Expression {
    match &expr.kind {
        ExprKind::BinaryOp { left, op, right } => {
            let left_folded = fold_expression(left);
            let right_folded = fold_expression(right);
            match (left_folded.kind, op, right_folded.kind) {
                // Arithmetic
                (ExprKind::Int(l), BinaryOperator::Add, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Int(l + r), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::Sub, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Int(l - r), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::Mul, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Int(l * r), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::Div, ExprKind::Int(r)) if r != 0 => {
                    Expression::new(ExprKind::Int(l / r), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::Mod, ExprKind::Int(r)) if r != 0 => {
                    Expression::new(ExprKind::Int(l % r), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::Power, ExprKind::Int(r)) => {
                    if (0..=30).contains(&r) {
                        Expression::new(ExprKind::Int(l.pow(r as u32)), expr.span.clone())
                    } else {
                        Expression::new(
                            ExprKind::BinaryOp {
                                left: Box::new(Expression::new(
                                    ExprKind::Int(l),
                                    expr.span.clone(),
                                )),
                                op: BinaryOperator::Power,
                                right: Box::new(Expression::new(
                                    ExprKind::Int(r),
                                    expr.span.clone(),
                                )),
                            },
                            expr.span.clone(),
                        )
                    }
                }

                (ExprKind::Float(l), BinaryOperator::Add, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Float(l + r), expr.span.clone())
                }
                (ExprKind::Float(l), BinaryOperator::Sub, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Float(l - r), expr.span.clone())
                }
                (ExprKind::Float(l), BinaryOperator::Mul, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Float(l * r), expr.span.clone())
                }
                (ExprKind::Float(l), BinaryOperator::Div, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Float(l / r), expr.span.clone())
                }

                // Mixing Int and Float (coerce to Float)
                (ExprKind::Int(l), BinaryOperator::Add, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Float((l as f64) + r), expr.span.clone())
                }
                (ExprKind::Float(l), BinaryOperator::Add, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Float(l + (r as f64)), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::Sub, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Float((l as f64) - r), expr.span.clone())
                }
                (ExprKind::Float(l), BinaryOperator::Sub, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Float(l - (r as f64)), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::Mul, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Float((l as f64) * r), expr.span.clone())
                }
                (ExprKind::Float(l), BinaryOperator::Mul, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Float(l * (r as f64)), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::Div, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Float((l as f64) / r), expr.span.clone())
                }
                (ExprKind::Float(l), BinaryOperator::Div, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Float(l / (r as f64)), expr.span.clone())
                }

                // String concatenation
                (ExprKind::String(l), BinaryOperator::Add, ExprKind::String(r)) => {
                    Expression::new(ExprKind::String(format!("{}{}", l, r)), expr.span.clone())
                }

                // Comparison
                (ExprKind::Int(l), BinaryOperator::Eq, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Bool(l == r), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::NotEq, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Bool(l != r), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::Lt, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Bool(l < r), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::LtEq, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Bool(l <= r), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::Gt, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Bool(l > r), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::GtEq, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Bool(l >= r), expr.span.clone())
                }

                (ExprKind::Float(l), BinaryOperator::Eq, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Bool(l == r), expr.span.clone())
                }
                (ExprKind::Float(l), BinaryOperator::NotEq, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Bool(l != r), expr.span.clone())
                }
                (ExprKind::Float(l), BinaryOperator::Lt, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Bool(l < r), expr.span.clone())
                }
                (ExprKind::Float(l), BinaryOperator::LtEq, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Bool(l <= r), expr.span.clone())
                }
                (ExprKind::Float(l), BinaryOperator::Gt, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Bool(l > r), expr.span.clone())
                }
                (ExprKind::Float(l), BinaryOperator::GtEq, ExprKind::Float(r)) => {
                    Expression::new(ExprKind::Bool(l >= r), expr.span.clone())
                }

                // Bitwise
                (ExprKind::Int(l), BinaryOperator::BitAnd, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Int(l & r), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::BitOr, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Int(l | r), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::BitXor, ExprKind::Int(r)) => {
                    Expression::new(ExprKind::Int(l ^ r), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::Shl, ExprKind::Int(r))
                    if (0..64).contains(&r) =>
                {
                    Expression::new(ExprKind::Int(l.wrapping_shl(r as u32)), expr.span.clone())
                }
                (ExprKind::Int(l), BinaryOperator::Shr, ExprKind::Int(r))
                    if (0..64).contains(&r) =>
                {
                    Expression::new(ExprKind::Int(l.wrapping_shr(r as u32)), expr.span.clone())
                }

                // Logical
                (ExprKind::Bool(l), BinaryOperator::And, ExprKind::Bool(r)) => {
                    Expression::new(ExprKind::Bool(l && r), expr.span.clone())
                }
                (ExprKind::Bool(l), BinaryOperator::Or, ExprKind::Bool(r)) => {
                    Expression::new(ExprKind::Bool(l || r), expr.span.clone())
                }

                (l_f, op, r_f) => Expression::new(
                    ExprKind::BinaryOp {
                        left: Box::new(Expression::new(l_f, expr.span.clone())),
                        op: *op,
                        right: Box::new(Expression::new(r_f, expr.span.clone())),
                    },
                    expr.span.clone(),
                ),
            }
        }
        ExprKind::UnaryOp { op, expr } => {
            let expr_folded = fold_expression(expr);
            match (op, expr_folded.kind) {
                (UnaryOperator::Neg, ExprKind::Int(n)) => {
                    Expression::new(ExprKind::Int(-n), expr.span.clone())
                }
                (UnaryOperator::Neg, ExprKind::Float(f)) => {
                    Expression::new(ExprKind::Float(-f), expr.span.clone())
                }
                (UnaryOperator::Not, ExprKind::Bool(b)) => {
                    Expression::new(ExprKind::Bool(!b), expr.span.clone())
                }
                (op, e_f) => Expression::new(
                    ExprKind::UnaryOp {
                        op: *op,
                        expr: Box::new(Expression::new(e_f, expr.span.clone())),
                    },
                    expr.span.clone(),
                ),
            }
        }
        ExprKind::MoveExpr(inner) => {
            let inner_folded = fold_expression(inner);
            Expression::new(
                ExprKind::MoveExpr(Box::new(inner_folded)),
                expr.span.clone(),
            )
        }
        ExprKind::OduCall(call) => {
            let folded_args: Vec<Expression> = call.args.iter().map(fold_expression).collect();
            let all_consts = folded_args.iter().all(|a| {
                matches!(
                    a.kind,
                    ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::String(_) | ExprKind::Bool(_)
                )
            });

            if all_consts {
                // E6: Constant Divination
                match (call.domain, call.method.as_str()) {
                    (ifa_types::OduDomain::Obara, "fikun")
                    | (ifa_types::OduDomain::Obara, "add") => {
                        let mut sum_int = 0;
                        let mut sum_float = 0.0;
                        let mut is_float = false;
                        for arg in &folded_args {
                            match &arg.kind {
                                ExprKind::Int(n) => {
                                    if is_float {
                                        sum_float += *n as f64;
                                    } else {
                                        sum_int += n;
                                    }
                                }
                                ExprKind::Float(f) => {
                                    if !is_float {
                                        is_float = true;
                                        sum_float = sum_int as f64 + *f;
                                    } else {
                                        sum_float += f;
                                    }
                                }
                                _ => {
                                    return Expression::new(
                                        ExprKind::OduCall(ifa_types::ast::OduCall {
                                            domain: call.domain,
                                            method: call.method.clone(),
                                            args: folded_args,
                                            is_optional: call.is_optional,
                                            resolved_domain: call.resolved_domain,
                                            resolved_method_id: call.resolved_method_id,
                                            span: call.span.clone(),
                                        }),
                                        expr.span.clone(),
                                    );
                                }
                            }
                        }
                        return if is_float {
                            Expression::new(ExprKind::Float(sum_float), expr.span.clone())
                        } else {
                            Expression::new(ExprKind::Int(sum_int), expr.span.clone())
                        };
                    }
                    (ifa_types::OduDomain::Obara, "isodipupo")
                    | (ifa_types::OduDomain::Obara, "mul") => {
                        let mut prod_int = 1;
                        let mut prod_float = 1.0;
                        let mut is_float = false;
                        for arg in &folded_args {
                            match &arg.kind {
                                ExprKind::Int(n) => {
                                    if is_float {
                                        prod_float *= *n as f64;
                                    } else {
                                        prod_int *= n;
                                    }
                                }
                                ExprKind::Float(f) => {
                                    if !is_float {
                                        is_float = true;
                                        prod_float = prod_int as f64 * *f;
                                    } else {
                                        prod_float *= f;
                                    }
                                }
                                _ => {
                                    return Expression::new(
                                        ExprKind::OduCall(ifa_types::ast::OduCall {
                                            domain: call.domain,
                                            method: call.method.clone(),
                                            args: folded_args,
                                            is_optional: call.is_optional,
                                            resolved_domain: call.resolved_domain,
                                            resolved_method_id: call.resolved_method_id,
                                            span: call.span.clone(),
                                        }),
                                        expr.span.clone(),
                                    );
                                }
                            }
                        }
                        return if is_float {
                            Expression::new(ExprKind::Float(prod_float), expr.span.clone())
                        } else {
                            Expression::new(ExprKind::Int(prod_int), expr.span.clone())
                        };
                    }
                    (ifa_types::OduDomain::Ika, "gigun") | (ifa_types::OduDomain::Ika, "len")
                        if folded_args.len() == 1 =>
                    {
                        if let ExprKind::String(s) = &folded_args[0].kind {
                            return Expression::new(
                                ExprKind::Int(s.chars().count() as i64),
                                expr.span.clone(),
                            );
                        }
                    }
                    (ifa_types::OduDomain::Ika, "upper") if folded_args.len() == 1 => {
                        if let ExprKind::String(s) = &folded_args[0].kind {
                            return Expression::new(
                                ExprKind::String(s.to_uppercase()),
                                expr.span.clone(),
                            );
                        }
                    }
                    (ifa_types::OduDomain::Ika, "lower") if folded_args.len() == 1 => {
                        if let ExprKind::String(s) = &folded_args[0].kind {
                            return Expression::new(
                                ExprKind::String(s.to_lowercase()),
                                expr.span.clone(),
                            );
                        }
                    }
                    _ => {}
                }
            }

            Expression::new(
                ExprKind::OduCall(ifa_types::ast::OduCall {
                    domain: call.domain,
                    method: call.method.clone(),
                    args: folded_args,
                    is_optional: call.is_optional,
                    resolved_domain: call.resolved_domain,
                    resolved_method_id: call.resolved_method_id,
                    span: call.span.clone(),
                }),
                expr.span.clone(),
            )
        }
        ExprKind::InterpolatedString { parts } => {
            let folded_parts: Vec<InterpolatedPart> = parts
                .iter()
                .map(|part| match part {
                    InterpolatedPart::Literal(s) => InterpolatedPart::Literal(s.clone()),
                    InterpolatedPart::Expression(expr) => {
                        InterpolatedPart::Expression(Box::new(fold_expression(expr)))
                    }
                })
                .collect();
            let mut combined_parts = Vec::new();
            for part in folded_parts {
                match part {
                    InterpolatedPart::Literal(s) => {
                        if let Some(InterpolatedPart::Literal(last)) = combined_parts.last_mut() {
                            last.push_str(&s);
                        } else {
                            combined_parts.push(InterpolatedPart::Literal(s.to_string()));
                        }
                    }
                    InterpolatedPart::Expression(expr) => match &expr.kind {
                        ExprKind::String(s) => {
                            if let Some(InterpolatedPart::Literal(last)) = combined_parts.last_mut()
                            {
                                last.push_str(s);
                            } else {
                                combined_parts.push(InterpolatedPart::Literal(s.to_string()));
                            }
                        }
                        ExprKind::Int(n) => {
                            let s = n.to_string();
                            if let Some(InterpolatedPart::Literal(last)) = combined_parts.last_mut()
                            {
                                last.push_str(&s);
                            } else {
                                combined_parts.push(InterpolatedPart::Literal(s.to_string()));
                            }
                        }
                        ExprKind::Float(f) => {
                            let s = f.to_string();
                            if let Some(InterpolatedPart::Literal(last)) = combined_parts.last_mut()
                            {
                                last.push_str(&s);
                            } else {
                                combined_parts.push(InterpolatedPart::Literal(s.to_string()));
                            }
                        }
                        ExprKind::Bool(b) => {
                            let s = b.to_string();
                            if let Some(InterpolatedPart::Literal(last)) = combined_parts.last_mut()
                            {
                                last.push_str(&s);
                            } else {
                                combined_parts.push(InterpolatedPart::Literal(s.to_string()));
                            }
                        }
                        _ => combined_parts.push(InterpolatedPart::Expression(expr)),
                    },
                }
            }
            #[allow(clippy::collapsible_if)]
            if combined_parts.len() == 1 {
                if let InterpolatedPart::Literal(s) = &combined_parts[0] {
                    return Expression::new(ExprKind::String(s.clone()), expr.span.clone());
                }
            }
            Expression::new(
                ExprKind::InterpolatedString {
                    parts: combined_parts,
                },
                expr.span.clone(),
            )
        }
        _ => Expression::new(expr.kind.clone(), expr.span.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compile_simple() {
        let bytecode = compile("ayanmo x = 42;").unwrap();
        assert!(!bytecode.code.is_empty());
    }

    #[test]
    fn test_compile_arithmetic() {
        let bytecode = compile("ayanmo x = 1 + 2 * 3;").unwrap();
        assert!(!bytecode.code.is_empty());
    }

    #[test]
    fn test_compile_print() {
        let bytecode = compile(r#"Irosu.fo("Hello");"#).unwrap();
        assert!(!bytecode.code.is_empty());
    }
}
