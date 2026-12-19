#![cfg(feature = "std")]
//! Layer 3 — Grammar-Directed & AST-Level Property Tests.
//!
//! Focuses on control-flow interaction axes (`try`/`gba`/`nipari` × `while` ×
//! `return` × `defer` × `tail-call` × `throw`) and verifies:
//! 1. Compiler and VM never panic (`catch_unwind`).
//! 2. Terminal VM invariants hold (`recovery_stack`, `pending_finally`, `frames`, `stack`).
//! 3. Execution is deterministic across two runs (identical result + `WitnessLog` head).
//! 4. Parser never panics on grammar-token fuzzing.

use ifa_compiler::Compiler;
use ifa_sandbox::CapabilitySet;
use ifa_std::vm_registry::StdRegistry;
use ifa_types::ast::{
    AssignTarget, BinaryOperator, ExprKind, Expression, Param, Program, Span, Statement, Visibility,
};
use ifa_vm::{IfaVM, parse};
use proptest::prelude::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

fn sp() -> Span {
    Span::default()
}

fn expr(kind: ExprKind) -> Expression {
    Expression { kind, span: sp() }
}

fn int_expr(n: i64) -> Expression {
    expr(ExprKind::Int(n))
}

fn var_expr(name: &str) -> Expression {
    expr(ExprKind::Identifier(name.to_string()))
}

fn arb_simple_expr() -> BoxedStrategy<Expression> {
    prop_oneof![
        (-5i64..=10).prop_map(int_expr),
        prop_oneof![Just("a"), Just("b"), Just("c")].prop_map(|v| var_expr(v)),
        (
            prop_oneof![Just("a"), Just("b")],
            prop_oneof![
                Just(BinaryOperator::Add),
                Just(BinaryOperator::Sub),
                Just(BinaryOperator::Lt),
                Just(BinaryOperator::Eq),
            ],
            (-2i64..=4).prop_map(int_expr),
        )
            .prop_map(|(l, op, r)| {
                expr(ExprKind::BinaryOp {
                    left: Box::new(var_expr(l)),
                    op,
                    right: Box::new(r),
                })
            }),
    ]
    .boxed()
}

fn arb_leaf_stmt(in_loop: bool, in_fn: bool) -> BoxedStrategy<Statement> {
    let mut choices: Vec<BoxedStrategy<Statement>> = vec![
        (
            prop_oneof![Just("a"), Just("b"), Just("c")],
            arb_simple_expr(),
        )
            .prop_map(|(name, value)| Statement::Assignment {
                target: AssignTarget::Variable(name.to_string()),
                value,
                span: sp(),
            })
            .boxed(),
        (-3i64..=3)
            .prop_map(|n| Statement::Throw {
                value: int_expr(n),
                span: sp(),
            })
            .boxed(),
        arb_simple_expr()
            .prop_map(|value| Statement::Return {
                value: Some(value),
                span: sp(),
            })
            .boxed(),
        prop_oneof![Just("helper_0"), Just("helper_1")]
            .prop_map(|name| Statement::Return {
                value: Some(expr(ExprKind::Call {
                    name: name.to_string(),
                    args: vec![int_expr(1)],
                })),
                span: sp(),
            })
            .boxed(),
    ];

    if in_loop {
        choices.push(Just(Statement::Break { span: sp() }).boxed());
        choices.push(Just(Statement::Continue { span: sp() }).boxed());
    }
    if in_fn {
        choices.push(
            (prop_oneof![Just("a"), Just("b")], -2i64..=3)
                .prop_map(|(name, val)| Statement::Defer {
                    body: vec![Statement::Assignment {
                        target: AssignTarget::Variable(name.to_string()),
                        value: int_expr(val),
                        span: sp(),
                    }],
                    span: sp(),
                })
                .boxed(),
        );
    }

    proptest::strategy::Union::new(choices).boxed()
}

fn arb_stmt_block(depth: u32, in_loop: bool, in_fn: bool) -> BoxedStrategy<Vec<Statement>> {
    if depth == 0 {
        return prop::collection::vec(arb_leaf_stmt(in_loop, in_fn), 1..=3).boxed();
    }

    let stmt = prop_oneof![
        3 => arb_leaf_stmt(in_loop, in_fn),
        2 => (
            arb_stmt_block(depth - 1, in_loop, in_fn),
            arb_stmt_block(depth - 1, in_loop, in_fn),
            prop::option::of(arb_stmt_block(depth - 1, false, in_fn)),
        )
            .prop_map(|(try_body, catch_body, finally_body)| Statement::Try {
                try_body,
                catch_var: "_err".to_string(),
                catch_body,
                finally_body,
                span: sp(),
            }),
        2 => (
            arb_simple_expr(),
            arb_stmt_block(depth - 1, in_loop, in_fn),
            prop::option::of(arb_stmt_block(depth - 1, in_loop, in_fn)),
        )
            .prop_map(|(condition, then_body, else_body)| Statement::If {
                condition,
                then_body,
                else_body,
                span: sp(),
            }),
        1 => (
            arb_simple_expr(),
            arb_stmt_block(depth - 1, true, in_fn),
        )
            .prop_map(|(condition, body)| Statement::While {
                condition,
                body,
                span: sp(),
            }),
        1 => arb_stmt_block(depth - 1, in_loop, in_fn).prop_map(|body| Statement::Defer {
            body,
            span: sp(),
        }),
    ];

    prop::collection::vec(stmt, 1..=3).boxed()
}

fn arb_program() -> BoxedStrategy<Program> {
    (
        arb_stmt_block(2, false, true),
        arb_stmt_block(1, false, true),
        arb_stmt_block(2, false, false),
    )
        .prop_map(|(h0_body, h1_body, main_body)| {
            let mut statements = vec![
                Statement::VarDecl {
                    name: "a".to_string(),
                    type_hint: None,
                    value: int_expr(0),
                    visibility: Visibility::Private,
                    span: sp(),
                },
                Statement::VarDecl {
                    name: "b".to_string(),
                    type_hint: None,
                    value: int_expr(1),
                    visibility: Visibility::Private,
                    span: sp(),
                },
                Statement::VarDecl {
                    name: "c".to_string(),
                    type_hint: None,
                    value: int_expr(2),
                    visibility: Visibility::Private,
                    span: sp(),
                },
                Statement::EseDef {
                    name: "helper_1".to_string(),
                    visibility: Visibility::Private,
                    is_iranti: false,
                    params: vec![Param {
                        name: "p".to_string(),
                        type_hint: None,
                        default_value: None,
                    }],
                    return_type: None,
                    body: h1_body,
                    effects: Vec::new(),
                    span: sp(),
                },
                Statement::EseDef {
                    name: "helper_0".to_string(),
                    visibility: Visibility::Private,
                    is_iranti: false,
                    params: vec![Param {
                        name: "p".to_string(),
                        type_hint: None,
                        default_value: None,
                    }],
                    return_type: None,
                    body: h0_body,
                    effects: Vec::new(),
                    span: sp(),
                },
            ];
            statements.extend(main_body);
            Program { statements }
        })
        .boxed()
}

fn run_and_check_invariants(program: &Program) {
    let compile_res = catch_unwind(AssertUnwindSafe(|| {
        Compiler::new("generative.ifa").compile(program)
    }))
    .expect("compiler panicked on generated AST");
    let Ok(bytecode) = compile_res else {
        return;
    };

    let run_once = || {
        let mut registry = StdRegistry::new();
        registry.set_capabilities(CapabilitySet::new());
        let mut vm = IfaVM::new()
            .with_registry(Box::new(registry))
            .with_witness_record(&bytecode);
        vm.set_fuel(20_000);

        let exec_res = catch_unwind(AssertUnwindSafe(|| vm.execute_to_completion(&bytecode)))
            .expect("VM panicked on generated bytecode");

        assert!(
            vm.ctx.recovery_stack.is_empty(),
            "recovery_stack leaked {} frame(s)",
            vm.ctx.recovery_stack.len()
        );
        assert!(
            vm.ctx.pending_finally.is_empty(),
            "pending_finally leaked {} entry/entries",
            vm.ctx.pending_finally.len()
        );
        if exec_res.is_ok() {
            assert!(
                vm.ctx.frames.is_empty(),
                "frames leaked {} frame(s) on Ok return",
                vm.ctx.frames.len()
            );
            assert!(
                vm.ctx.stack.is_empty(),
                "stack leaked {} value(s) on Ok return",
                vm.ctx.stack.len()
            );
        }

        let head = vm.witness_log().map(|w| w.chain_head);
        let outcome = exec_res.map(|v| v.to_string()).map_err(|e| e.to_string());
        (outcome, head)
    };

    let first = run_once();
    let second = run_once();
    assert_eq!(
        first, second,
        "non-deterministic execution on generated AST"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn proptest_ast_control_flow_invariants_and_determinism(program in arb_program()) {
        run_and_check_invariants(&program);
    }

    #[test]
    fn proptest_parser_token_soup_never_panics(
        tokens in prop::collection::vec(
            prop_oneof![
                Just("ayanmo"),
                Just("x"),
                Just("="),
                Just("1"),
                Just(";"),
                Just("ese"),
                Just("f()"),
                Just("gbiyanju"),
                Just("gba"),
                Just("(e)"),
                Just("nipari"),
                Just("nigba"),
                Just("ti"),
                Just("bibeko"),
                Just("defer"),
                Just("pada"),
                Just("ta"),
                Just("da"),
                Just("tesiwaju"),
                Just("{"),
                Just("}"),
            ],
            1..=30
        )
    ) {
        let src = tokens.join(" ");
        let _ = catch_unwind(AssertUnwindSafe(|| parse(&src)))
            .expect("parser panicked on generated token soup");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    #[ignore = "deep AST fuzzing for control-flow interactions"]
    fn proptest_ast_deep_fuzz(program in arb_program()) {
        run_and_check_invariants(&program);
    }
}
