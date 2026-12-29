use super::*;
use ifa_types::ast::*;

const MAX_CHECK_EXPR_DEPTH: usize = 128;

/// Check an expression for issues
pub(crate) fn check_expression(
    expr: &Expression,
    ctx: &mut LintContext,
    baba: &mut Babalawo,
    file: &str,
    span: &Span,
) {
    if ctx.recursion_depth >= MAX_CHECK_EXPR_DEPTH {
        baba.error(
            "MAX_RECURSION_DEPTH",
            "Maximum AST nesting depth exceeded during static analysis",
            file,
            span.line,
            span.column,
        );
        return;
    }
    ctx.recursion_depth += 1;
    check_expression_inner(expr, ctx, baba, file, span);
    ctx.recursion_depth -= 1;
}

fn check_expression_inner(
    expr: &Expression,
    ctx: &mut LintContext,
    baba: &mut Babalawo,
    file: &str,
    span: &Span,
) {
    check_expression_target(expr, &ctx.target, baba, file, span);

    match &expr.kind {
        ExprKind::Identifier(name) => {
            ctx.use_var(name);

            // H1: Check for use-after-move before any other checks.
            if let Some(result) = ctx.move_tracker.check_use(name) {
                match result {
                    MoveCheckResult::UseAfterMove {
                        moved_at_line,
                        moved_at_col,
                        ..
                    } => {
                        baba.error(
                            "USE_AFTER_MOVE",
                            &format!(
                                "Variable '{}' used after being moved (moved at {}:{})",
                                name, moved_at_line, moved_at_col
                            ),
                            file,
                            span.line,
                            span.column,
                        );
                    }
                    MoveCheckResult::MaybeUseAfterMove {
                        moved_at_line,
                        moved_at_col,
                        ..
                    } => {
                        baba.warning(
                            "MAYBE_USE_AFTER_MOVE",
                            &format!(
                                "Variable '{}' may have been moved on a prior branch (moved at {}:{})",
                                name, moved_at_line, moved_at_col
                            ),
                            file,
                            span.line,
                            span.column,
                        );
                    }
                }
            }

            // Check if variable is defined
            if !ctx.defined_vars.contains_key(AsRef::<str>::as_ref(&name)) && !is_builtin(name) {
                let mut best_suggestion = None;
                let mut best_distance = usize::MAX;
                for existing_name in ctx.defined_vars.keys() {
                    let dist = levenshtein_distance(name, existing_name);
                    if dist < best_distance {
                        best_distance = dist;
                        best_suggestion = Some(existing_name.as_str());
                    }
                }

                let msg = if let Some(suggestion) = best_suggestion {
                    if best_distance <= 3 && best_distance <= name.len() / 2 {
                        format!(
                            "Variable '{}' used before declaration. Did you mean '{}'?",
                            name, suggestion
                        )
                    } else {
                        format!("Variable '{}' used before declaration", name)
                    }
                } else {
                    format!("Variable '{}' used before declaration", name)
                };

                baba.error("UNDEFINED_VARIABLE", &msg, file, span.line, span.column);
            } else if !is_builtin(name) {
                // Check visibility
                if let Some(visibility) = ctx.get_var_visibility(name) {
                    let target_domain = ctx.get_var_domain(name).as_ref().and_then(|d| d.as_ref());
                    if !ctx.is_accessible(visibility, target_domain) {
                        baba.error(
                            "VISIBILITY_VIOLATION",
                            &format!(
                                "Èèwọ̀: Cannot access private symbol '{}' from outside its domain",
                                name
                            ),
                            file,
                            span.line,
                            span.column,
                        );
                    }
                }
            }
        }

        ExprKind::BinaryOp {
            left, right, op, ..
        } => {
            check_expression(left, ctx, baba, file, span);
            check_expression(right, ctx, baba, file, span);

            // Check for division by zero and constant-fold i64 overflow in binary op
            if matches!(
                op,
                ifa_types::ast::BinaryOperator::Div | ifa_types::ast::BinaryOperator::Mod
            ) && let ExprKind::Int(0) = right.kind
            {
                baba.error(
                    "DIVISION_BY_ZERO",
                    "Division by zero in expression",
                    file,
                    span.line,
                    span.column,
                );
            }
            if let (ExprKind::Int(a), ExprKind::Int(b)) = (&left.kind, &right.kind) {
                let overflowed = match op {
                    ifa_types::ast::BinaryOperator::Add => a.checked_add(*b).is_none(),
                    ifa_types::ast::BinaryOperator::Sub => a.checked_sub(*b).is_none(),
                    ifa_types::ast::BinaryOperator::Mul => a.checked_mul(*b).is_none(),
                    ifa_types::ast::BinaryOperator::Div => *b != 0 && a.checked_div(*b).is_none(),
                    ifa_types::ast::BinaryOperator::Mod => *b != 0 && a.checked_rem(*b).is_none(),
                    _ => false,
                };
                if overflowed {
                    baba.error(
                        "INTEGER_OVERFLOW",
                        &format!(
                            "Constant integer expression overflows 64-bit Int range ({a} {op:?} {b}); use Obara BigInt arithmetic (big_add/big_mul) for arbitrary precision"
                        ),
                        file,
                        span.line,
                        span.column,
                    );
                }
            }
        }

        ExprKind::List(items) => {
            for item in items {
                check_expression(item, ctx, baba, file, span);
                if expr_ptr_origin(item, ctx).is_some_and(|d| d > 0) {
                    baba.error(
                        "REGION_ESCAPE",
                        "Second-class pointer cannot be stored in a List",
                        file,
                        span.line,
                        span.column,
                    );
                }
                if is_active_view_expr(item, ctx) {
                    baba.error(
                        "VIEW_ESCAPE",
                        "Second-class buffer view cannot be stored in a List",
                        file,
                        span.line,
                        span.column,
                    );
                }
            }
        }

        ExprKind::Map(entries) => {
            for (k, v) in entries {
                check_expression(k, ctx, baba, file, span);
                check_expression(v, ctx, baba, file, span);
                if expr_ptr_origin(v, ctx).is_some_and(|d| d > 0) {
                    baba.error(
                        "REGION_ESCAPE",
                        "Second-class pointer cannot be stored in a Map",
                        file,
                        span.line,
                        span.column,
                    );
                }
                if is_active_view_expr(v, ctx) {
                    baba.error(
                        "VIEW_ESCAPE",
                        "Second-class buffer view cannot be stored in a Map",
                        file,
                        span.line,
                        span.column,
                    );
                }
            }
        }

        ExprKind::Index { object, index, .. } => {
            check_expression(object, ctx, baba, file, span);
            check_expression(index, ctx, baba, file, span);
            if ctx.in_ailewu
                && let ExprKind::Identifier(buf) = &object.kind
                && let Err(msg) = ctx.iwa_engine.check_buffer_access(buf, false)
            {
                baba.error("VIEW_CONFLICT", &msg, file, span.line, span.column);
            }
        }

        ExprKind::Iso(inner) => {
            check_expression(inner, ctx, baba, file, span);
        }

        ExprKind::MoveExpr(inner) => {
            check_expression(inner, ctx, baba, file, span);
            let inner_peeled = &**inner;

            if let ExprKind::Identifier(name) = &inner_peeled.kind {
                ctx.move_tracker.record_move_span(
                    name,
                    span.line,
                    span.column,
                    inner_peeled.span.start,
                    inner_peeled.span.end,
                );
            }

            // H2: Enforce acyclic uniquely-owned data for yanda
            if let Some(inferred_type) = infer_expression_type(inner, ctx)
                && inferred_type.is_pointer_like()
            {
                baba.error(
                        "YANDA_SHARED_STATE",
                        "Cannot 'yanda' a shared pointer, reference, or channel. Only acyclic, uniquely-owned data can be transferred.",
                        file,
                        span.line,
                        span.column,
                    );
            }
        }

        ExprKind::MethodCall {
            object,
            method,
            args,
            ..
        } => {
            check_expression(object, ctx, baba, file, span);
            for arg in args {
                check_expression(arg, ctx, baba, file, span);
            }

            let inner_obj = &**object;

            let var_name_opt = if let ExprKind::Identifier(n) = &inner_obj.kind {
                // Cross-module resolution for standard domains
                if ctx.imports.contains(n) && n.starts_with("std.") {
                    let domain_str = n.strip_prefix("std.").unwrap();
                    if let Ok(domain) = domain_str.parse::<ifa_types::domain::OduDomain>()
                        && let Some(_err_msg) = crate::metadata::validate_odu_call(&domain, method)
                    {
                        baba.error(
                            "UNKNOWN_MODULE_METHOD",
                            &format!("Èèwọ̀: Method '{}' does not exist in domain '{}'", method, n),
                            file,
                            span.line,
                            span.column,
                        );
                    }
                }
                Some(n.clone())
            } else {
                None
            };

            // Process yanda (move)
            if method == "yanda"
                && let Some(ref name) = var_name_opt
            {
                ctx.iwa_engine.resolve_debt_by_move(name);
                ctx.move_tracker.record_move_span(
                    name,
                    span.line,
                    span.column,
                    inner_obj.span.start,
                    inner_obj.span.end,
                );
            }

            // iwa_pele lifecycle tracking
            let obj_type = infer_expression_type(object, ctx);
            if let Some(TypeHint::Iwa(iwa_name)) = obj_type {
                let close_key = format!("{}.{}", iwa_name, method);

                // Try to resolve existing debt first
                if let Some(pos) = ctx.iwa_engine.debt_ledger.iter().position(|d| {
                    d.required == close_key
                        && (d.var_name == var_name_opt
                            || var_name_opt.is_none()
                            || d.var_name.is_none())
                }) {
                    ctx.iwa_engine.debt_ledger.remove(pos);
                }

                // Open new debt if the method has the attribute
                if let Some(iwa_def) = ctx.iwa_defs.get(&iwa_name)
                    && let Some(iwa_method) = iwa_def.methods.iter().find(|m| m.name == *method)
                {
                    for attr in &iwa_method.attributes {
                        if attr.starts_with("#[iwa_pele_pair(") {
                            let inner = attr
                                .trim_start_matches("#[iwa_pele_pair(")
                                .trim_end_matches(")]");
                            let parts: Vec<&str> = inner.split(',').map(|s| s.trim()).collect();
                            if parts.len() == 2 {
                                let opener = parts[0];
                                let closer = parts[1];

                                let key = format!("{}.{}", iwa_name, method);
                                let req = format!("{}.{}", iwa_name, closer);

                                if method == opener {
                                    ctx.iwa_engine.debt_ledger.push(crate::iwa::ResourceDebt {
                                        var_name: var_name_opt.clone(),
                                        opener: key,
                                        required: req,
                                        line: span.line,
                                        column: span.column,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

        ExprKind::OduCall(call) => {
            check_unsafe_ffi_call(call, baba, file, span);
            check_escape_hazards(call, ctx, baba, file, span);

            if call.domain == ifa_types::OduDomain::Osa
                && (call.method == "ise" || call.method == "send")
                && call
                    .args
                    .iter()
                    .any(|a| expr_ptr_origin(a, ctx).is_some_and(|d| d > 0))
            {
                baba.error(
                    "REGION_ESCAPE",
                    "Second-class pointer cannot be sent across Osa/actors",
                    file,
                    span.line,
                    span.column,
                );
            }
            if call.domain == ifa_types::OduDomain::Osa
                && (call.method == "ise" || call.method == "send")
                && call.args.iter().any(|a| is_active_view_expr(a, ctx))
            {
                baba.error(
                    "VIEW_ESCAPE",
                    "Second-class buffer view cannot be sent across Osa/actors",
                    file,
                    span.line,
                    span.column,
                );
            }
            if ctx.in_ailewu {
                handle_view_odu_call(call, None, ctx, baba, file, span);
            }

            // Validate domain method
            if !call.domain.is_reserved()
                && let Some(_err_msg) =
                    crate::metadata::validate_odu_call(&call.domain, &call.method)
            {
                baba.error(
                    "UNKNOWN_MODULE_METHOD",
                    &format!(
                        "Èèwọ̀: Method '{}' does not exist in domain '{:?}'",
                        call.method, call.domain
                    ),
                    file,
                    span.line,
                    span.column,
                );
            }

            // Check for division by zero
            if (call.method == "pin" || call.method == "div")
                && matches!(call.args.get(1).map(|e| &e.kind), Some(ExprKind::Int(0)))
            {
                baba.error(
                    "DIVISION_BY_ZERO",
                    "Division by zero detected",
                    file,
                    span.line,
                    span.column,
                );
            }

            // #opon kekere + async domain call warning
            if ctx.opon_size.as_deref() == Some("kekere") {
                let domain_name = format!("{:?}", call.domain).to_lowercase();
                if domain_name == "osa" || call.method.contains("async") {
                    baba.warning(
                        "OPON_KEKERE_ASYNC",
                        &format!(
                            "#opon kekere (64 call frames) used with async domain call '{}.{}' — consider #opon arinrin or larger",
                            domain_name, call.method
                        ),
                        file,
                        span.line,
                        span.column,
                    );
                }
            }

            // Track resource lifecycle
            let domain = format!("{:?}", call.domain).to_lowercase();
            if call.method == "si" || call.method == "open" {
                ctx.open_resources.insert(
                    format!("{}:{}", domain, span.line),
                    (span.line, span.column),
                );
            }
            if call.method == "pa" || call.method == "close" {
                ctx.open_resources
                    .remove(&format!("{}:{}", domain, span.line));
            }

            // Check taboo violations - prefer enclosing Odu/domain, then function, then "global"
            let caller = ctx
                .current_domain
                .clone()
                .or_else(|| ctx.current_function.clone())
                .unwrap_or_else(|| "global".to_string());
            let callee = format!("{:?}", call.domain).to_lowercase();
            ctx.taboo_enforcer
                .check_call(&caller, &callee, span.line, span.column);
            for prev_domain in &ctx.seen_domains {
                ctx.taboo_enforcer
                    .check_call(prev_domain, &callee, span.line, span.column);
            }
            ctx.seen_domains.insert(callee.clone());

            // Effect system check
            let callee_effects = crate::effects::domain_effects(call.domain);
            ctx.effect_checker
                .check_call(&callee_effects, file, span.line, span.column);

            // H1: Enforce explicit actor-boundary moves on actor spawn / message send payloads.
            if call.domain == ifa_types::domain::OduDomain::Osa {
                let is_send = matches!(call.method.as_str(), "ran" | "send");
                let is_spawn = matches!(call.method.as_str(), "ise" | "spawn" | "sa" | "bẹrẹ");
                if is_send || is_spawn {
                    for (idx, arg) in call.args.iter().enumerate() {
                        let is_payload = if is_send { idx == 1 } else { true };
                        let scalar_inferred = matches!(
                            crate::checks::types::infer_expression_type(arg, ctx),
                            Some(
                                ifa_types::ast::TypeHint::Int
                                    | ifa_types::ast::TypeHint::Float
                                    | ifa_types::ast::TypeHint::Bool
                            )
                        );
                        if is_payload
                            && let ExprKind::Identifier(_) = &arg.kind
                            && !crate::movement::is_copy_eligible(arg)
                            && !scalar_inferred
                        {
                            baba.error(
                                "EXPLICIT_MOVE_REQUIRED",
                                "Cannot pass non-scalar variable to actor boundary. Use 'yanda' (or 'free') to explicitly transfer ownership.",
                                file,
                                call.span.line,
                                call.span.column,
                            );
                        }
                    }
                }
            }

            // H4: Parallel-For Gate
            if ctx.in_parallel_body && call.domain.has_side_effects() {
                baba.error(
                    "PARALLEL_SIDE_EFFECT",
                    &format!(
                        "Cannot call side-effecting domain '{}' inside parallel body",
                        call.domain.yoruba_name()
                    ),
                    file,
                    span.line,
                    span.column,
                );
            }

            let is_parallel_for =
                call.domain == ifa_types::OduDomain::Iwori && call.method == "yipo.ori";
            if is_parallel_for {
                ctx.in_parallel_body = true;
            }

            for arg in &call.args {
                check_expression(arg, ctx, baba, file, span);
            }

            if is_parallel_for {
                ctx.in_parallel_body = false;
                ctx.parallel_locals.clear();
            }
        }

        ExprKind::Try(inner) => {
            check_expression(inner, ctx, baba, file, span);
            if let Some(inferred) = infer_expression_type(inner, ctx)
                && matches!(
                    inferred,
                    TypeHint::Int
                        | TypeHint::Float
                        | TypeHint::Str
                        | TypeHint::Bool
                        | TypeHint::List
                        | TypeHint::Map
                )
            {
                baba.warning(
                    "TRY_ON_NON_RESULT",
                    &format!(
                        "'?' applied to non-Result expression of type {:?}; this is a silent no-op at runtime",
                        inferred
                    ),
                    file,
                    span.line,
                    span.column,
                );
            }
        }

        ExprKind::Await(inner) => {
            // §ASYNC_SAFETY: reti (await) is only valid inside a daro (async) function.
            if !ctx.in_async_function {
                baba.error(
                    "AWAIT_OUTSIDE_ASYNC",
                    "'reti' (await) used outside an async function. Declare function with 'daro ese' to use await.",
                    file,
                    span.line,
                    span.column,
                );
            }

            if ctx.in_ailewu && ctx.iwa_engine.has_active_views() {
                baba.error(
                    "VIEW_CONFLICT",
                    "Active buffer view cannot be held across an await suspension point",
                    file,
                    span.line,
                    span.column,
                );
            }

            // H3: daro Async Enforcement
            // Enforce that &mut borrows do not cross daro suspension points.
            for (var_name, var_type) in &ctx.var_types {
                if let TypeHint::RefMut(_) = var_type {
                    baba.error(
                        "MUTABLE_BORROW_ACROSS_DARO",
                        &format!(
                            "Mutable borrow '{}' cannot be held across an await suspension point",
                            var_name
                        ),
                        file,
                        span.line,
                        span.column,
                    );
                }
            }

            check_expression(inner, ctx, baba, file, span);
        }

        ExprKind::Get { object, name, .. } => {
            check_expression(object, ctx, baba, file, span);
            if let Some(obj_type) = infer_expression_type(object, ctx) {
                match obj_type {
                    TypeHint::Iwa(iwa_name) => {
                        if let Some(iwa_def) = ctx.iwa_defs.get(&iwa_name)
                            && !iwa_def.methods.iter().any(|m| m.name == *name)
                        {
                            baba.error(
                                "UNKNOWN_MEMBER",
                                &format!("Protocol/Iwa '{}' has no member '{}'", iwa_name, name),
                                file,
                                span.line,
                                span.column,
                            );
                        }
                    }
                    TypeHint::Custom(type_name) => {
                        if let Some(variants) = ctx.enum_defs.get(&type_name) {
                            if !variants.iter().any(|v| v == name) {
                                baba.error(
                                    "UNKNOWN_MEMBER",
                                    &format!("Enum '{}' has no variant '{}'", type_name, name),
                                    file,
                                    span.line,
                                    span.column,
                                );
                            }
                        } else if let Some(iwa_def) = ctx.iwa_defs.get(&type_name)
                            && !iwa_def.methods.iter().any(|m| m.name == *name)
                        {
                            baba.error(
                                "UNKNOWN_MEMBER",
                                &format!("Type '{}' has no member '{}'", type_name, name),
                                file,
                                span.line,
                                span.column,
                            );
                        }
                    }
                    _ => {}
                }
            } else if let ExprKind::Identifier(ident) = &object.kind
                && let Some(variants) = ctx.enum_defs.get(ident)
                && !variants.iter().any(|v| v == name)
            {
                baba.error(
                    "UNKNOWN_MEMBER",
                    &format!("Enum '{}' has no variant '{}'", ident, name),
                    file,
                    span.line,
                    span.column,
                );
            }
        }

        ExprKind::Call { name, args } => {
            if name == "alloc" && !ctx.in_ailewu {
                baba.error(
                    "UNSAFE_OUTSIDE_AILEWU",
                    "'alloc' is only allowed inside an 'ailewu' block",
                    file,
                    span.line,
                    span.column,
                );
            }
            ctx.use_var(name);

            // Check visibility
            if let Some(visibility) = ctx.get_var_visibility(name) {
                let target_domain = ctx.get_var_domain(name).as_ref().and_then(|d| d.as_ref());
                if !ctx.is_accessible(visibility, target_domain) {
                    baba.error(
                        "VISIBILITY_VIOLATION",
                        &format!(
                            "Èèwọ̀: Cannot call private function '{}' from outside its domain",
                            name
                        ),
                        file,
                        span.line,
                        span.column,
                    );
                }
            }

            if let Some(callee_effects) = ctx.fn_effects.get(name).cloned() {
                ctx.effect_checker
                    .check_call(&callee_effects, file, span.line, span.column);
            }

            for arg in args {
                check_expression(arg, ctx, baba, file, span);
            }
        }

        ExprKind::InterpolatedString { parts } => {
            for part in parts {
                if let ifa_types::ast::InterpolatedPart::Expression(expr) = part {
                    check_expression(expr, ctx, baba, file, span);
                }
            }
        }
        ExprKind::UnaryOp { expr, op } => match op {
            ifa_types::ast::UnaryOperator::AddressOfMut => {
                baba.error(
                    "UNSUPPORTED_BORROW",
                    "Mutable address-of (&mut) is not supported in hosted mode",
                    file,
                    span.line,
                    span.column,
                );
            }
            ifa_types::ast::UnaryOperator::AddressOf => {
                if !matches!(&expr.kind, ExprKind::Int(_)) {
                    baba.error(
                        "UNSUPPORTED_BORROW",
                        "Only literal addresses are supported for AddressOf (&) in hosted mode",
                        file,
                        span.line,
                        span.column,
                    );
                }
            }
            _ => {
                check_expression(expr, ctx, baba, file, span);
            }
        },
        ExprKind::Lambda { params, body } => {
            for (var, &origin) in &ctx.var_ptr_origin {
                if origin > 0
                    && !params.iter().any(|p| p.name == *var)
                    && body.iter().any(|s| statement_uses_var(s, var))
                {
                    baba.error(
                        "REGION_ESCAPE",
                        &format!(
                            "Second-class pointer '{}' (epoch depth {}) cannot be captured by a closure",
                            var, origin
                        ),
                        file,
                        span.line,
                        span.column,
                    );
                }
            }
            for view in &ctx.iwa_engine.view_ledger {
                if let Some(ref var) = view.view_var
                    && !params.iter().any(|p| p.name == *var)
                    && body.iter().any(|s| statement_uses_var(s, var))
                {
                    baba.error(
                        "VIEW_ESCAPE",
                        &format!(
                            "Second-class buffer view '{}' cannot be captured by a closure",
                            var
                        ),
                        file,
                        span.line,
                        span.column,
                    );
                }
            }
            for param in params {
                // If in parallel body, lambda params are parallel locals
                if ctx.in_parallel_body {
                    ctx.parallel_locals.insert(param.name.clone());
                }
                ctx.define_var(&param.name, span.clone(), Visibility::Private);
            }
            let prev_fn_epoch = ctx.fn_epoch_depth;
            ctx.fn_epoch_depth = ctx.epoch_depth;
            for stmt in body {
                check_statement(stmt, ctx, baba, file);
            }
            ctx.fn_epoch_depth = prev_fn_epoch;
        }

        _ => {}
    }
}

pub(crate) fn check_unsafe_ffi_call(
    call: &ifa_types::ast::OduCall,
    baba: &mut Babalawo,
    file: &str,
    span: &Span,
) {
    if call.domain == ifa_types::OduDomain::Coop
        && (call.method.eq_ignore_ascii_case("itumo") || call.method.eq_ignore_ascii_case("summon"))
    {
        baba.error(
            "TABOO_UNSAFE_FFI",
            "ffi.itumo() requires explicit sanctification; hidden bridges are forbidden",
            file,
            span.line,
            span.column,
        );
    }
}

pub(crate) fn check_escape_hazards(
    call: &ifa_types::ast::OduCall,
    ctx: &LintContext,
    baba: &mut Babalawo,
    file: &str,
    span: &Span,
) {
    let is_ffi = call.domain == ifa_types::OduDomain::Coop;
    let is_spawn = call.domain == ifa_types::OduDomain::Ogunda
        && (call.method == "run" || call.method == "bẹrẹ");
    if is_ffi || is_spawn {
        if ctx.is_strict {
            if !ctx.in_ailewu {
                baba.error(
                    "UNAUTHORIZED_ESCAPE",
                    &format!(
                        "Unauthorized {} escape outside 'ailewu' block",
                        if is_ffi { "FFI" } else { "Process spawn" }
                    ),
                    file,
                    span.line,
                    span.column,
                );
            }
        } else if !ctx.in_ailewu {
            baba.warning(
                "UNSAFE_ESCAPE_WARNING",
                &format!(
                    "{} escape should be enclosed in 'ailewu' block",
                    if is_ffi { "FFI" } else { "Process spawn" }
                ),
                file,
                span.line,
                span.column,
            );
        }
    }
}

/// Returns true if `expr` refers to an active second-class buffer view.
pub(crate) fn is_active_view_expr(expr: &Expression, ctx: &LintContext) -> bool {
    matches!(&expr.kind, ExprKind::Identifier(name) if ctx.iwa_engine.is_active_view(name))
}

fn handle_view_odu_call(
    call: &ifa_types::ast::OduCall,
    view_var: Option<String>,
    ctx: &mut LintContext,
    baba: &mut Babalawo,
    file: &str,
    span: &Span,
) {
    if call.domain == ifa_types::OduDomain::Odi
        && (call.method == "mmap" || call.method == "mmap_mut")
    {
        let mode = if call.method == "mmap_mut" {
            crate::iwa::ViewMode::WriteView
        } else {
            crate::iwa::ViewMode::ReadView
        };
        if let Some(ExprKind::Identifier(buf)) = call.args.first().map(|a| &a.kind)
            && let Err(msg) = ctx.iwa_engine.acquire_view(
                view_var,
                buf,
                mode,
                span.line,
                span.column,
                ctx.epoch_depth,
            )
        {
            baba.error("VIEW_CONFLICT", &msg, file, span.line, span.column);
        }
    } else if call.domain == ifa_types::OduDomain::Obara
        && (call.method == "launch" || call.method == "dispatch")
    {
        for arg in &call.args {
            if let ExprKind::Identifier(buf) = &arg.kind
                && let Err(msg) = ctx.iwa_engine.acquire_view(
                    None,
                    buf,
                    crate::iwa::ViewMode::DeviceInFlight,
                    span.line,
                    span.column,
                    ctx.epoch_depth,
                )
            {
                baba.error("VIEW_CONFLICT", &msg, file, span.line, span.column);
            }
        }
    } else if call.domain == ifa_types::OduDomain::Obara && call.method == "sync" {
        ctx.iwa_engine.release_device_views();
    }
}

/// Handle view-acquiring or view-releasing expressions in `ailewu`.
pub(crate) fn check_view_expr(
    expr: &Expression,
    view_var: Option<String>,
    ctx: &mut LintContext,
    baba: &mut Babalawo,
    file: &str,
    span: &Span,
) {
    if !ctx.in_ailewu {
        return;
    }
    match &expr.kind {
        ExprKind::Call { name, args } => {
            if name == "alloc" && !ctx.in_ailewu {
                baba.error(
                    "UNSAFE_OUTSIDE_AILEWU",
                    "'alloc' is only allowed inside an 'ailewu' block",
                    file,
                    span.line,
                    span.column,
                );
            }
            if name == "read_view" || name == "write_view" {
                let mode = if name == "write_view" {
                    crate::iwa::ViewMode::WriteView
                } else {
                    crate::iwa::ViewMode::ReadView
                };
                if let Some(ExprKind::Identifier(buf)) = args.first().map(|a| &a.kind)
                    && let Err(msg) = ctx.iwa_engine.acquire_view(
                        view_var,
                        buf,
                        mode,
                        span.line,
                        span.column,
                        ctx.epoch_depth,
                    )
                {
                    baba.error("VIEW_CONFLICT", &msg, file, span.line, span.column);
                }
            } else if name == "release_view" || name == "release" {
                if let Some(ExprKind::Identifier(v)) = args.first().map(|a| &a.kind) {
                    ctx.iwa_engine.release_view(v);
                }
            } else if name == "gpu_launch" {
                for arg in args {
                    if let ExprKind::Identifier(buf) = &arg.kind
                        && let Err(msg) = ctx.iwa_engine.acquire_view(
                            None,
                            buf,
                            crate::iwa::ViewMode::DeviceInFlight,
                            span.line,
                            span.column,
                            ctx.epoch_depth,
                        )
                    {
                        baba.error("VIEW_CONFLICT", &msg, file, span.line, span.column);
                    }
                }
            } else if name == "gpu_sync" {
                ctx.iwa_engine.release_device_views();
            }
        }
        ExprKind::OduCall(call) if view_var.is_some() => {
            handle_view_odu_call(call, view_var, ctx, baba, file, span);
        }
        _ => {}
    }
}

/// Infer the epoch origin depth of a pointer expression, if it produces a second-class pointer.
pub(crate) fn expr_ptr_origin(expr: &Expression, ctx: &LintContext) -> Option<usize> {
    match &expr.kind {
        ExprKind::Identifier(name) => ctx.var_ptr_origin.get(name).copied(),
        ExprKind::BinaryOp { left, op, right } => match op {
            ifa_types::ast::BinaryOperator::Add => {
                match (expr_ptr_origin(left, ctx), expr_ptr_origin(right, ctx)) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                }
            }
            ifa_types::ast::BinaryOperator::Sub => expr_ptr_origin(left, ctx),
            _ => None,
        },
        ExprKind::Call { name, args } => {
            if ctx.in_ailewu && (name == "alloc" || name == "opon_alloc") {
                Some(ctx.epoch_depth)
            } else {
                args.iter().filter_map(|a| expr_ptr_origin(a, ctx)).max()
            }
        }
        ExprKind::OduCall(call) => {
            if ctx.in_ailewu
                && call.domain == ifa_types::OduDomain::Ogunda
                && (call.method == "ge" || call.method == "alloc" || call.method == "da")
            {
                Some(ctx.epoch_depth)
            } else {
                call.args
                    .iter()
                    .filter_map(|a| expr_ptr_origin(a, ctx))
                    .max()
            }
        }
        ExprKind::UnaryOp {
            op: ifa_types::ast::UnaryOperator::AddressOf,
            expr,
        } => {
            if matches!(&expr.kind, ExprKind::Int(_)) {
                Some(0)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Check if an expression uses a variable
pub(crate) fn expression_uses_var(expr: &Expression, var_name: &str) -> bool {
    match &expr.kind {
        ExprKind::Identifier(name) => name == var_name,
        ExprKind::BinaryOp { left, right, .. } => {
            expression_uses_var(left, var_name) || expression_uses_var(right, var_name)
        }
        ExprKind::UnaryOp { expr, .. } => expression_uses_var(expr, var_name),
        ExprKind::Call { args, .. } => args.iter().any(|a| expression_uses_var(a, var_name)),
        ExprKind::OduCall(call) => call.args.iter().any(|a| expression_uses_var(a, var_name)),
        ExprKind::List(items) => items.iter().any(|i| expression_uses_var(i, var_name)),
        ExprKind::Map(entries) => entries
            .iter()
            .any(|(k, v)| expression_uses_var(k, var_name) || expression_uses_var(v, var_name)),
        ExprKind::Index { object, index, .. } => {
            expression_uses_var(object, var_name) || expression_uses_var(index, var_name)
        }
        _ => false,
    }
}

/// Check if a statement uses a variable (used for closure capture checks)
pub(crate) fn statement_uses_var(stmt: &Statement, var_name: &str) -> bool {
    match stmt {
        Statement::Expr { expr, .. } => expression_uses_var(expr, var_name),
        Statement::VarDecl { value, .. } => expression_uses_var(value, var_name),
        Statement::Assignment { value, .. } => expression_uses_var(value, var_name),
        Statement::Return { value, .. } => value
            .as_ref()
            .is_some_and(|v| expression_uses_var(v, var_name)),
        Statement::Throw { value, .. } => expression_uses_var(value, var_name),
        Statement::If {
            condition,
            then_body,
            else_body,
            ..
        } => {
            expression_uses_var(condition, var_name)
                || then_body.iter().any(|s| statement_uses_var(s, var_name))
                || else_body
                    .as_ref()
                    .is_some_and(|b| b.iter().any(|s| statement_uses_var(s, var_name)))
        }
        Statement::While {
            condition, body, ..
        } => {
            expression_uses_var(condition, var_name)
                || body.iter().any(|s| statement_uses_var(s, var_name))
        }
        Statement::For { iterable, body, .. } => {
            expression_uses_var(iterable, var_name)
                || body.iter().any(|s| statement_uses_var(s, var_name))
        }
        Statement::Ebo { body, .. } => body
            .as_ref()
            .is_some_and(|b| b.iter().any(|s| statement_uses_var(s, var_name))),
        Statement::Ailewu { body, .. } => body.iter().any(|s| statement_uses_var(s, var_name)),
        _ => false,
    }
}
