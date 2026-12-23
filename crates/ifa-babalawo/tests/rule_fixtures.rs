//! Babalawo static-analysis rule fixtures (pass + fail per rule).
//!
//! Uses plain Rust tests over `ifa_parser::parse` + `ifa_babalawo::check_program`
//! so every diagnostic code has regression coverage without `trybuild` overhead.

use ifa_babalawo::check_program;
use ifa_parser::parse;

fn assert_has_code(src: &str, code: &str) {
    let prog = parse(src).unwrap_or_else(|e| panic!("failed to parse fixture for {code}: {e}"));
    let baba = check_program(&prog, "fixture.ifa");
    assert!(
        baba.diagnostics.iter().any(|d| d.error.code == code),
        "expected diagnostic '{code}' for:\n{src}\ngot: {:?}",
        baba.diagnostics
    );
}

fn assert_clean(src: &str) {
    let prog = parse(src).unwrap_or_else(|e| panic!("failed to parse clean fixture: {e}"));
    let baba = check_program(&prog, "fixture.ifa");
    assert!(
        !baba.has_errors(),
        "expected no Babalawo errors for:\n{src}\ngot: {:?}",
        baba.diagnostics
    );
}

#[test]
fn rule_undefined_variable_pass_and_fail() {
    assert_clean("ayanmo x = 10;\nIrosu.fo(x);\n");
    assert_has_code("Irosu.fo(not_declared);\n", "UNDEFINED_VARIABLE");
}

#[test]
fn rule_await_outside_async_pass_and_fail() {
    assert_clean(
        r#"
        daro ese fetch() {
            ayanmo r = reti Osa.ise("ok");
            pada r;
        }
        "#,
    );
    assert_has_code(
        r#"
        ese sync_fn() {
            ayanmo r = reti Osa.ise("bad");
            pada r;
        }
        "#,
        "AWAIT_OUTSIDE_ASYNC",
    );
}

#[test]
fn rule_non_exhaustive_match_pass_and_fail() {
    assert_clean(
        r#"
        ese handle(res) {
            ayanmo out = 0;
            match (res) {
                Ire(v) => { out = v; }
                Ibi(e) => { out = e; }
            }
            pada out;
        }
        "#,
    );
    assert_has_code(
        r#"
        ese handle(res) {
            match (res) {
                Ire(v) => { Irosu.fo(v); }
            }
        }
        "#,
        "NON_EXHAUSTIVE_MATCH",
    );
    assert_has_code(
        r#"
        ese handle(res) {
            match (res) {
                Ire(v) if v > 0 => { Irosu.fo(v); }
                Ibi(e) => { Irosu.fo(e); }
            }
        }
        "#,
        "NON_EXHAUSTIVE_MATCH",
    );
}

#[test]
fn rule_use_after_move_pass_and_fail() {
    assert_clean(
        r#"
        ese ok() {
            ayanmo x = [1, 2];
            ayanmo y = yanda x;
            pada y;
        }
        "#,
    );
    assert_has_code(
        r#"
        ese bad() {
            ayanmo x = [1, 2];
            ayanmo y = yanda x;
            pada x;
        }
        "#,
        "USE_AFTER_MOVE",
    );
}

#[test]
fn rule_non_iterable_warning() {
    assert_clean("fun x ninu [1, 2, 3] { Irosu.fo(x); }\n");
    assert_has_code("fun x ninu 42 { Irosu.fo(x); }\n", "NON_ITERABLE");
}
