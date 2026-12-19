use ifa_babalawo::*;
use ifa_parser::parse;

fn check(src: &str) -> Babalawo {
    let program = parse(src).expect("Failed to parse source");
    check_program(&program, "test.ifa")
}

#[test]
fn test_iwa_shape_mismatch() {
    let src = r#"
    iwa Logger {
        open();
    }
    
    ayanmo log: Iwa<Logger> = {
        "wrong": ese() {}
    };
    "#;
    let baba = check(src);
    assert!(baba.has_errors(), "Should catch missing method");
    assert!(
        baba.diagnostics
            .iter()
            .any(|d| d.error.code == "IWA_SHAPE_MISMATCH")
    );
}

#[test]
fn test_iwa_pele_lifecycle_tracking() {
    let src = r#"
    iwa Logger {
        #[iwa_pele_pair(open, close)]
        open();
        close();
    }
    
    ayanmo log: Iwa<Logger> = {
        "open": ese() { Odi.ko("Opened"); },
        "close": ese() { Odi.ko("Closed"); }
    };
    
    log.open();
    "#;
    let baba = check(src);
    println!("{:#?}", baba.diagnostics);
    assert!(baba.has_errors(), "Should catch unbalanced iwa_pele_pair");
    assert!(
        baba.diagnostics
            .iter()
            .any(|d| d.error.message.contains("was never closed"))
    );
}

#[test]
fn test_iwa_pele_lifecycle_tracking_balanced() {
    let src = r#"
    iwa Logger {
        #[iwa_pele_pair(open, close)]
        open();
        close();
    }
    
    ayanmo log: Iwa<Logger> = {
        "open": ese() { Odi.ko("Opened"); },
        "close": ese() { Odi.ko("Closed"); }
    };
    
    log.open();
    log.close();
    "#;
    let baba = check(src);
    println!("TRACKING BALANCED DIAGNOSTICS: {:#?}", baba.diagnostics);
    assert!(!baba.has_errors(), "Should pass when balanced");
}

#[test]
fn test_hosted_borrow_rejected() {
    let src = r#"
    ayanmo x = 42;
    ayanmo r1 = &x;
    ayanmo r2 = &mut x;
    "#;
    let baba = check(src);
    let unsupported: Vec<_> = baba
        .diagnostics
        .iter()
        .filter(|d| d.error.code == "UNSUPPORTED_BORROW")
        .collect();
    assert_eq!(
        unsupported.len(),
        2,
        "Expected 2 UNSUPPORTED_BORROW errors, got {:?}",
        baba.diagnostics
    );
}

#[test]
fn test_literal_address_of_allowed() {
    let src = r#"
    ayanmo mmio = &0x4000;
    "#;
    let baba = check(src);
    assert!(
        !baba.has_errors(),
        "Literal address-of should pass in hosted mode, got {:?}",
        baba.diagnostics
    );
}

#[test]
fn test_iso_expr_parsing_and_checking() {
    let src = r#"
    ayanmo x = iso 42;
    "#;
    let baba = check(src);
    assert!(
        !baba.has_errors(),
        "Isolated graph parsing should pass checks"
    );
}

#[test]
fn test_region_escape_rules_enforced_in_ailewu() {
    let src = r#"
    ese bad_return() {
        ailewu {
            ebo "r" {
                ayanmo p = alloc(8);
                pada p + 1;
            }
        }
    }

    ailewu {
        ayanmo outer = 0;
        ebo "w" {
            ayanmo p = alloc(8);
            outer = p;
            ayanmo xs = [p];
            ayanmo f = ese() { ayanmo q = p; };
            Osa.ise(p);
            ta p;
        }
    }
    "#;
    let baba = check(src);
    let escapes: Vec<_> = baba
        .diagnostics
        .iter()
        .filter(|d| d.error.code == "REGION_ESCAPE")
        .collect();
    assert_eq!(
        escapes.len(),
        6,
        "Expected 6 REGION_ESCAPE diagnostics (return, outer assign, list, closure, Osa.ise, throw), got {:?}",
        baba.diagnostics
    );
}

#[test]
fn test_region_flow_sensitive_clear_and_branch_merge() {
    let src = r#"
    ailewu {
        ebo "ok" {
            ayanmo p = alloc(8);
            p = 42;
            ayanmo xs = [p];
        }
    }
    "#;
    let baba = check(src);
    assert!(
        !baba
            .diagnostics
            .iter()
            .any(|d| d.error.code == "REGION_ESCAPE"),
        "Plain reassignment should clear pointer origin, got {:?}",
        baba.diagnostics
    );
}

#[test]
fn test_view_debt_aliasing_gpu_sync_and_release() {
    let src = r#"
    ailewu {
        ayanmo buf = [1, 2, 3];
        ayanmo r1 = read_view(buf);
        ayanmo r2 = read_view(buf);
        ayanmo w_conflict = write_view(buf);
        release(r1);
        release(r2);
        gpu_launch(buf);
        ayanmo x = buf[0];
        gpu_sync();
        ayanmo y = buf[0];
    }
    "#;
    let baba = check(src);
    let conflicts: Vec<_> = baba
        .diagnostics
        .iter()
        .filter(|d| d.error.code == "VIEW_CONFLICT")
        .collect();
    assert_eq!(
        conflicts.len(),
        2,
        "Expected 2 VIEW_CONFLICT errors (write_view while read_views active, and buf[0] before gpu_sync), got {:?}",
        baba.diagnostics
    );
}

#[test]
fn test_view_debt_rejects_await_and_second_class_escape() {
    let src = r#"
    daro ese bad_view() {
        ailewu {
            ayanmo buf = [1, 2];
            ayanmo v = read_view(buf);
            ayanmo xs = [v];
            ayanmo f = ese() { ayanmo q = v; };
            reti v;
        }
    }
    "#;
    let baba = check(src);
    assert!(
        baba.diagnostics
            .iter()
            .any(|d| d.error.code == "VIEW_CONFLICT"),
        "Expected VIEW_CONFLICT across await, got {:?}",
        baba.diagnostics
    );
    let escapes: Vec<_> = baba
        .diagnostics
        .iter()
        .filter(|d| d.error.code == "VIEW_ESCAPE")
        .collect();
    assert_eq!(
        escapes.len(),
        2,
        "Expected 2 VIEW_ESCAPE errors (List + closure capture), got {:?}",
        baba.diagnostics
    );
}
