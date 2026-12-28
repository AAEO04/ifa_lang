//! Embedded Codegen
//!
//! Compiles an AST directly to the embedded instruction profile (`TargetProfile::Embedded32`),
//! packaging the Flash string constant pool (`Ikin`) and 32-bit bytecode into a self-contained
//! `IFAE` binary container.

use ifa_bytecode::embedded::{EMBEDDED_HEADER_LEN, EMBEDDED_MAGIC, EMBEDDED_VERSION};
use ifa_bytecode::{OpCode, TargetProfile};
use ifa_types::ast::{
    AssignTarget, BinaryOperator, ExprKind, Expression, OduCall, Program, Statement, UnaryOperator,
};
use ifa_types::domain::OduDomain;
use ifa_types::target::Target;

/// Compiles AST to embedded profile OpCode bytes + Flash `Ikin` string table.
pub struct EmbeddedCodegen {
    bytecode: Vec<u8>,
    locals: std::collections::HashMap<String, u8>,
    functions: std::collections::HashMap<String, usize>,
    forward_calls: Vec<(usize, String, u8)>, // (bytecode_offset_of_addr, fn_name, arg_count)
    strings: Vec<String>,
    struct_defs: std::collections::HashMap<String, Vec<String>>,
    record_layouts: std::collections::HashMap<String, Vec<String>>,
    profile: TargetProfile,
}

// Note: Target-specific constraints and gatekeeping are handled strictly upstream
// in the static analysis phase (EmbeddedTargetChecker). By the time we
// reach codegen, the AST is already validated as safe for the target.
impl EmbeddedCodegen {
    pub fn new(_target: Target) -> Self {
        Self {
            bytecode: Vec::new(),
            locals: std::collections::HashMap::new(),
            functions: std::collections::HashMap::new(),
            forward_calls: Vec::new(),
            strings: Vec::new(),
            struct_defs: std::collections::HashMap::new(),
            record_layouts: std::collections::HashMap::new(),
            profile: TargetProfile::Embedded32,
        }
    }

    /// Encode collected string literals into the contiguous Flash `Ikin` blob format:
    /// `[count: u16 LE][offset_0: u16 LE, ...][len_0: u8, bytes_0..., len_1: u8, bytes_1...]`
    /// where each `offset_i` is relative to the start of the string data region.
    pub fn encode_ikin_pool(strings: &[String]) -> Result<Vec<u8>, String> {
        if strings.is_empty() {
            return Ok(Vec::new());
        }
        let count = u16::try_from(strings.len())
            .map_err(|_| "String pool exceeded u16 entry limit on embedded".to_string())?;

        let mut offsets = Vec::with_capacity(strings.len());
        let mut data = Vec::new();

        for s in strings {
            let bytes = s.as_bytes();
            let len_u8 = u8::try_from(bytes.len()).map_err(|_| {
                format!(
                    "Embedded string literal exceeds 255-byte Flash entry limit ({} bytes)",
                    bytes.len()
                )
            })?;
            let rel_offset = u16::try_from(data.len()).map_err(|_| {
                "Embedded Flash string pool data exceeded 64 KiB offset limit".to_string()
            })?;
            offsets.push(rel_offset);
            data.push(len_u8);
            data.extend_from_slice(bytes);
        }

        let mut blob = Vec::with_capacity(2 + offsets.len() * 2 + data.len());
        blob.extend_from_slice(&count.to_le_bytes());
        for off in offsets {
            blob.extend_from_slice(&off.to_le_bytes());
        }
        blob.extend_from_slice(&data);
        Ok(blob)
    }

    /// Compile an AST into a packaged `IFAE` binary image containing the header,
    /// `Ikin` Flash string constant table, and 32-bit embedded bytecode.
    pub fn compile(mut self, program: &Program) -> Result<Vec<u8>, String> {
        // Partition into functions and top-level statements
        let mut functions = Vec::new();
        let mut top_level = Vec::new();

        for stmt in &program.statements {
            match stmt {
                Statement::StructDef { name, fields, .. } => {
                    let mut names = Vec::with_capacity(fields.len());
                    for f in fields {
                        if names.contains(&f.name) {
                            return Err(format!(
                                "Duplicate field '{}' in struct '{}'",
                                f.name, name
                            ));
                        }
                        names.push(f.name.clone());
                    }
                    self.struct_defs.insert(name.clone(), names);
                }
                Statement::EseDef { .. } => functions.push(stmt),
                _ => top_level.push(stmt),
            }
        }

        // If there are functions, jump over them to the main body
        let jump_to_main_offset = if !functions.is_empty() {
            self.emit(OpCode::Jump)?;
            let offset_pos = self.bytecode.len();
            self.emit_u16(0); // Placeholder
            Some(offset_pos)
        } else {
            None
        };

        // Compile functions
        for stmt in functions {
            self.compile_statement(stmt)?;
        }

        // Patch jump to main
        if let Some(pos) = jump_to_main_offset {
            let main_start = u16::try_from(self.bytecode.len())
                .map_err(|_| "Embedded bytecode exceeded 64 KiB jump range".to_string())?;
            self.bytecode[pos..pos + 2].copy_from_slice(&main_start.to_le_bytes());
        }

        // Compile top-level statements
        for stmt in top_level {
            self.compile_statement(stmt)?;
        }
        self.emit(OpCode::Halt)?;

        // Resolve forward call addresses
        for (offset_pos, fn_name, _arg_count) in self.forward_calls {
            let target_addr = self
                .functions
                .get(&fn_name)
                .ok_or_else(|| format!("Undefined function '{}' in embedded codegen", fn_name))?;
            let addr_u16 = u16::try_from(*target_addr)
                .map_err(|_| "Embedded function offset exceeded 64 KiB range".to_string())?;
            self.bytecode[offset_pos..offset_pos + 2].copy_from_slice(&addr_u16.to_le_bytes());
        }

        let ikin_blob = Self::encode_ikin_pool(&self.strings)?;
        let ikin_len = u16::try_from(ikin_blob.len())
            .map_err(|_| "Embedded Ikin Flash pool exceeded 64 KiB section limit".to_string())?;
        let code_len = u32::try_from(self.bytecode.len())
            .map_err(|_| "Embedded code section exceeded u32 limit".to_string())?;

        let mut image =
            Vec::with_capacity(EMBEDDED_HEADER_LEN + ikin_blob.len() + self.bytecode.len());
        image.extend_from_slice(&EMBEDDED_MAGIC);
        image.push(EMBEDDED_VERSION);
        image.push(0u8); // flags
        image.extend_from_slice(&ikin_len.to_le_bytes());
        image.extend_from_slice(&code_len.to_le_bytes());
        image.extend_from_slice(&ikin_blob);
        image.extend_from_slice(&self.bytecode);

        Ok(image)
    }

    fn emit(&mut self, op: OpCode) -> Result<(), String> {
        if !op.is_supported_on(self.profile) {
            return Err(format!(
                "OpCode '{:?}' is not supported on embedded profile",
                op
            ));
        }
        self.bytecode.push(op as u8);
        Ok(())
    }

    fn emit_u8(&mut self, val: u8) {
        self.bytecode.push(val);
    }

    fn emit_u16(&mut self, val: u16) {
        self.bytecode.extend_from_slice(&val.to_le_bytes());
    }

    fn emit_u32(&mut self, val: u32) {
        self.bytecode.extend_from_slice(&val.to_le_bytes());
    }

    fn emit_i32(&mut self, val: i32) {
        self.bytecode.extend_from_slice(&val.to_le_bytes());
    }

    fn compile_short_circuit_bool(
        &mut self,
        left: &Expression,
        right: &Expression,
        short_on_true: bool,
    ) -> Result<(), String> {
        let jump_op = if short_on_true {
            OpCode::JumpIfTrue
        } else {
            OpCode::JumpIfFalse
        };
        let (fallthrough_val, short_val) = if short_on_true {
            (OpCode::PushFalse, OpCode::PushTrue)
        } else {
            (OpCode::PushTrue, OpCode::PushFalse)
        };

        self.compile_expression(left)?;
        self.emit(jump_op)?;
        let left_patch = self.bytecode.len();
        self.emit_u16(0);

        self.compile_expression(right)?;
        self.emit(jump_op)?;
        let right_patch = self.bytecode.len();
        self.emit_u16(0);

        self.emit(fallthrough_val)?;
        self.emit(OpCode::Jump)?;
        let end_patch = self.bytecode.len();
        self.emit_u16(0);

        let short_pos = u16::try_from(self.bytecode.len())
            .map_err(|_| "Jump offset overflow on embedded".to_string())?;
        self.bytecode[left_patch..left_patch + 2].copy_from_slice(&short_pos.to_le_bytes());
        self.bytecode[right_patch..right_patch + 2].copy_from_slice(&short_pos.to_le_bytes());
        self.emit(short_val)?;

        let end_pos = u16::try_from(self.bytecode.len())
            .map_err(|_| "Jump offset overflow on embedded".to_string())?;
        self.bytecode[end_patch..end_patch + 2].copy_from_slice(&end_pos.to_le_bytes());
        Ok(())
    }

    fn intern_string(&mut self, s: &str) -> Result<u16, String> {
        let idx = if let Some(pos) = self.strings.iter().position(|x| x == s) {
            pos
        } else {
            let pos = self.strings.len();
            self.strings.push(s.to_string());
            pos
        };
        u16::try_from(idx).map_err(|_| "String pool exceeded u16 capacity on embedded".to_string())
    }

    fn compile_var_binding(
        &mut self,
        name: &str,
        type_hint: Option<&ifa_types::ast::TypeHint>,
        value: &Expression,
    ) -> Result<(), String> {
        if let Some(ifa_types::ast::TypeHint::Custom(struct_name)) = type_hint
            && let Some(canonical_fields) = self.struct_defs.get(struct_name).cloned()
        {
            if let ExprKind::Map(entries) = &value.kind {
                let count = u8::try_from(canonical_fields.len())
                    .map_err(|_| "Embedded static struct exceeds 255-field limit".to_string())?;
                let mut by_name = std::collections::HashMap::with_capacity(entries.len());
                for (k, v) in entries {
                    let ExprKind::String(field_name) = &k.kind else {
                        return Err("Embedded structs require static string field names".into());
                    };
                    if by_name.insert(field_name.as_str(), v).is_some() {
                        return Err(format!(
                            "Duplicate field '{}' in struct '{}' initializer",
                            field_name, struct_name
                        ));
                    }
                }
                for field_name in &canonical_fields {
                    let expr = by_name.remove(field_name.as_str()).ok_or_else(|| {
                        format!(
                            "Missing field '{}' in struct '{}' initializer",
                            field_name, struct_name
                        )
                    })?;
                    self.compile_expression(expr)?;
                }
                if let Some((extra, _)) = by_name.into_iter().next() {
                    return Err(format!(
                        "Unknown field '{}' for struct '{}'",
                        extra, struct_name
                    ));
                }
                self.emit(OpCode::BuildList)?;
                self.emit_u8(count);
            } else {
                self.compile_expression(value)?;
            }
            self.record_layouts
                .insert(name.to_string(), canonical_fields);
        } else {
            if let ExprKind::Map(entries) = &value.kind {
                let mut fields = Vec::with_capacity(entries.len());
                for (k, _) in entries {
                    match &k.kind {
                        ExprKind::String(field_name) => {
                            if fields.contains(field_name) {
                                return Err(format!(
                                    "Duplicate field '{}' in embedded record '{}'",
                                    field_name, name
                                ));
                            }
                            fields.push(field_name.clone());
                        }
                        _ => {
                            return Err("Embedded records require static string field names".into());
                        }
                    }
                }
                self.record_layouts.insert(name.to_string(), fields);
            }
            self.compile_expression(value)?;
        }

        let idx = if let Some(&existing) = self.locals.get(name) {
            existing
        } else {
            let next_idx = self.locals.len();
            if next_idx >= 32 {
                return Err("Too many local variables for embedded target (max 32)".to_string());
            }
            let idx = next_idx as u8;
            self.locals.insert(name.to_string(), idx);
            idx
        };
        self.emit(OpCode::StoreLocal)?;
        self.emit_u8(idx);
        Ok(())
    }

    fn compile_statement(&mut self, stmt: &Statement) -> Result<(), String> {
        match stmt {
            Statement::VarDecl {
                name,
                type_hint,
                value,
                ..
            } => {
                self.compile_var_binding(name, type_hint.as_ref(), value)?;
            }
            Statement::Const { name, value, .. } => {
                self.compile_var_binding(name, None, value)?;
            }
            Statement::Assignment { target, value, .. } => match target {
                AssignTarget::Variable(name) => {
                    let &idx = self
                        .locals
                        .get(name)
                        .ok_or_else(|| format!("Undefined variable '{}'", name))?;
                    self.compile_expression(value)?;
                    self.emit(OpCode::StoreLocal)?;
                    self.emit_u8(idx);
                }
                AssignTarget::Index { name, index } => {
                    let &idx = self
                        .locals
                        .get(name)
                        .ok_or_else(|| format!("Undefined array '{}'", name))?;
                    self.emit(OpCode::LoadLocal)?;
                    self.emit_u8(idx);
                    self.compile_expression(index)?;
                    self.compile_expression(value)?;
                    self.emit(OpCode::SetIndex)?;
                }
                AssignTarget::Field { object, fields } => {
                    if fields.len() != 1 {
                        return Err(
                            "Nested field assignment is not supported on embedded".to_string()
                        );
                    }
                    let &local_idx = self
                        .locals
                        .get(object)
                        .ok_or_else(|| format!("Undefined record '{}'", object))?;
                    let layout = self.record_layouts.get(object).ok_or_else(|| {
                        format!(
                            "Variable '{}' does not have a static embedded record layout",
                            object
                        )
                    })?;
                    let field_idx =
                        layout.iter().position(|f| f == &fields[0]).ok_or_else(|| {
                            format!(
                                "Unknown field '{}' on embedded record '{}'",
                                fields[0], object
                            )
                        })?;
                    self.emit(OpCode::LoadLocal)?;
                    self.emit_u8(local_idx);
                    self.emit(OpCode::PushInt)?;
                    self.emit_i32(field_idx as i32);
                    self.compile_expression(value)?;
                    self.emit(OpCode::SetIndex)?;
                }
                AssignTarget::Dereference(addr_expr) => {
                    // EmbeddedVm Store32 pops addr first, then val: push val, then push addr
                    self.compile_expression(value)?;
                    self.compile_expression(addr_expr)?;
                    self.emit(OpCode::Store32)?;
                }
            },
            Statement::Instruction { call, .. } => {
                self.compile_odu_call(call, false)?;
            }
            Statement::If {
                condition,
                then_body,
                else_body,
                ..
            } => {
                self.compile_expression(condition)?;
                self.emit(OpCode::JumpIfFalse)?;
                let else_patch = self.bytecode.len();
                self.emit_u16(0);

                for s in then_body {
                    self.compile_statement(s)?;
                }

                if let Some(else_stmts) = else_body {
                    self.emit(OpCode::Jump)?;
                    let end_patch = self.bytecode.len();
                    self.emit_u16(0);

                    let else_start = u16::try_from(self.bytecode.len())
                        .map_err(|_| "Jump offset overflow on embedded".to_string())?;
                    self.bytecode[else_patch..else_patch + 2]
                        .copy_from_slice(&else_start.to_le_bytes());

                    for s in else_stmts {
                        self.compile_statement(s)?;
                    }

                    let end_pos = u16::try_from(self.bytecode.len())
                        .map_err(|_| "Jump offset overflow on embedded".to_string())?;
                    self.bytecode[end_patch..end_patch + 2].copy_from_slice(&end_pos.to_le_bytes());
                } else {
                    let end_pos = u16::try_from(self.bytecode.len())
                        .map_err(|_| "Jump offset overflow on embedded".to_string())?;
                    self.bytecode[else_patch..else_patch + 2]
                        .copy_from_slice(&end_pos.to_le_bytes());
                }
            }
            Statement::While {
                condition, body, ..
            } => {
                let loop_start = u16::try_from(self.bytecode.len())
                    .map_err(|_| "Loop offset overflow on embedded".to_string())?;
                self.compile_expression(condition)?;
                self.emit(OpCode::JumpIfFalse)?;
                let exit_patch = self.bytecode.len();
                self.emit_u16(0);

                for s in body {
                    self.compile_statement(s)?;
                }

                self.emit(OpCode::Jump)?;
                self.emit_u16(loop_start);

                let loop_end = u16::try_from(self.bytecode.len())
                    .map_err(|_| "Loop offset overflow on embedded".to_string())?;
                self.bytecode[exit_patch..exit_patch + 2].copy_from_slice(&loop_end.to_le_bytes());
            }
            Statement::Ailewu { body, .. } => {
                for s in body {
                    self.compile_statement(s)?;
                }
            }
            Statement::Yield { duration, .. } => {
                let hint_us = match &duration.kind {
                    ExprKind::Int(v) => u32::try_from(*v)
                        .map_err(|_| "Yield duration out of u32 range on embedded".to_string())?,
                    _ => return Err("Embedded yield requires a constant u32 duration".to_string()),
                };
                self.emit(OpCode::Yield)?;
                self.emit_u32(hint_us);
            }
            Statement::Ase { .. } | Statement::Opon { .. } | Statement::IwaDef(_) => {
                // Compile-time directives erased in embedded bytecode
            }
            Statement::Expr { expr, span: _ } => {
                self.compile_expression(expr)?;
                self.emit(OpCode::Pop)?;
            }
            Statement::Return { value, .. } => {
                if let Some(val) = value {
                    self.compile_expression(val)?;
                } else {
                    self.emit(OpCode::PushNull)?;
                }
                self.emit(OpCode::Return)?;
            }
            Statement::EseDef {
                name, params, body, ..
            } => {
                let fn_entry = self.bytecode.len();
                self.functions.insert(name.clone(), fn_entry);

                // Scope locals for this function
                if params.len() > 16 {
                    return Err(format!(
                        "Function '{}' has {} parameters; embedded profile allows at most 16",
                        name,
                        params.len()
                    ));
                }
                let old_locals = std::mem::take(&mut self.locals);
                let old_layouts = std::mem::take(&mut self.record_layouts);

                // Map parameters to local slots (and bind struct layouts if typed)
                for (i, param) in params.iter().enumerate() {
                    self.locals.insert(param.name.clone(), i as u8);
                    if let Some(ifa_types::ast::TypeHint::Custom(struct_name)) = &param.type_hint
                        && let Some(fields) = self.struct_defs.get(struct_name).cloned()
                    {
                        self.record_layouts.insert(param.name.clone(), fields);
                    }
                }

                for s in body {
                    self.compile_statement(s)?;
                }

                // Default return null if function didn't end with return
                let last_is_ret = body
                    .last()
                    .map(|s| matches!(s, Statement::Return { .. }))
                    .unwrap_or(false);
                if !last_is_ret {
                    self.emit(OpCode::PushNull)?;
                    self.emit(OpCode::Return)?;
                }

                self.locals = old_locals;
                self.record_layouts = old_layouts;
            }
            Statement::StructDef { .. } => {}
            _ => {
                return Err(format!(
                    "Statement type {:?} not supported on embedded",
                    stmt
                ));
            }
        }
        Ok(())
    }

    fn compile_odu_call(&mut self, call: &OduCall, push_result: bool) -> Result<(), String> {
        match (&call.domain, call.method.as_str()) {
            (OduDomain::Irosu, "fo" | "println") => {
                if call.args.len() != 1 {
                    return Err("Irosu.fo expects exactly 1 argument on embedded".to_string());
                }
                self.compile_expression(&call.args[0])?;
                self.emit(OpCode::Print)?;
                if push_result {
                    self.emit(OpCode::PushNull)?;
                }
            }
            (OduDomain::Irosu, "so" | "print") => {
                if call.args.len() != 1 {
                    return Err("Irosu.so expects exactly 1 argument on embedded".to_string());
                }
                self.compile_expression(&call.args[0])?;
                self.emit(OpCode::PrintRaw)?;
                if push_result {
                    self.emit(OpCode::PushNull)?;
                }
            }
            (OduDomain::Odi, "addr" | "ref") => {
                if call.args.len() != 1 {
                    return Err("Odi.addr expects 1 constant u32 address".to_string());
                }
                let addr = match &call.args[0].kind {
                    ExprKind::Int(v) => u32::try_from(*v)
                        .map_err(|_| "MMIO address out of u32 range on embedded".to_string())?,
                    _ => return Err("Odi.addr requires an integer literal address".to_string()),
                };
                self.emit(OpCode::Ref)?;
                self.emit_u32(addr);
                if !push_result {
                    self.emit(OpCode::Pop)?;
                }
            }
            (OduDomain::Odi, method @ ("write8" | "write16" | "write32")) => {
                if call.args.len() != 2 {
                    return Err(format!("Odi.{method} expects (addr, val)"));
                }
                // Stack order for Store*: push val first, then push addr
                self.compile_expression(&call.args[1])?;
                if let ExprKind::Int(raw_addr) = &call.args[0].kind {
                    let addr = u32::try_from(*raw_addr)
                        .map_err(|_| "MMIO address out of u32 range".to_string())?;
                    self.emit(OpCode::Ref)?;
                    self.emit_u32(addr);
                } else {
                    self.compile_expression(&call.args[0])?;
                }
                match method {
                    "write8" => self.emit(OpCode::Store8)?,
                    "write16" => self.emit(OpCode::Store16)?,
                    _ => self.emit(OpCode::Store32)?,
                }
                if push_result {
                    self.emit(OpCode::PushNull)?;
                }
            }
            (OduDomain::Odi, method @ ("read8" | "read16" | "read32")) => {
                if call.args.len() != 1 {
                    return Err(format!("Odi.{method} expects (addr)"));
                }
                if let ExprKind::Int(raw_addr) = &call.args[0].kind {
                    let addr = u32::try_from(*raw_addr)
                        .map_err(|_| "MMIO address out of u32 range".to_string())?;
                    self.emit(OpCode::Ref)?;
                    self.emit_u32(addr);
                } else {
                    self.compile_expression(&call.args[0])?;
                }
                match method {
                    "read8" => self.emit(OpCode::Load8)?,
                    "read16" => self.emit(OpCode::Load16)?,
                    _ => self.emit(OpCode::Load32)?,
                }
                if !push_result {
                    self.emit(OpCode::Pop)?;
                }
            }
            (OduDomain::Oyeku, "sun" | "duro" | "sleep") => {
                if call.args.len() != 1 {
                    return Err(
                        "Oyeku.sun expects 1 constant millisecond duration on embedded".to_string(),
                    );
                }
                let ms = match &call.args[0].kind {
                    ExprKind::Int(v) => u32::try_from(*v)
                        .map_err(|_| "Sleep duration out of u32 range".to_string())?,
                    _ => {
                        return Err("Oyeku.sun requires an integer literal duration on embedded"
                            .to_string());
                    }
                };
                self.emit(OpCode::Yield)?;
                self.emit_u32(ms.saturating_mul(1000));
                if push_result {
                    self.emit(OpCode::PushNull)?;
                }
            }
            _ => {
                return Err(format!(
                    "Domain call '{}.{}' is not supported on embedded profile",
                    call.domain, call.method
                ));
            }
        }
        Ok(())
    }

    fn compile_expression(&mut self, expr: &Expression) -> Result<(), String> {
        match &expr.kind {
            ExprKind::Int(val) => {
                let v = i32::try_from(*val).map_err(|_| {
                    format!(
                        "Integer literal {} out of i32 range for embedded target",
                        val
                    )
                })?;
                self.emit(OpCode::PushInt)?;
                self.emit_i32(v);
            }
            ExprKind::Float(val) => {
                self.emit(OpCode::PushFloat)?;
                self.bytecode
                    .extend_from_slice(&(*val as f32).to_le_bytes());
            }
            ExprKind::Bool(true) => {
                self.emit(OpCode::PushTrue)?;
            }
            ExprKind::Bool(false) => {
                self.emit(OpCode::PushFalse)?;
            }
            ExprKind::Nil => {
                self.emit(OpCode::PushNull)?;
            }
            ExprKind::String(s) => {
                let u16_idx = self.intern_string(s)?;
                self.emit(OpCode::PushStr)?;
                self.emit_u16(u16_idx);
            }
            ExprKind::Identifier(name) => {
                if let Some(&idx) = self.locals.get(name) {
                    self.emit(OpCode::LoadLocal)?;
                    self.emit_u8(idx);
                } else {
                    return Err(format!("Undefined variable '{}'", name));
                }
            }
            ExprKind::UnaryOp { op, expr: inner } => {
                self.compile_expression(inner)?;
                match op {
                    UnaryOperator::Neg => self.emit(OpCode::Neg)?,
                    UnaryOperator::Not => self.emit(OpCode::Not)?,
                    UnaryOperator::Dereference => self.emit(OpCode::Load32)?,
                    _ => return Err(format!("Unary op '{:?}' not supported on embedded", op)),
                }
            }
            ExprKind::BinaryOp { left, op, right } => match op {
                BinaryOperator::And => self.compile_short_circuit_bool(left, right, false)?,
                BinaryOperator::Or => self.compile_short_circuit_bool(left, right, true)?,
                _ => {
                    self.compile_expression(left)?;
                    self.compile_expression(right)?;
                    match op {
                        BinaryOperator::Add => self.emit(OpCode::Add)?,
                        BinaryOperator::Sub => self.emit(OpCode::Sub)?,
                        BinaryOperator::Mul => self.emit(OpCode::Mul)?,
                        BinaryOperator::Div => self.emit(OpCode::Div)?,
                        BinaryOperator::Mod => self.emit(OpCode::Mod)?,
                        BinaryOperator::Eq => self.emit(OpCode::Eq)?,
                        BinaryOperator::NotEq => self.emit(OpCode::Ne)?,
                        BinaryOperator::Lt => self.emit(OpCode::Lt)?,
                        BinaryOperator::LtEq => self.emit(OpCode::Le)?,
                        BinaryOperator::Gt => self.emit(OpCode::Gt)?,
                        BinaryOperator::GtEq => self.emit(OpCode::Ge)?,
                        _ => return Err(format!("Binary op '{:?}' not supported on embedded", op)),
                    }
                }
            },
            ExprKind::OduCall(call) => {
                self.compile_odu_call(call, true)?;
            }
            ExprKind::List(items) => {
                let count = u8::try_from(items.len()).map_err(|_| {
                    "Embedded fixed array exceeds 255-element literal limit".to_string()
                })?;
                for item in items {
                    self.compile_expression(item)?;
                }
                self.emit(OpCode::BuildList)?;
                self.emit_u8(count);
            }
            ExprKind::Map(entries) => {
                let count = u8::try_from(entries.len())
                    .map_err(|_| "Embedded static record exceeds 255-field limit".to_string())?;
                for (k, v) in entries {
                    if !matches!(k.kind, ExprKind::String(_)) {
                        return Err(
                            "Embedded records require static string field names".to_string()
                        );
                    }
                    self.compile_expression(v)?;
                }
                self.emit(OpCode::BuildList)?;
                self.emit_u8(count);
            }
            ExprKind::Index { object, index, .. } => {
                self.compile_expression(object)?;
                self.compile_expression(index)?;
                self.emit(OpCode::GetIndex)?;
            }
            ExprKind::Get { object, name, .. } => {
                if let ExprKind::Identifier(var) = &object.kind
                    && let Some(layout) = self.record_layouts.get(var)
                    && let Some(field_idx) = layout.iter().position(|f| f == name)
                {
                    let &local_idx = self
                        .locals
                        .get(var)
                        .ok_or_else(|| format!("Undefined record '{}'", var))?;
                    self.emit(OpCode::LoadLocal)?;
                    self.emit_u8(local_idx);
                    self.emit(OpCode::PushInt)?;
                    self.emit_i32(field_idx as i32);
                    self.emit(OpCode::GetIndex)?;
                } else {
                    return Err(format!(
                        "Field access '.{}' requires a statically known embedded record",
                        name
                    ));
                }
            }
            ExprKind::Call { name, args } => {
                let arg_count = u8::try_from(args.len())
                    .map_err(|_| "Too many arguments for embedded call".to_string())?;
                // Push arguments in order
                for arg in args {
                    self.compile_expression(arg)?;
                }
                self.emit(OpCode::Call)?;
                let addr_pos = self.bytecode.len();
                self.emit_u16(0); // Placeholder to patch in second pass
                self.emit_u8(arg_count);
                self.forward_calls.push((addr_pos, name.clone(), arg_count));
            }
            _ => {
                return Err(format!(
                    "Expression type {:?} not supported on embedded",
                    expr
                ));
            }
        }
        Ok(())
    }
}
