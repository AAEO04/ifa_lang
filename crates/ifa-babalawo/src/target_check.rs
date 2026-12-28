//! Target-specific incompatibility checks

use crate::diagnose::Babalawo;
use ifa_types::ast::ExprKind;
use ifa_types::ast::{Expression, Span, Statement};
use ifa_types::target::Target;

pub fn check_statement_target(stmt: &Statement, target: &Target, baba: &mut Babalawo, file: &str) {
    match stmt {
        Statement::Import { span, .. } => {
            if !target.allows_imports() {
                baba.error(
                    "EMBEDDED_FEATURE",
                    &format!("Imports are not supported on target '{:?}'", target),
                    file,
                    span.line,
                    span.column,
                );
            }
        }
        Statement::EnumDef { .. } | Statement::StructDef { .. } => {}
        Statement::Try { span, .. } => {
            if !target.allows_exceptions() {
                baba.error(
                    "EMBEDDED_FEATURE",
                    &format!(
                        "Try/Catch exception handling is not supported on target '{:?}'",
                        target
                    ),
                    file,
                    span.line,
                    span.column,
                );
            }
        }
        Statement::Throw { span, .. } if !target.allows_exceptions() => {
            baba.error(
                "EMBEDDED_FEATURE",
                &format!(
                    "Throw statements are not supported on target '{:?}'",
                    target
                ),
                file,
                span.line,
                span.column,
            );
        }
        _ => {}
    }
}

pub fn check_expression_target(
    expr: &Expression,
    target: &Target,
    baba: &mut Babalawo,
    file: &str,
    span: &Span,
) {
    match &expr.kind {
        ExprKind::String(_) => {
            // Static string literals are stored in the Flash constant pool (EmbeddedIkin)
            // and referenced via `OpCode::PushStr` without dynamic heap allocation.
        }
        ExprKind::InterpolatedString { .. } => {
            if !target.allows_strings() {
                baba.error(
                    "EMBEDDED_FEATURE",
                    &format!(
                        "Dynamic interpolated strings are not supported on target '{:?}'",
                        target
                    ),
                    file,
                    span.line,
                    span.column,
                );
            }
        }
        ExprKind::Lambda { .. } => {
            if !target.allows_closures() {
                baba.error(
                    "EMBEDDED_FEATURE",
                    &format!("Closures are not supported on target '{:?}'", target),
                    file,
                    span.line,
                    span.column,
                );
            }
        }
        ExprKind::List(items) => {
            if !target.allows_collections() && items.len() > 255 {
                baba.error(
                    "EMBEDDED_FEATURE",
                    &format!(
                        "Fixed-size arrays on target '{:?}' are limited to 255 elements",
                        target
                    ),
                    file,
                    span.line,
                    span.column,
                );
            }
        }
        ExprKind::Map(entries) => {
            let static_record = entries.len() <= 255
                && entries
                    .iter()
                    .all(|(k, _)| matches!(k.kind, ExprKind::String(_)));
            if !target.allows_collections() && !static_record {
                baba.error(
                    "EMBEDDED_FEATURE",
                    &format!(
                        "Dynamic maps are not supported on target '{:?}' (only static string-keyed records up to 255 fields)",
                        target
                    ),
                    file,
                    span.line,
                    span.column,
                );
            }
        }
        ExprKind::Set(_) => {
            if !target.allows_collections() {
                baba.error(
                    "EMBEDDED_FEATURE",
                    &format!("Collections are not supported on target '{:?}'", target),
                    file,
                    span.line,
                    span.column,
                );
            }
        }
        ExprKind::MoveExpr(_) => {
            if target.is_embedded() {
                baba.error(
                    "EMBEDDED_FEATURE",
                    &format!(
                        "Move semantics and 'yanda' keywords are not supported on target '{:?}'",
                        target
                    ),
                    file,
                    span.line,
                    span.column,
                );
            }
        }
        ExprKind::MethodCall { method, .. } => {
            if method == "yanda" && target.is_embedded() {
                baba.error(
                    "EMBEDDED_FEATURE",
                    &format!("The '.yanda()' dynamic ownership escape hatch is not supported on target '{:?}'", target),
                    file,
                    span.line,
                    span.column,
                );
            }
        }
        ExprKind::OduCall(call) => {
            if !target.allows_odu_domain(call.domain) {
                baba.error(
                    "EMBEDDED_FEATURE",
                    &format!(
                        "Odù domain '{:?}' is not enabled in target manifest '{:?}'",
                        call.domain, target
                    ),
                    file,
                    span.line,
                    span.column,
                );
            }
        }
        ExprKind::Await(_) if !target.allows_async() => {
            baba.error(
                "EMBEDDED_FEATURE",
                &format!(
                    "Async/Await syntax is not supported on target '{:?}'",
                    target
                ),
                file,
                span.line,
                span.column,
            );
        }
        _ => {}
    }
}
