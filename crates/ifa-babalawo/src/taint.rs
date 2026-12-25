//! Intraprocedural source-to-sink taint analysis (`Unverified` -> `Validated`).
//!
//! Tracks untrusted inputs from CLI args, env vars, stdin, files, and network
//! responses through expressions and assignments, flagging unvalidated flows into
//! command execution, filesystem write/delete, and network request sinks.

use crate::diagnose::Babalawo;
use ifa_types::ast::{ExprKind, Expression, OduCall, Program, Statement};
use ifa_types::domain::OduDomain;
use std::collections::HashMap;

/// Taint state of an expression or local binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaintState {
    Clean,
    Unverified(&'static str),
}

impl TaintState {
    fn join(self, other: Self) -> Self {
        match (self, other) {
            (TaintState::Unverified(src), _) => TaintState::Unverified(src),
            (_, TaintState::Unverified(src)) => TaintState::Unverified(src),
            (TaintState::Clean, TaintState::Clean) => TaintState::Clean,
        }
    }
}

fn source_label(domain: OduDomain, method: &str) -> Option<&'static str> {
    match (domain, method) {
        (OduDomain::Ogbe, "args" | "awon_ohun" | "bi" | "bere") => Some("Ogbe.args"),
        (OduDomain::Ogbe, "ayika" | "env") => Some("Ogbe.ayika"),
        (OduDomain::Irosu, "gbo" | "listen" | "gbo_nomba") => Some("Irosu.gbo"),
        (OduDomain::Odi, "ka" | "read" | "ka_ila" | "ka_bytes") => Some("Odi.ka"),
        (OduDomain::Otura, "gba" | "get" | "fetch" | "request") => Some("Otura.gba"),
        _ => None,
    }
}

fn is_sanitizer_odu(domain: OduDomain, method: &str) -> bool {
    matches!(
        (domain, method),
        (
            OduDomain::Ika,
            "yi_pada_json" | "parse_json" | "match_regex" | "regex_find" | "trim" | "ge_kuro"
        ) | (OduDomain::Oturupon, "to_int" | "to_float")
            | (OduDomain::Okanran, "jerii" | "jẹ́rìí" | "assert")
    )
}

fn is_sanitizer_fn(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("validate_")
        || lower.starts_with("sanitize_")
        || lower.starts_with("verify_")
        || lower.starts_with("check_")
        || lower.starts_with("sayewo_")
        || name.starts_with("ṣàyẹ̀wò_")
}

fn sink_arg_indices(domain: OduDomain, method: &str) -> &'static [usize] {
    match (domain, method) {
        (OduDomain::Ogunda, "sise" | "run" | "exec") => &[0],
        (OduDomain::Odi, "ko" | "write" | "fi" | "append" | "pa_faili" | "delete") => &[0],
        (OduDomain::Odi, "da_ko" | "copy") => &[0, 1],
        (OduDomain::Otura, "gba" | "get" | "fetch" | "ran" | "post" | "request") => &[0],
        _ => &[],
    }
}

fn check_odu_call(
    call: &OduCall,
    env: &HashMap<String, TaintState>,
    baba: &mut Babalawo,
    filename: &str,
) -> TaintState {
    let mut arg_states = Vec::with_capacity(call.args.len());
    for arg in &call.args {
        arg_states.push(eval_expr(arg, env, baba, filename));
    }

    for &idx in sink_arg_indices(call.domain, &call.method) {
        if let Some(TaintState::Unverified(src)) = arg_states.get(idx).copied() {
            baba.warning(
                "TAINTED_SINK",
                &format!(
                    "Unverified data from {} flows into sensitive sink {:?}.{}. Validate or sanitize it first.",
                    src, call.domain, call.method
                ),
                filename,
                call.span.line,
                call.span.column,
            );
        }
    }

    if let Some(label) = source_label(call.domain, &call.method) {
        return TaintState::Unverified(label);
    }
    if is_sanitizer_odu(call.domain, &call.method) {
        return TaintState::Clean;
    }

    arg_states
        .into_iter()
        .fold(TaintState::Clean, TaintState::join)
}

fn eval_expr(
    expr: &Expression,
    env: &HashMap<String, TaintState>,
    baba: &mut Babalawo,
    filename: &str,
) -> TaintState {
    match &expr.kind {
        ExprKind::Identifier(name) => env.get(name).copied().unwrap_or(TaintState::Clean),
        ExprKind::OduCall(call) => check_odu_call(call, env, baba, filename),
        ExprKind::BinaryOp { left, right, .. } => {
            let l = eval_expr(left, env, baba, filename);
            let r = eval_expr(right, env, baba, filename);
            l.join(r)
        }
        ExprKind::UnaryOp { expr: inner, .. }
        | ExprKind::Await(inner)
        | ExprKind::MoveExpr(inner)
        | ExprKind::Iso(inner) => eval_expr(inner, env, baba, filename),
        ExprKind::Call { name, args } => {
            let mut joined = TaintState::Clean;
            for arg in args {
                joined = joined.join(eval_expr(arg, env, baba, filename));
            }
            if is_sanitizer_fn(name) {
                TaintState::Clean
            } else {
                joined
            }
        }
        ExprKind::MethodCall { object, args, .. } => {
            let mut joined = eval_expr(object, env, baba, filename);
            for arg in args {
                joined = joined.join(eval_expr(arg, env, baba, filename));
            }
            joined
        }
        ExprKind::List(items) | ExprKind::Set(items) => {
            let mut joined = TaintState::Clean;
            for item in items {
                joined = joined.join(eval_expr(item, env, baba, filename));
            }
            joined
        }
        ExprKind::Map(pairs) => {
            let mut joined = TaintState::Clean;
            for (k, v) in pairs {
                joined = joined.join(eval_expr(k, env, baba, filename));
                joined = joined.join(eval_expr(v, env, baba, filename));
            }
            joined
        }
        ExprKind::Index { object, index, .. } => {
            let o = eval_expr(object, env, baba, filename);
            let i = eval_expr(index, env, baba, filename);
            o.join(i)
        }
        ExprKind::InterpolatedString { parts } => {
            let mut joined = TaintState::Clean;
            for part in parts {
                if let ifa_types::ast::InterpolatedPart::Expression(e) = part {
                    joined = joined.join(eval_expr(e, env, baba, filename));
                }
            }
            joined
        }
        ExprKind::Lambda { body, .. } => {
            let mut fn_env = HashMap::new();
            check_stmts(body, &mut fn_env, baba, filename);
            TaintState::Clean
        }
        _ => TaintState::Clean,
    }
}

fn join_envs(dst: &mut HashMap<String, TaintState>, branch: HashMap<String, TaintState>) {
    for (k, v) in branch {
        dst.entry(k)
            .and_modify(|cur| *cur = cur.join(v))
            .or_insert(v);
    }
}

fn check_stmts(
    stmts: &[Statement],
    env: &mut HashMap<String, TaintState>,
    baba: &mut Babalawo,
    filename: &str,
) {
    for stmt in stmts {
        match stmt {
            Statement::VarDecl { name, value, .. } | Statement::Const { name, value, .. } => {
                let state = eval_expr(value, env, baba, filename);
                env.insert(name.clone(), state);
            }
            Statement::Assignment { target, value, .. } => {
                let state = eval_expr(value, env, baba, filename);
                if let ifa_types::ast::AssignTarget::Variable(name) = target {
                    env.insert(name.clone(), state);
                }
            }
            Statement::Instruction { call, .. } => {
                let _ = check_odu_call(call, env, baba, filename);
            }
            Statement::Expr { expr, .. } => {
                let _ = eval_expr(expr, env, baba, filename);
            }
            Statement::Return { value: Some(v), .. } => {
                let _ = eval_expr(v, env, baba, filename);
            }
            Statement::If {
                condition,
                then_body,
                else_body,
                ..
            } => {
                let _ = eval_expr(condition, env, baba, filename);
                let base = env.clone();
                let mut then_env = base.clone();
                check_stmts(then_body, &mut then_env, baba, filename);
                let mut else_env = base;
                if let Some(eb) = else_body {
                    check_stmts(eb, &mut else_env, baba, filename);
                }
                join_envs(env, then_env);
                join_envs(env, else_env);
            }
            Statement::While {
                condition, body, ..
            } => {
                let _ = eval_expr(condition, env, baba, filename);
                check_stmts(body, env, baba, filename);
            }
            Statement::For {
                var,
                iterable,
                body,
                ..
            } => {
                let iter_state = eval_expr(iterable, env, baba, filename);
                env.insert(var.clone(), iter_state);
                check_stmts(body, env, baba, filename);
            }
            Statement::EseDef { body, .. } => {
                let mut fn_env = HashMap::new();
                check_stmts(body, &mut fn_env, baba, filename);
            }
            Statement::Match {
                condition, arms, ..
            } => {
                let _ = eval_expr(condition, env, baba, filename);
                let base = env.clone();
                for arm in arms {
                    let mut arm_env = base.clone();
                    check_stmts(&arm.body, &mut arm_env, baba, filename);
                    join_envs(env, arm_env);
                }
            }
            Statement::Try {
                try_body,
                catch_body,
                finally_body,
                ..
            } => {
                check_stmts(try_body, env, baba, filename);
                check_stmts(catch_body, env, baba, filename);
                if let Some(fb) = finally_body {
                    check_stmts(fb, env, baba, filename);
                }
            }
            Statement::Defer { body, .. } | Statement::Ailewu { body, .. } => {
                check_stmts(body, env, baba, filename);
            }
            Statement::Ebo {
                body: Some(body), ..
            } => check_stmts(body, env, baba, filename),
            _ => {}
        }
    }
}

/// Run intraprocedural source-to-sink taint checking over `program`.
pub fn check_taint(program: &Program, baba: &mut Babalawo, filename: &str) {
    let mut env = HashMap::new();
    check_stmts(&program.statements, &mut env, baba, filename);
}

#[cfg(test)]
mod tests {
    use crate::{BabalawoConfig, analyze_program};

    #[test]
    fn taint_flags_unverified_source_to_sink_and_clears_after_sanitizer() {
        let bad = ifa_parser::parse(
            r#"
            ayanmo cmd = "echo " + Irosu.gbo("? ");
            Ogunda.sise(cmd);
            "#,
        )
        .expect("parse bad");
        let (bad_baba, _) = analyze_program(&bad, "taint_bad.ifa", BabalawoConfig::default());
        assert!(
            bad_baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "TAINTED_SINK"),
            "expected TAINTED_SINK on concatenated stdin -> Ogunda.sise: {:?}",
            bad_baba.diagnostics
        );

        let ok = ifa_parser::parse(
            r#"
            ese validate_cmd(s) { pada s; }
            ayanmo raw = Irosu.gbo("? ");
            ayanmo safe = validate_cmd(raw);
            Ogunda.sise(safe);
            "#,
        )
        .expect("parse ok");
        let (ok_baba, _) = analyze_program(&ok, "taint_ok.ifa", BabalawoConfig::default());
        assert!(
            !ok_baba
                .diagnostics
                .iter()
                .any(|d| d.error.code == "TAINTED_SINK"),
            "sanitized value should not trigger TAINTED_SINK: {:?}",
            ok_baba.diagnostics
        );
    }

    #[test]
    fn taint_joins_conservatively_across_branches() {
        let src = ifa_parser::parse(
            r#"
            ayanmo target = "safe.txt";
            ti (otito) {
                target = Ogbe.ayika("OUT_PATH");
            }
            Odi.ko(target, "hello");
            "#,
        )
        .expect("parse branch");
        let (baba, _) = analyze_program(&src, "taint_branch.ifa", BabalawoConfig::default());
        assert!(
            baba.diagnostics
                .iter()
                .any(|d| d.error.code == "TAINTED_SINK"),
            "branch-tainted target should trigger TAINTED_SINK: {:?}",
            baba.diagnostics
        );
    }
}
