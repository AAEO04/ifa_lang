//! Static capability inference.
//!
//! Answers one question: which authorities does this program actually use?
//! The traversal is exhaustive over `Statement` and `ExprKind`, because a
//! missed arm is a silently under-declared program.

use ifa_types::ast::{
    AssignTarget, ExprKind, Expression, InterpolatedPart, MatchArm, MatchPattern, OduCall, Program,
    Span, Statement,
};
use ifa_types::capability::{CapabilitySet, Ofun};
use std::path::{Path, PathBuf};

/// A capability the program provably needs, and where it was found.
#[derive(Debug, Clone)]
pub struct CapabilityRequirement {
    pub capability: Ofun,
    pub span: Span,
    /// The exact target could not be resolved statically (dynamic path, URL or
    /// program name), so `capability` over-approximates: root `/`, domain `*`,
    /// key `*`, program `*`. A caller comparing this against a declaration
    /// should say why it cannot be verified rather than pretend it matched.
    pub over_approximated: bool,
}

/// Infer required capabilities from the program AST.
///
/// Stdio is always granted here because the hosted tiers grant it by default
/// (`ifa run`). Use [`infer_requirements`] for declared-versus-used checking,
/// where that default must not be reported as an undeclared requirement.
pub fn infer_capabilities(program: &Program) -> CapabilitySet {
    infer_capabilities_in(program, Path::new("."))
}

/// [`infer_capabilities`], resolving relative import paths against `base_dir`.
pub fn infer_capabilities_in(program: &Program, base_dir: &Path) -> CapabilitySet {
    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Stdio);
    for req in infer_requirements_in(program, base_dir) {
        caps.grant(req.capability);
    }
    caps
}

/// Every capability the program uses, with the source location of first use.
pub fn infer_requirements(program: &Program) -> Vec<CapabilityRequirement> {
    infer_requirements_in(program, Path::new("."))
}

/// [`infer_requirements`], resolving relative import paths against `base_dir`.
pub fn infer_requirements_in(program: &Program, base_dir: &Path) -> Vec<CapabilityRequirement> {
    let mut out = Vec::new();
    for stmt in &program.statements {
        scan_statement(stmt, base_dir, &mut out);
    }
    out
}

/// `Iwori` exposes the wall clock. Listing the accessors explicitly keeps the
/// pure helpers in the same module (`range`, `zip`, ...) out of the requirement
/// set. The dispatch layer enforces `Ofun::Time` for these methods.
const IWORI_TIME_METHODS: &[&str] = &[
    "isisinyi",
    "utc",
    "akoko",
    "akoko_ms",
    "ojo",
    "ka_ojo",
    "odun",
    "osu",
    "ojo_osu",
    "wakati",
    "iseju",
    "aaya",
    "ojo_ose",
    "odun_abule",
    "fikun",
    "iye_ojo",
    "now",
    "timestamp",
    "format",
    "year",
    "month",
    "day",
    "hour",
    "minute",
    "second",
];

fn scan_odu_call(call: &OduCall, base: &Path, out: &mut Vec<CapabilityRequirement>) {
    let span = &call.span;
    let method = call.method.as_str();

    match format!("{:?}", call.domain).to_lowercase().as_str() {
        "irosu" => push(out, span, (Ofun::Stdio, false)),
        "coop" => {
            let target = if matches!(method, "load" | "load_wasm") {
                literal_path(&call.args)
                    .map(|p| {
                        p.file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&p.to_string_lossy())
                            .to_string()
                    })
                    .unwrap_or_else(|| "*".to_string())
            } else {
                "*".to_string()
            };
            push(
                out,
                span,
                (
                    Ofun::Bridge {
                        language: "wasm".to_string(),
                        target,
                    },
                    false,
                ),
            );
        }
        "odi" => match method {
            "ka" | "ka_bytes" | "ka_ila" | "read" | "wa" | "exists" | "akojo" | "ls" | "list"
            | "iwon" | "size" | "ipo" | "stat" => {
                push(out, span, read_requirement(literal_path(&call.args)));
            }
            "ko" | "fi" | "write" | "append" | "pa_faili" | "remove" | "delete" | "seda_apoti"
            | "mkdir" | "fidi_igba" | "temp_file" => {
                push(out, span, write_requirement(literal_path(&call.args)));
            }
            // SQLite opens read-write (`odi.rs:188-194`).
            "so_db" | "open_db" => {
                let path = literal_path(&call.args);
                push(out, span, read_requirement(path.clone()));
                push(out, span, write_requirement(path));
            }
            // `so_db_iranti` is in-memory and needs no authority.
            _ => {}
        },
        "otura" => match method {
            // These pass the concrete host to `Esu` (`otura.rs:65-72`).
            "ṣàyẹ̀wò" | "gba" | "ran" => {
                push(out, span, network_requirement(literal_string(&call.args)));
            }
            // These demand a wildcard grant at the call site (`otura.rs:160`).
            _ => push(
                out,
                span,
                (
                    Ofun::Network {
                        domains: vec!["*".to_string()],
                    },
                    true,
                ),
            ),
        },
        "ogunda" => match method {
            // `Ogunda` is mostly pure collection helpers; only these spawn.
            "sise" | "sise_ka" | "bere" | "run" | "bẹrẹ" => {
                push(out, span, execute_requirement(literal_string(&call.args)));
            }
            "ayika" | "env" => {
                push(out, span, env_requirement(literal_string(&call.args)));
            }
            _ => {}
        },
        "ogbe" => {
            if method == "ayika" || method == "env" {
                push(out, span, env_requirement(literal_string(&call.args)));
            }
        }
        "oyeku" => {
            if matches!(method, "sun" | "sun_ms" | "duro") {
                push(out, span, (Ofun::Time, false));
            }
        }
        "iwori" => {
            if IWORI_TIME_METHODS.contains(&method) {
                push(out, span, (Ofun::Time, false));
            }
        }
        "owonrin" => push(out, span, (Ofun::Random, false)),
        "osa" => {
            if matches!(method, "sun" | "sleep") {
                push(out, span, (Ofun::Time, false));
            }
        }
        "irete" => push(out, span, (Ofun::Crypto, false)),
        "storage" => match method {
            "write8" | "write16" | "write32" | "poke32" | "set" | "delete" | "del" | "compact"
            | "open" => {
                push(out, span, write_requirement(literal_path(&call.args)));
            }
            "read8" | "read16" | "read32" | "peek32" | "addr" | "ref" | "get" => {
                push(out, span, read_requirement(literal_path(&call.args)));
            }
            _ => {}
        },
        _ => {}
    }

    for arg in &call.args {
        scan_expression(arg, base, out);
    }
}

fn scan_statement(stmt: &Statement, base: &Path, out: &mut Vec<CapabilityRequirement>) {
    match stmt {
        Statement::Instruction { call, .. } => scan_odu_call(call, base, out),
        Statement::VarDecl { value, .. } | Statement::Const { value, .. } => {
            scan_expression(value, base, out)
        }
        Statement::Assignment { target, value, .. } => {
            scan_assign_target(target, base, out);
            scan_expression(value, base, out);
        }
        Statement::Alias { target, .. } => scan_expression(target, base, out),
        Statement::Import { path, span, .. } => {
            // `iba std.<domain>` links a built-in domain; anything else loads a
            // module file, which the VM performs as an `Odi` read.
            if path.first().map(String::as_str) != Some("std") {
                let root = base.join(path.join("/"));
                push(out, span, (Ofun::ReadFiles { root }, false));
            }
        }
        Statement::EseDef { body, .. }
        | Statement::Defer { body, .. }
        | Statement::Ailewu { body, .. } => {
            for s in body {
                scan_statement(s, base, out);
            }
        }
        Statement::If {
            condition,
            then_body,
            else_body,
            ..
        } => {
            scan_expression(condition, base, out);
            for s in then_body {
                scan_statement(s, base, out);
            }
            if let Some(else_stmts) = else_body {
                for s in else_stmts {
                    scan_statement(s, base, out);
                }
            }
        }
        Statement::While {
            condition, body, ..
        } => {
            scan_expression(condition, base, out);
            for s in body {
                scan_statement(s, base, out);
            }
        }
        Statement::For { iterable, body, .. } => {
            scan_expression(iterable, base, out);
            for s in body {
                scan_statement(s, base, out);
            }
        }
        Statement::Return { value: Some(v), .. } => scan_expression(v, base, out),
        Statement::Throw { value, .. } => scan_expression(value, base, out),
        Statement::Ewo { condition, .. } => scan_expression(condition, base, out),
        Statement::AssertType { value, .. } => scan_expression(value, base, out),
        Statement::Ebo { offering, body, .. } => {
            scan_expression(offering, base, out);
            if let Some(body) = body {
                for s in body {
                    scan_statement(s, base, out);
                }
            }
        }
        Statement::Update { target, value, .. } => {
            scan_assign_target(target, base, out);
            if let Some(v) = value {
                scan_expression(v, base, out);
            }
        }
        Statement::Match {
            condition, arms, ..
        } => {
            scan_expression(condition, base, out);
            for arm in arms {
                scan_match_arm(arm, base, out);
            }
        }
        Statement::Expr { expr, .. } => scan_expression(expr, base, out),
        Statement::Yield { duration, .. } => scan_expression(duration, base, out),
        Statement::Try {
            try_body,
            catch_body,
            finally_body,
            ..
        } => {
            for s in try_body {
                scan_statement(s, base, out);
            }
            for s in catch_body {
                scan_statement(s, base, out);
            }
            if let Some(body) = finally_body {
                for s in body {
                    scan_statement(s, base, out);
                }
            }
        }
        // Declarations with nothing to evaluate: IwaDef (signatures only),
        // Ase, Abo, Taboo, Opon, Ori, Break, Continue.
        _ => {}
    }
}

fn scan_match_arm(arm: &MatchArm, base: &Path, out: &mut Vec<CapabilityRequirement>) {
    match &arm.pattern {
        MatchPattern::Literal(expr) => scan_expression(expr, base, out),
        MatchPattern::Range { start, end } => {
            scan_expression(start, base, out);
            scan_expression(end, base, out);
        }
        MatchPattern::Ire(_)
        | MatchPattern::Ibi(_)
        | MatchPattern::List(_)
        | MatchPattern::Variant { .. }
        | MatchPattern::Wildcard => {}
    }
    if let Some(guard) = &arm.guard {
        scan_expression(guard, base, out);
    }
    for s in &arm.body {
        scan_statement(s, base, out);
    }
}

fn scan_assign_target(target: &AssignTarget, base: &Path, out: &mut Vec<CapabilityRequirement>) {
    match target {
        AssignTarget::Index { index, .. } => scan_expression(index, base, out),
        AssignTarget::Dereference(expr) => scan_expression(expr, base, out),
        AssignTarget::Variable(_) | AssignTarget::Field { .. } => {}
    }
}

fn scan_expression(expr: &Expression, base: &Path, out: &mut Vec<CapabilityRequirement>) {
    match &expr.kind {
        ExprKind::OduCall(call) => scan_odu_call(call, base, out),
        ExprKind::BinaryOp { left, right, .. } => {
            scan_expression(left, base, out);
            scan_expression(right, base, out);
        }
        ExprKind::UnaryOp { expr, .. } => scan_expression(expr, base, out),
        ExprKind::MethodCall { object, args, .. } => {
            scan_expression(object, base, out);
            for arg in args {
                scan_expression(arg, base, out);
            }
        }
        ExprKind::Get { object, .. } => scan_expression(object, base, out),
        ExprKind::Call { args, .. } => {
            for arg in args {
                scan_expression(arg, base, out);
            }
        }
        ExprKind::Await(inner)
        | ExprKind::Try(inner)
        | ExprKind::MoveExpr(inner)
        | ExprKind::Iso(inner) => scan_expression(inner, base, out),
        ExprKind::List(items) | ExprKind::Set(items) => {
            for item in items {
                scan_expression(item, base, out);
            }
        }
        ExprKind::Map(entries) => {
            for (k, v) in entries {
                scan_expression(k, base, out);
                scan_expression(v, base, out);
            }
        }
        ExprKind::Index { object, index, .. } => {
            scan_expression(object, base, out);
            scan_expression(index, base, out);
        }
        ExprKind::InterpolatedString { parts } => {
            for part in parts {
                if let InterpolatedPart::Expression(expr) = part {
                    scan_expression(expr, base, out);
                }
            }
        }
        ExprKind::Lambda { body, .. } => {
            for s in body {
                scan_statement(s, base, out);
            }
        }
        // Literals and identifiers carry no authority.
        _ => {}
    }
}

fn push(out: &mut Vec<CapabilityRequirement>, span: &Span, (capability, over): (Ofun, bool)) {
    out.push(CapabilityRequirement {
        capability,
        span: span.clone(),
        over_approximated: over,
    });
}

fn literal_string(args: &[Expression]) -> Option<String> {
    match args.first().map(|e| &e.kind) {
        Some(ExprKind::String(s)) => Some(s.clone()),
        _ => None,
    }
}

fn literal_path(args: &[Expression]) -> Option<PathBuf> {
    literal_string(args).map(PathBuf::from)
}

fn read_requirement(path: Option<PathBuf>) -> (Ofun, bool) {
    match path {
        Some(root) => (Ofun::ReadFiles { root }, false),
        None => (
            Ofun::ReadFiles {
                root: PathBuf::from("/"),
            },
            true,
        ),
    }
}

fn write_requirement(path: Option<PathBuf>) -> (Ofun, bool) {
    match path {
        Some(root) => (Ofun::WriteFiles { root }, false),
        None => (
            Ofun::WriteFiles {
                root: PathBuf::from("/"),
            },
            true,
        ),
    }
}

fn env_requirement(key: Option<String>) -> (Ofun, bool) {
    match key {
        Some(key) => (Ofun::Environment { keys: vec![key] }, false),
        None => (
            Ofun::Environment {
                keys: vec!["*".to_string()],
            },
            true,
        ),
    }
}

fn execute_requirement(program: Option<String>) -> (Ofun, bool) {
    match program {
        Some(program) => (
            Ofun::Execute {
                programs: vec![program],
            },
            false,
        ),
        None => (
            Ofun::Execute {
                programs: vec!["*".to_string()],
            },
            true,
        ),
    }
}

fn network_requirement(target: Option<String>) -> (Ofun, bool) {
    match target {
        Some(target) => (
            Ofun::Network {
                domains: vec![host_of(&target)],
            },
            false,
        ),
        None => (
            Ofun::Network {
                domains: vec!["*".to_string()],
            },
            true,
        ),
    }
}

/// Reduce a URL or `host:port` to the host the runtime checks.
///
/// `Otura` passes the concrete host to `Esu`, so the declaration is matched
/// against a host, not a full URL. Bracketed IPv6 literals are left coarse on
/// purpose; an over-approximation here only produces an extra warning.
fn host_of(raw: &str) -> String {
    let without_scheme = raw.split("://").nth(1).unwrap_or(raw);
    let authority = without_scheme.split('/').next().unwrap_or(without_scheme);
    let host = authority.rsplit('@').next().unwrap_or(authority);
    host.split(':').next().unwrap_or(host).to_string()
}
