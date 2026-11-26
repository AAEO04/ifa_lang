//! Target-specific constraint checks for embedded profiles.

use ifa_babalawo::{BabalawoConfig, analyze_program};
use ifa_parser::parse;
use ifa_types::target::Target;

#[test]
fn embedded_target_rejects_try_catch() {
    let src = r#"
    gbiyanju {
        ayanmo x = 1;
    } gba (e) {
        ayanmo y = 2;
    }
    "#;
    let program = parse(src).expect("parse failed");
    let config = BabalawoConfig {
        target: Target::EmbeddedTier0,
        include_wisdom: false,
        taboos: Vec::new(),
    };
    let (baba, _) = analyze_program(&program, "test.ifa", config);
    assert!(baba.error_count() > 0, "Embedded target must reject try/catch");
    let formatted = baba.format();
    assert!(
        formatted.contains("Try/Catch"),
        "Diagnostic should name Try/Catch rejection, got: {formatted}"
    );
}

#[test]
fn embedded_target_rejects_async_await() {
    let src = r#"
    ayanmo x = reti compute();
    "#;
    let program = parse(src).expect("parse failed");
    let config = BabalawoConfig {
        target: Target::EmbeddedTier0,
        include_wisdom: false,
        taboos: Vec::new(),
    };
    let (baba, _) = analyze_program(&program, "test.ifa", config);
    assert!(baba.error_count() > 0, "Embedded target must reject async/await");
    let formatted = baba.format();
    assert!(
        formatted.contains("Async/Await"),
        "Diagnostic should name Async/Await rejection, got: {formatted}"
    );
}

#[test]
fn embedded_target_rejects_imports_and_closures() {
    let src = r#"
    import std.otura;
    ayanmo f = ese(x) { pada x + 1; };
    "#;
    let program = parse(src).expect("parse failed");
    let config = BabalawoConfig {
        target: Target::EmbeddedTier0,
        include_wisdom: false,
        taboos: Vec::new(),
    };
    let (baba, _) = analyze_program(&program, "test.ifa", config);
    assert!(baba.error_count() >= 2, "Embedded target must reject imports and closures");
}

#[test]
fn embedded_target_accepts_clean_arithmetic_and_functions() {
    let src = r#"
    ese add(a, b) {
        pada a + b;
    }

    ayanmo res = add(5, 10);
    "#;
    let program = parse(src).expect("parse failed");
    let config = BabalawoConfig {
        target: Target::EmbeddedTier0,
        include_wisdom: false,
        taboos: Vec::new(),
    };
    let (baba, _) = analyze_program(&program, "test.ifa", config);
    assert_eq!(
        baba.error_count(),
        0,
        "Clean arithmetic and functions must pass embedded target checks"
    );
}
