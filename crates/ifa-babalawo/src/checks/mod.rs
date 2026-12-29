pub mod expressions;
pub mod resources;
pub mod statements;
pub mod types;

pub(crate) use expressions::*;
pub(crate) use resources::*;
pub(crate) use statements::*;
pub(crate) use types::*;

// # Compile-Time Checks
//
// Static analysis checks for Ifá-Lang programs.
// Ported from legacy/src/linter.py and legacy/src/validator.py

use crate::Severity;
use crate::diagnose::Babalawo;
use crate::effects::EffectChecker;
use crate::iwa::IwaEngine;
use crate::movement::{MoveCheckResult, MoveTracker};
use crate::taboo::TabooEnforcer;
use ifa_types::ast::{Expression, Program, Statement, TypeHint, Visibility};
use std::collections::{HashMap, HashSet};

/// Context for linting - tracks state as we walk the AST
#[derive(Debug)]
pub struct LintContext {
    /// Variables that have been defined (with their declaration span)
    pub defined_vars: HashMap<String, ifa_types::ast::Span>,
    /// Variables that have been used
    pub used_vars: HashSet<String>,
    /// Variable types (for static type checking)
    /// Key: variable name, Value: declared type
    pub var_types: HashMap<String, TypeHint>,
    /// Variable and function visibility
    pub var_visibility: HashMap<String, Visibility>,
    /// The domain (Odu) where the variable was defined, if any
    pub var_domain: HashMap<String, Option<String>>,
    /// Imports
    pub imports: HashSet<String>,
    /// Current function name (if inside one)
    pub current_function: Option<String>,
    /// Whether we've seen a return in current function
    pub has_return: bool,
    /// Resource lifecycle tracking (open -> close)
    pub open_resources: HashMap<String, (usize, usize)>, // resource -> (line, col)
    /// Ìwà Engine - resource lifecycle validation
    pub iwa_engine: IwaEngine,
    /// Èèwọ̀ Enforcer - architectural constraints
    pub taboo_enforcer: TabooEnforcer,
    /// Whether we're inside an ailewu (unsafe) block
    pub in_ailewu: bool,
    /// Active #opon directive size (if declared)
    pub opon_size: Option<String>,
    /// Whether currently inside an async (daro) function
    pub in_async_function: bool,
    /// Current domain (class/odu) name, for visibility scoping
    pub current_domain: Option<String>,
    /// H1: Move tracker — enforces linear type discipline at actor boundaries.
    pub move_tracker: MoveTracker,
    /// H4: Whether currently inside a parallel execution body (e.g. iwori.yipo.ori)
    pub in_parallel_body: bool,
    /// H4: Variables declared locally inside the parallel body
    pub parallel_locals: HashSet<String>,
    /// Whether strict mode is active (abo; directive)
    pub is_strict: bool,
    /// Effect checker — enforces side-effect boundaries
    pub effect_checker: EffectChecker,
    /// Declared or transitively inferred function effects
    pub fn_effects: HashMap<String, Vec<ifa_types::ast::Effect>>,
    /// Direct user-function callees for unannotated functions (used for transitive effect inference)
    pub fn_callees: HashMap<String, Vec<String>>,
    /// Names of functions without explicit `effects(...)` or `iranti` annotations
    pub unannotated_fns: HashSet<String>,
    /// Aliases defined in the program
    pub aliases: HashMap<String, Box<Expression>>,
    /// Target environment for feature validation
    pub target: Target,
    /// Registered Iwa definitions (Protocol/Trait)
    pub iwa_defs: HashMap<String, ifa_types::ast::IwaDef>,
    /// Registered Enum definitions (name -> variant names) for exhaustiveness checking
    pub enum_defs: HashMap<String, Vec<String>>,
    /// Variables that are strictly isolated (iso capability)
    pub iso_vars: HashSet<String>,
    /// Whether the current control flow path has diverged (return, break, continue)
    pub is_divergent: bool,
    /// Domains already called in the current program/scope (for `taboo: A -> B;` sequence checks)
    pub seen_domains: HashSet<String>,
    /// Current lexical Ẹbọ epoch nesting depth
    pub epoch_depth: usize,
    /// Epoch nesting depth at entry of the current function
    pub fn_epoch_depth: usize,
    /// Epoch depth at which each variable was declared
    pub var_decl_epoch: HashMap<String, usize>,
    /// Flow-sensitive epoch origin depth for variables holding second-class pointers
    pub var_ptr_origin: HashMap<String, usize>,
    /// Current AST recursion depth in `check_statement`/`check_expression`
    pub recursion_depth: usize,
}

impl Default for LintContext {
    fn default() -> Self {
        Self::new(Target::default())
    }
}

impl LintContext {
    pub fn new(target: Target) -> Self {
        Self {
            defined_vars: HashMap::new(),
            used_vars: HashSet::new(),
            var_types: HashMap::new(),
            var_visibility: HashMap::new(),
            var_domain: HashMap::new(),
            imports: HashSet::new(),
            current_function: None,
            has_return: false,
            open_resources: HashMap::new(),
            iwa_engine: IwaEngine::new(true),
            taboo_enforcer: TabooEnforcer::new(),
            in_ailewu: false,
            opon_size: None,
            in_async_function: false,
            current_domain: None,
            move_tracker: MoveTracker::new(),
            in_parallel_body: false,
            parallel_locals: HashSet::new(),
            is_strict: false,
            effect_checker: EffectChecker::new(),
            fn_effects: HashMap::new(),
            fn_callees: HashMap::new(),
            unannotated_fns: HashSet::new(),
            aliases: HashMap::new(),
            target,
            iwa_defs: HashMap::new(),
            enum_defs: HashMap::new(),
            iso_vars: HashSet::new(),
            is_divergent: false,
            seen_domains: HashSet::new(),
            epoch_depth: 0,
            fn_epoch_depth: 0,
            var_decl_epoch: HashMap::new(),
            var_ptr_origin: HashMap::new(),
            recursion_depth: 0,
        }
    }

    pub fn merge_ptr_origins(
        a: &HashMap<String, usize>,
        b: &HashMap<String, usize>,
    ) -> HashMap<String, usize> {
        let mut merged = a.clone();
        for (k, &v) in b {
            merged
                .entry(k.clone())
                .and_modify(|cur| *cur = (*cur).max(v))
                .or_insert(v);
        }
        merged
    }

    pub fn define_var(&mut self, name: &str, span: ifa_types::ast::Span, visibility: Visibility) {
        self.defined_vars.insert(name.to_string(), span);
        self.var_visibility.insert(name.to_string(), visibility);
        self.var_domain
            .insert(name.to_string(), self.current_domain.clone());
        self.var_decl_epoch
            .insert(name.to_string(), self.epoch_depth);
        self.move_tracker.declare(name);
    }

    /// Define a variable with a type hint
    pub fn define_var_typed(
        &mut self,
        name: &str,
        type_hint: TypeHint,
        span: ifa_types::ast::Span,
        visibility: Visibility,
    ) {
        self.defined_vars.insert(name.to_string(), span);
        self.var_types.insert(name.to_string(), type_hint);
        self.var_visibility.insert(name.to_string(), visibility);
        self.var_domain
            .insert(name.to_string(), self.current_domain.clone());
        self.move_tracker.declare(name);
    }

    pub fn use_var(&mut self, name: &str) {
        self.used_vars.insert(name.to_string());
    }

    /// Get the declared type of a variable (if statically typed)
    pub fn get_var_type(&self, name: &str) -> Option<&TypeHint> {
        self.var_types.get(name)
    }

    /// Get the visibility of a variable
    pub fn get_var_visibility(&self, name: &str) -> Option<&Visibility> {
        self.var_visibility.get(name)
    }

    /// Get the domain where a variable was defined
    pub fn get_var_domain(&self, name: &str) -> Option<&Option<String>> {
        self.var_domain.get(name)
    }

    /// Check if a symbol is accessible from the current context
    pub fn is_accessible(&self, visibility: &Visibility, target_domain: Option<&String>) -> bool {
        match visibility {
            Visibility::Public | Visibility::Crate => true,
            Visibility::Private => {
                if let Some(target) = target_domain {
                    // Must be in the same domain to access private members
                    self.current_domain.as_ref() == Some(target)
                } else {
                    // Top-level privates are accessible within the same file (linting unit)
                    true
                }
            }
        }
    }

    pub fn enter_function(&mut self, name: &str, is_async: bool) {
        self.current_function = Some(name.to_string());
        self.has_return = false;
        self.in_async_function = is_async;
        self.fn_epoch_depth = self.epoch_depth;
    }

    pub fn exit_function(&mut self) {
        self.current_function = None;
        self.has_return = false;
        self.in_async_function = false;
        self.fn_epoch_depth = 0;
    }

    pub fn enter_domain(&mut self, name: &str) {
        self.current_domain = Some(name.to_string());
    }

    pub fn exit_domain(&mut self) {
        self.current_domain = None;
    }
}

use crate::target_check::{check_expression_target, check_statement_target};
use ifa_types::target::Target;

/// Configuration for the Babalawo linter
#[derive(Debug, Clone)]
pub struct BabalawoConfig {
    /// Include wisdom/proverbs in diagnostics (slower)
    pub include_wisdom: bool,
    /// Custom taboos (caller, callee) to enforce during checking
    pub taboos: Vec<(String, String)>,
    /// Target environment for capability checking
    pub target: Target,
}

impl Default for BabalawoConfig {
    fn default() -> Self {
        Self {
            include_wisdom: true,
            taboos: Vec::new(),
            target: Target::default(),
        }
    }
}

/// Check a program with default configuration
pub fn check_program(program: &Program, filename: &str) -> Babalawo {
    check_program_with_config(program, filename, BabalawoConfig::default())
}

/// Check a program with custom configuration (returns diagnostics only)
pub fn check_program_with_config(
    program: &Program,
    filename: &str,
    config: BabalawoConfig,
) -> Babalawo {
    let (babalawo, _) = analyze_program(program, filename, config);
    babalawo
}

/// Analyze a program returning both diagnostics and symbol context
pub fn analyze_program(
    program: &Program,
    filename: &str,
    config: BabalawoConfig,
) -> (Babalawo, LintContext) {
    let mut babalawo = Babalawo::new();
    if !config.include_wisdom {
        babalawo = babalawo.fast();
    }
    let mut ctx = LintContext::new(config.target);

    // Register taboos from config
    for (source, target) in &config.taboos {
        ctx.taboo_enforcer.add_taboo(source, "", target, "", false);
    }

    // First pass: collect definitions
    for stmt in &program.statements {
        collect_definitions(stmt, &mut ctx);
    }
    propagate_unannotated_effects(&mut ctx);
    babalawo.is_strict = ctx.is_strict;

    // Second pass: check for issues (including Ìwà and Èèwọ̀)
    for stmt in &program.statements {
        check_statement(stmt, &mut ctx, &mut babalawo, filename);
    }

    // Final checks
    check_unused_vars(&ctx, &mut babalawo, filename);
    check_unclosed_resources(&ctx, &mut babalawo, filename);
    crate::taint::check_taint(program, &mut babalawo, filename);

    // Ìwà Engine: check resource balance
    if !ctx.iwa_engine.check_balance() {
        for debt in ctx.iwa_engine.unclosed_resources() {
            babalawo.error(
                "UNCLOSED_RESOURCE",
                &format!(
                    "Resource '{}' opened at line {} was never closed (needs '{}')",
                    debt.opener, debt.line, debt.required
                ),
                filename,
                debt.line,
                debt.column,
            );
        }
    }

    // Èèwọ̀ Enforcer: check taboo violations
    if !ctx.taboo_enforcer.is_clean() {
        for v in ctx.taboo_enforcer.get_violations() {
            babalawo.error(
                "TABOO_VIOLATION",
                &format!(
                    "Forbidden dependency: '{}' cannot call '{}'",
                    v.caller, v.callee
                ),
                filename,
                v.line,
                v.column,
            );
        }
    }

    // #opon ailopin check — warn about embedded incompatibility
    if ctx.opon_size.as_deref() == Some("ailopin") {
        babalawo.warning(
            "OPON_AILOPIN_UNBOUNDED",
            "#opon ailopin declares unbounded memory — this is incompatible with embedded targets (Ilẹ̀ tier). \
             Use #opon kekere, arinrin, or nla for bare-metal deployments.",
            filename,
            1,
            1,
        );
    }

    (babalawo, ctx)
}

/// Collect variable and function definitions + Taboos and Opon directives
fn collect_definitions(stmt: &Statement, ctx: &mut LintContext) {
    match stmt {
        Statement::VarDecl {
            name,
            type_hint,
            span,
            visibility,
            ..
        } => {
            if let Some(th) = type_hint {
                ctx.define_var_typed(name, th.clone(), span.clone(), *visibility);
            } else {
                ctx.define_var(name, span.clone(), *visibility);
            }
        }
        Statement::Const {
            name,
            value: _,
            visibility,
            span,
        } => {
            ctx.define_var(name, span.clone(), *visibility);
        }
        Statement::Alias { name, target, span } => {
            ctx.aliases.insert(name.clone(), target.clone());
            // An alias also reserves a local name
            ctx.define_var(name, span.clone(), Visibility::Private);
        }
        Statement::EseDef {
            name,
            params,
            body,
            span,
            visibility,
            effects,
            return_type: _,
            is_iranti,
        } => {
            ctx.define_var(name, span.clone(), *visibility);
            let mut declared = effects.clone();
            if *is_iranti && !declared.contains(&ifa_types::ast::Effect::Pure) {
                declared.push(ifa_types::ast::Effect::Pure);
            }
            if !declared.is_empty() {
                ctx.fn_effects.insert(name.clone(), declared);
            } else {
                ctx.unannotated_fns.insert(name.clone());
                let mut direct_effects = Vec::new();
                let mut callees = Vec::new();
                for s in body {
                    collect_stmt_effects_and_callees(s, &mut direct_effects, &mut callees);
                }
                ctx.fn_effects.insert(name.clone(), direct_effects);
                ctx.fn_callees.insert(name.clone(), callees);
            }
            // Parameters are also definitions within the function (private by default)
            for param in params {
                if let Some(th) = &param.type_hint {
                    ctx.define_var_typed(
                        &param.name,
                        th.clone(),
                        span.clone(),
                        Visibility::Private,
                    ); // Simplification: param uses Ese span
                } else {
                    ctx.define_var(&param.name, span.clone(), Visibility::Private);
                }
            }
            for s in body {
                collect_definitions(s, ctx);
            }
        }
        Statement::EnumDef {
            name,
            span,
            visibility,
            ..
        } => {
            ctx.define_var(name, span.clone(), *visibility);
        }
        Statement::For {
            var,
            iterable: _,
            body,
            span,
        } => {
            ctx.define_var(var, span.clone(), Visibility::Private);
            for s in body {
                collect_definitions(s, ctx);
            }
        }
        Statement::If {
            then_body,
            else_body,
            ..
        } => {
            for s in then_body {
                collect_definitions(s, ctx);
            }
            if let Some(else_stmts) = else_body {
                for s in else_stmts {
                    collect_definitions(s, ctx);
                }
            }
        }
        Statement::While { body, .. } => {
            for s in body {
                collect_definitions(s, ctx);
            }
        }
        Statement::Try {
            try_body,
            catch_var,
            catch_body,
            finally_body,
            span,
        } => {
            for s in try_body {
                collect_definitions(s, ctx);
            }
            ctx.define_var(catch_var, span.clone(), Visibility::Private);
            for s in catch_body {
                collect_definitions(s, ctx);
            }
            if let Some(fb) = finally_body {
                for s in fb {
                    collect_definitions(s, ctx);
                }
            }
        }
        // Register taboo declarations for enforcement
        Statement::Taboo { source, target, .. } => {
            ctx.taboo_enforcer.add_taboo(source, "", target, "", false);
        }
        // Opon directives — store for cross-check
        Statement::Opon { size, .. } => {
            ctx.opon_size = Some(size.clone());
        }
        // Strict mode directive
        Statement::Abo { .. } => {
            ctx.is_strict = true;
        }
        Statement::Import { path, names, span } => {
            if let Some(n) = names {
                for name in n {
                    ctx.define_var(name, span.clone(), Visibility::Private);
                }
            } else if let Some(last) = path.last() {
                ctx.define_var(last, span.clone(), Visibility::Private);
            }
            ctx.imports.insert(path.join("."));
        }
        Statement::Ebo {
            body: Some(stmts), ..
        } => {
            for s in stmts {
                collect_definitions(s, ctx);
            }
        }
        Statement::Defer { body, .. } | Statement::Ailewu { body, .. } => {
            for s in body {
                collect_definitions(s, ctx);
            }
        }
        Statement::Match { arms, .. } => {
            for arm in arms {
                for s in &arm.body {
                    collect_definitions(s, ctx);
                }
            }
        }
        Statement::IwaDef(def) => {
            ctx.define_var(&def.name, def.span.clone(), Visibility::Public);
            for method in &def.methods {
                for param in &method.params {
                    if let Some(th) = &param.type_hint {
                        ctx.define_var_typed(
                            &param.name,
                            th.clone(),
                            method.span.clone(),
                            Visibility::Private,
                        );
                    } else {
                        ctx.define_var(&param.name, method.span.clone(), Visibility::Private);
                    }
                }
            }
        }
        _ => {}
    }
}

fn collect_expr_effects_and_callees(
    expr: &Expression,
    effects: &mut Vec<ifa_types::ast::Effect>,
    callees: &mut Vec<String>,
) {
    use ifa_types::ast::ExprKind;
    match &expr.kind {
        ExprKind::OduCall(call) => {
            for eff in crate::effects::domain_effects(call.domain) {
                if eff != ifa_types::ast::Effect::Pure && !effects.contains(&eff) {
                    effects.push(eff);
                }
            }
            for arg in &call.args {
                collect_expr_effects_and_callees(arg, effects, callees);
            }
        }
        ExprKind::Call { name, args } => {
            if !callees.contains(name) {
                callees.push(name.clone());
            }
            for arg in args {
                collect_expr_effects_and_callees(arg, effects, callees);
            }
        }
        ExprKind::MethodCall { object, args, .. } => {
            collect_expr_effects_and_callees(object, effects, callees);
            for arg in args {
                collect_expr_effects_and_callees(arg, effects, callees);
            }
        }
        ExprKind::BinaryOp { left, right, .. } => {
            collect_expr_effects_and_callees(left, effects, callees);
            collect_expr_effects_and_callees(right, effects, callees);
        }
        ExprKind::UnaryOp { expr, .. }
        | ExprKind::Try(expr)
        | ExprKind::Await(expr)
        | ExprKind::MoveExpr(expr)
        | ExprKind::Iso(expr) => collect_expr_effects_and_callees(expr, effects, callees),
        ExprKind::List(items) | ExprKind::Set(items) => {
            for item in items {
                collect_expr_effects_and_callees(item, effects, callees);
            }
        }
        ExprKind::Map(entries) => {
            for (k, v) in entries {
                collect_expr_effects_and_callees(k, effects, callees);
                collect_expr_effects_and_callees(v, effects, callees);
            }
        }
        ExprKind::Index { object, index, .. } => {
            collect_expr_effects_and_callees(object, effects, callees);
            collect_expr_effects_and_callees(index, effects, callees);
        }
        ExprKind::Get { object, .. } => {
            collect_expr_effects_and_callees(object, effects, callees);
        }
        ExprKind::InterpolatedString { parts } => {
            for part in parts {
                if let ifa_types::ast::InterpolatedPart::Expression(e) = part {
                    collect_expr_effects_and_callees(e, effects, callees);
                }
            }
        }
        ExprKind::Lambda { body, .. } => {
            for s in body {
                collect_stmt_effects_and_callees(s, effects, callees);
            }
        }
        _ => {}
    }
}

fn collect_stmt_effects_and_callees(
    stmt: &Statement,
    effects: &mut Vec<ifa_types::ast::Effect>,
    callees: &mut Vec<String>,
) {
    match stmt {
        Statement::Expr { expr, .. }
        | Statement::VarDecl { value: expr, .. }
        | Statement::Assignment { value: expr, .. }
        | Statement::Const { value: expr, .. }
        | Statement::Throw { value: expr, .. } => {
            collect_expr_effects_and_callees(expr, effects, callees);
        }
        Statement::Return {
            value: Some(expr), ..
        } => {
            collect_expr_effects_and_callees(expr, effects, callees);
        }
        Statement::If {
            condition,
            then_body,
            else_body,
            ..
        } => {
            collect_expr_effects_and_callees(condition, effects, callees);
            for s in then_body {
                collect_stmt_effects_and_callees(s, effects, callees);
            }
            if let Some(eb) = else_body {
                for s in eb {
                    collect_stmt_effects_and_callees(s, effects, callees);
                }
            }
        }
        Statement::While {
            condition, body, ..
        } => {
            collect_expr_effects_and_callees(condition, effects, callees);
            for s in body {
                collect_stmt_effects_and_callees(s, effects, callees);
            }
        }
        Statement::For { iterable, body, .. } => {
            collect_expr_effects_and_callees(iterable, effects, callees);
            for s in body {
                collect_stmt_effects_and_callees(s, effects, callees);
            }
        }
        Statement::Try {
            try_body,
            catch_body,
            finally_body,
            ..
        } => {
            for s in try_body {
                collect_stmt_effects_and_callees(s, effects, callees);
            }
            for s in catch_body {
                collect_stmt_effects_and_callees(s, effects, callees);
            }
            if let Some(fb) = finally_body {
                for s in fb {
                    collect_stmt_effects_and_callees(s, effects, callees);
                }
            }
        }
        Statement::Match {
            condition, arms, ..
        } => {
            collect_expr_effects_and_callees(condition, effects, callees);
            for arm in arms {
                for s in &arm.body {
                    collect_stmt_effects_and_callees(s, effects, callees);
                }
            }
        }
        Statement::Defer { body, .. } | Statement::Ailewu { body, .. } => {
            for s in body {
                collect_stmt_effects_and_callees(s, effects, callees);
            }
        }
        Statement::Ebo {
            body: Some(body), ..
        } => {
            for s in body {
                collect_stmt_effects_and_callees(s, effects, callees);
            }
        }
        _ => {}
    }
}

fn propagate_unannotated_effects(ctx: &mut LintContext) {
    let unannotated: Vec<String> = ctx.unannotated_fns.iter().cloned().collect();
    loop {
        let mut changed = false;
        for fn_name in &unannotated {
            let Some(callees) = ctx.fn_callees.get(fn_name).cloned() else {
                continue;
            };
            let mut merged = ctx.fn_effects.get(fn_name).cloned().unwrap_or_default();
            for callee in &callees {
                if let Some(callee_effs) = ctx.fn_effects.get(callee) {
                    for eff in callee_effs {
                        if *eff != ifa_types::ast::Effect::Pure && !merged.contains(eff) {
                            merged.push(eff.clone());
                            changed = true;
                        }
                    }
                }
            }
            ctx.fn_effects.insert(fn_name.clone(), merged);
        }
        if !changed {
            break;
        }
    }
}

/// Check if a name is a builtin
fn is_builtin(name: &str) -> bool {
    matches!(
        name,
        "true"
            | "false"
            | "nil"
            | "otito"
            | "iro"
            | "ohunkohun"
            | "RoundingMode"
            | "ire"
            | "Ire"
            | "ibi"
            | "Ibi"
    )
}

#[allow(clippy::needless_range_loop)]
fn levenshtein_distance(s1: &str, s2: &str) -> usize {
    let len1 = s1.chars().count();
    let len2 = s2.chars().count();

    let mut dp = vec![vec![0; len2 + 1]; len1 + 1];

    for i in 0..=len1 {
        dp[i][0] = i;
    }
    for j in 0..=len2 {
        dp[0][j] = j;
    }

    for (i, c1) in s1.chars().enumerate() {
        for (j, c2) in s2.chars().enumerate() {
            if c1 == c2 {
                dp[i + 1][j + 1] = dp[i][j];
            } else {
                dp[i + 1][j + 1] = std::cmp::min(
                    dp[i][j] + 1,
                    std::cmp::min(dp[i][j + 1] + 1, dp[i + 1][j] + 1),
                );
            }
        }
    }

    dp[len1][len2]
}

#[cfg(test)]
mod tests {
    use super::*;
    use ifa_parser::parse;

    #[test]
    fn test_undefined_variable() {
        let src = "Irosu.fo(x);";
        if let Ok(program) = parse(src) {
            let baba = check_program(&program, "test.ifa");
            assert!(baba.has_errors());
        }
    }

    #[test]
    fn test_undefined_variable_did_you_mean() {
        let src = r#"
            ayanmo my_special_variable = 42;
            Irosu.fo(my_specal_variable);
        "#;
        if let Ok(program) = parse(src) {
            let baba = check_program(&program, "test.ifa");
            assert!(baba.has_errors());
            let error_msg = &baba.diagnostics[0].error.message;
            assert!(
                error_msg.contains("Did you mean 'my_special_variable'?"),
                "Expected suggestion in error message: {}",
                error_msg
            );
        }
    }

    #[test]
    fn test_unused_variable() {
        let src = "ayanmo x = 42;";
        if let Ok(program) = parse(src) {
            let baba = check_program(&program, "test.ifa");
            assert!(baba.warning_count() > 0);
        }
    }

    // §AWAIT_OUTSIDE_ASYNC: reti in a non-async function must trigger AWAIT_OUTSIDE_ASYNC
    #[test]
    fn test_await_outside_async_errors() {
        let src = r#"
            ese sync_fn() {
                ayanmo result = reti Osa.ise("task");
                pada result;
            }
        "#;
        if let Ok(program) = parse(src) {
            let baba = check_program(&program, "test.ifa");
            let has_await_error = baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "AWAIT_OUTSIDE_ASYNC");
            assert!(
                has_await_error,
                "Expected AWAIT_OUTSIDE_ASYNC error but got: {:?}",
                baba.diagnostics
            );
        }
    }

    // §AWAIT_OUTSIDE_ASYNC: reti inside a daro (async) function must be clean
    #[test]
    fn test_await_inside_async_is_clean() {
        let src = r#"
            daro ese async_fn() {
                ayanmo result = reti Osa.ise("task");
                pada result;
            }
        "#;
        if let Ok(program) = parse(src) {
            let baba = check_program(&program, "test.ifa");
            let has_await_error = baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "AWAIT_OUTSIDE_ASYNC");
            assert!(
                !has_await_error,
                "Unexpected AWAIT_OUTSIDE_ASYNC in async function"
            );
        }
    }

    // §NON_ITERABLE: For loop over a typed Int variable must warn NON_ITERABLE
    #[test]
    fn test_for_loop_over_non_iterable_warns() {
        let src = r#"
            ese bad_loop() {
                ayanmo n: Int = 5;
                fun x ninu n {
                    Irosu.ko(x);
                }
            }
        "#;
        if let Ok(program) = parse(src) {
            let baba = check_program(&program, "test.ifa");
            let has_warn = baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "NON_ITERABLE");
            assert!(
                has_warn,
                "Expected NON_ITERABLE warning but got: {:?}",
                baba.diagnostics
            );
        }
    }

    // §NON_ITERABLE: For loop over a typed List must be clean
    #[test]
    fn test_for_loop_over_list_is_clean() {
        let src = r#"
            ese good_loop() {
                ayanmo items: List = [1, 2, 3];
                fun x ninu items {
                    Irosu.ko(x);
                }
            }
        "#;
        if let Ok(program) = parse(src) {
            let baba = check_program(&program, "test.ifa");
            let has_warn = baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "NON_ITERABLE");
            assert!(!has_warn, "Unexpected NON_ITERABLE on a List variable");
        }
    }

    #[test]
    fn test_private_member_access_fails() {
        let src = r#"
            odu SecretHouse {
                ikoko ayanmo key: Int = 123;
                
                gbangba ese getKey() { 
                    pada key; 
                }
            }
            
            ese bad_access() {
                ayanmo stolen = key;
            }
        "#;
        if let Ok(program) = parse(src) {
            let baba = check_program(&program, "test.ifa");
            let has_error = baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "VISIBILITY_VIOLATION");
            assert!(
                has_error,
                "Expected VISIBILITY_VIOLATION error but got: {:?}",
                baba.diagnostics
            );
        }
    }

    #[test]
    fn test_public_member_access_passes() {
        let src = r#"
            odu OpenHouse {
                gbangba ayanmo key: Int = 123;
            }
            
            ese good_access() {
                ayanmo found = key;
            }
        "#;
        if let Ok(program) = parse(src) {
            let baba = check_program(&program, "test.ifa");
            let has_error = baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "VISIBILITY_VIOLATION");
            assert!(
                !has_error,
                "Unexpected VISIBILITY_VIOLATION on public member"
            );
        }
    }

    #[test]
    fn test_internal_access_passes() {
        let src = r#"
            odu MyHouse {
                ikoko ayanmo key: Int = 123;
                
                gbangba ese getKey() { 
                    pada key; 
                }
            }
        "#;
        if let Ok(program) = parse(src) {
            let baba = check_program(&program, "test.ifa");
            let has_error = baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "VISIBILITY_VIOLATION");
            assert!(
                !has_error,
                "Unexpected VISIBILITY_VIOLATION on internal member access"
            );
        }
    }

    // §H1: USE_AFTER_MOVE — passing a list to Osa and then reading it must error.
    // NOTE: This test validates the move-tracker data structures directly since
    // the parser does not yet emit Osa.ise() calls that the checker can observe.
    #[test]
    fn test_move_tracker_use_after_move() {
        let mut tracker = crate::movement::MoveTracker::new();
        tracker.declare("payload");
        tracker.record_move("payload", 5, 3);
        let result = tracker.check_use("payload");
        assert!(
            matches!(
                result,
                Some(crate::movement::MoveCheckResult::UseAfterMove { .. })
            ),
            "Expected USE_AFTER_MOVE for moved variable"
        );
    }

    // §H1: MAYBE_USE_AFTER_MOVE — merged branch where only one branch moves.
    #[test]
    fn test_move_tracker_maybe_move_on_branch() {
        let mut then_t = crate::movement::MoveTracker::new();
        then_t.declare("data");
        then_t.record_move("data", 10, 1);

        let else_t = crate::movement::MoveTracker::new(); // data alive

        let merged = crate::movement::MoveTracker::merge_branches(&then_t, &else_t);
        assert!(
            matches!(
                merged.check_use("data"),
                Some(crate::movement::MoveCheckResult::MaybeUseAfterMove { .. })
            ),
            "Expected MAYBE_USE_AFTER_MOVE after divergent branch"
        );
    }

    #[test]
    fn test_guarded_ire_and_wildcard_not_exhaustive() {
        let src = r#"
            ese check_res(res) {
                ayanmo out = 0;
                match (res) {
                    Ire(x) if x > 0 => { out = x; }
                    Ibi(e) => { out = 1; }
                }
                pada out;
            }
        "#;
        let program = parse(src).expect("guarded Ire match should parse");
        let baba = check_program(&program, "test.ifa");
        let has_err = baba
            .diagnostics
            .iter()
            .any(|d| d.error.code == "NON_EXHAUSTIVE_MATCH");
        assert!(
            has_err && baba.has_errors(),
            "Guarded Ire arm should trigger NON_EXHAUSTIVE_MATCH error, got: {:?}",
            baba.diagnostics
        );
    }

    #[test]
    fn test_babalawo_rejects_excessive_ast_depth_without_stack_overflow() {
        use ifa_types::ast::{ExprKind, Span, UnaryOperator};
        let handle = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(|| {
                let mut expr = Expression {
                    kind: ExprKind::Int(1),
                    span: Span::default(),
                };
                for _ in 0..300 {
                    expr = Expression {
                        kind: ExprKind::UnaryOp {
                            op: UnaryOperator::Neg,
                            expr: Box::new(expr),
                        },
                        span: Span::default(),
                    };
                }
                let program = Program {
                    statements: vec![Statement::VarDecl {
                        name: "x".to_string(),
                        type_hint: None,
                        value: expr,
                        visibility: Visibility::Private,
                        span: Span::default(),
                    }],
                };
                let baba = check_program(&program, "deep.ifa");
                assert!(
                    baba.diagnostics
                        .iter()
                        .any(|d| d.error.code == "MAX_RECURSION_DEPTH"),
                    "expected MAX_RECURSION_DEPTH diagnostic, got: {:?}",
                    baba.diagnostics
                );
            })
            .unwrap();
        handle.join().unwrap();
    }

    #[test]
    fn test_nested_ebo_and_match_vardecl_no_undefined_var() {
        let src = r#"
            ese main() {
                ebo "tx" {
                    ayanmo local_in_ebo = 42;
                    Irosu.fo(local_in_ebo);
                }
                yàn (1) {
                    1 => {
                        ayanmo local_in_match = 7;
                        Irosu.fo(local_in_match);
                    }
                    _ => {}
                }
                ayanmo items = [1, 2, 3];
                ayanmo mapped = Ogunda.yi_pada(items, ese(x) {
                    ayanmo doubled = x * 2;
                    doubled = doubled + 1;
                    pada doubled;
                });
                Irosu.fo(mapped);
            }
        "#;
        let program = ifa_parser::parse(src).expect("should parse");
        let baba = check_program(&program, "test.ifa");
        let undefs: Vec<_> = baba
            .diagnostics
            .iter()
            .filter(|d| d.error.code == "UNDEFINED_VARIABLE")
            .collect();
        assert!(
            undefs.is_empty(),
            "nested ebo/match declarations should not trigger UNDEFINED_VARIABLE: {:?}",
            undefs
        );
    }

    #[test]
    fn test_for_loop_map_warns_non_iterable_while_list_and_str_are_clean() {
        let map_src = r#"
            ayanmo m: Map = { "a": 1 };
            fun k ninu m {
                Irosu.fo(k);
            }
        "#;
        let map_prog = ifa_parser::parse(map_src).expect("should parse");
        let map_baba = check_program(&map_prog, "map_for.ifa");
        assert!(
            map_baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "NON_ITERABLE"),
            "expected NON_ITERABLE warning for Map in for-loop: {:?}",
            map_baba.diagnostics
        );

        let ok_src = r#"
            ayanmo xs: List = [1, 2];
            ayanmo s: Str = "ọṣẹ";
            fun x ninu xs { Irosu.fo(x); }
            fun ch ninu s { Irosu.fo(ch); }
        "#;
        let ok_prog = ifa_parser::parse(ok_src).expect("should parse");
        let ok_baba = check_program(&ok_prog, "ok_for.ifa");
        assert!(
            !ok_baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "NON_ITERABLE"),
            "List and Str should not trigger NON_ITERABLE: {:?}",
            ok_baba.diagnostics
        );
    }

    #[test]
    fn test_unused_future_warns_when_not_awaited() {
        let bad = ifa_parser::parse("Osa.sun(100);\n").expect("should parse");
        let bad_baba = check_program(&bad, "unused_future.ifa");
        assert!(
            bad_baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "UNUSED_FUTURE"),
            "bare Osa.sun(100); should trigger UNUSED_FUTURE: {:?}",
            bad_baba.diagnostics
        );

        let ok = ifa_parser::parse("Osa.duro(Osa.sun(100));\nayanmo f = Osa.sun(50);\n")
            .expect("should parse");
        let ok_baba = check_program(&ok, "awaited_future.ifa");
        assert!(
            !ok_baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "UNUSED_FUTURE"),
            "awaited/bound futures should not trigger UNUSED_FUTURE: {:?}",
            ok_baba.diagnostics
        );

        let diag = bad_baba
            .diagnostics
            .iter()
            .find(|d| d.error.code == "UNUSED_FUTURE")
            .expect("expected UNUSED_FUTURE diagnostic");
        assert!(
            diag.error.message.contains("Osa.duro") && diag.error.message.contains("daro ese"),
            "unexpected UNUSED_FUTURE hint: {}",
            diag.error.message
        );
    }

    #[test]
    fn test_actor_boundary_gate_scalars_handles_and_send_alias() {
        let ok_src = r#"
            ayanmo ms: Int = 50;
            ayanmo f = Osa.sun(ms);
            Osa.duro(f);
            ayanmo payload = [1, 2];
            ayanmo actor = "worker";
            Osa.send(actor, yanda payload);
        "#;
        let ok_prog = ifa_parser::parse(ok_src).expect("should parse");
        let ok_baba = check_program(&ok_prog, "actor_ok.ifa");
        assert!(
            !ok_baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "EXPLICIT_MOVE_REQUIRED"),
            "scalar Int, handle arg, and yanda send should not trigger EXPLICIT_MOVE_REQUIRED: {:?}",
            ok_baba.diagnostics
        );

        let bad_src = r#"
            ayanmo payload = [1, 2];
            ayanmo actor = "worker";
            Osa.send(actor, payload);
        "#;
        let bad_prog = ifa_parser::parse(bad_src).expect("should parse");
        let bad_baba = check_program(&bad_prog, "actor_bad.ifa");
        let err = bad_baba
            .diagnostics
            .iter()
            .find(|d| d.error.code == "EXPLICIT_MOVE_REQUIRED")
            .expect("non-yanda Osa.send payload should trigger EXPLICIT_MOVE_REQUIRED");
        assert!(
            err.error.message.contains("'yanda' (or 'free')")
                && !err.error.message.contains("'move'"),
            "error message should suggest 'yanda' (or 'free'): {}",
            err.error.message
        );
    }
}
