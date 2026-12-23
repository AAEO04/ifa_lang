//! Layer 2 — VM-Dispatch Capability, Attenuation, Fuel, and Witness Governance.
//!
//! Unlike struct-only tests in `ifa-sandbox`, these tests compile `.ifa` source
//! into bytecode and execute it on `IfaVM` with `StdRegistry` so every `Ofun`
//! policy, `OduGrid` attenuation, fuel limit, and witness chain check is
//! verified at the actual VM dispatch boundary.

use ifa_compiler::Compiler;
use ifa_parser::parse;
use ifa_sandbox::{CapabilitySet, Ofun};
use ifa_std::vm_registry::StdRegistry;
use ifa_vm::IfaValue;
use ifa_vm::error::IfaError;
use ifa_vm::vm::IfaVM;
use ifa_vm::witness::WitnessLog;
use std::fs;

fn compile_src(source: &str, name: &str) -> ifa_vm::Bytecode {
    let program = parse(source).expect("parse");
    Compiler::new(name).compile(&program).expect("compile")
}

fn run_with_caps(source: &str, caps: CapabilitySet) -> Result<IfaValue, IfaError> {
    let bytecode = compile_src(source, "layer2.ifa");
    let mut registry = StdRegistry::new();
    registry.set_capabilities(caps);
    let mut vm = IfaVM::new().with_registry(Box::new(registry));
    vm.execute(&bytecode)
}

fn run_with_caps_and_fuel(
    source: &str,
    caps: CapabilitySet,
    fuel: u64,
) -> (Result<IfaValue, IfaError>, IfaVM) {
    let bytecode = compile_src(source, "layer2_fuel.ifa");
    let mut registry = StdRegistry::new();
    registry.set_capabilities(caps);
    let mut vm = IfaVM::new().with_registry(Box::new(registry));
    vm.set_fuel(fuel);
    let res = vm.execute(&bytecode);
    (res, vm)
}

#[test]
fn vm_dispatch_denies_all_ofun_families_when_ungranted() {
    let cases = [
        ("stdio", r#"Irosu.fo("blocked");"#),
        ("time", r#"ayanmo t = Iwori.now();"#),
        ("random", r#"ayanmo r = Owonrin.range(1, 10);"#),
        ("read_files", r#"ayanmo c = Odi.ka("Cargo.toml");"#),
        (
            "write_files",
            r#"Odi.ko("layer2_should_not_exist.txt", "x");"#,
        ),
        (
            "network",
            r#"ayanmo body = Otura.gba("https://example.com");"#,
        ),
        ("execute", r#"ayanmo out = Ogunda.sise("echo", ["hi"]);"#),
        ("env", r#"ayanmo p = Ogunda.ayika("PATH");"#),
        ("crypto_sha256", r#"ayanmo h = Irete.sha256("abc");"#),
        ("crypto_kdf", r#"ayanmo k = Irete.kdf("pw", "salt", 10);"#),
    ];

    for (label, src) in cases {
        let err = run_with_caps(src, CapabilitySet::new())
            .expect_err(&format!("{label} must fail with empty CapabilitySet"));
        assert!(
            matches!(err, IfaError::PermissionDenied(_)),
            "{label}: expected PermissionDenied, got {err:?}"
        );
    }
}

#[test]
fn vm_dispatch_allows_granted_capabilities_and_blocks_path_traversal() {
    let dir = std::env::temp_dir().join("ifa_layer2_cap_fs");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let inside = dir.join("ok.txt");
    fs::write(&inside, "hello-layer2").unwrap();

    let outside = std::env::temp_dir().join("ifa_layer2_outside.txt");
    fs::write(&outside, "secret").unwrap();

    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::ReadFiles { root: dir.clone() });
    caps.grant(Ofun::WriteFiles { root: dir.clone() });
    caps.grant(Ofun::Crypto);
    caps.grant(Ofun::Time);
    caps.grant(Ofun::Random);
    caps.grant(Ofun::Stdio);

    let inside_str = inside.display().to_string().replace('\\', "/");
    let ok_src = format!(
        r#"
        ayanmo c = Odi.ka("{inside_str}");
        ayanmo st = Odi.ipo("{inside_str}");
        ayanmo h = Irete.sha256(c);
        ayanmo t = Iwori.now();
        ayanmo r = Owonrin.range(1, 5);
        Irosu.fo(h);
        "#
    );
    run_with_caps(&ok_src, caps.clone()).expect("granted capabilities should succeed");

    // Path traversal out of granted root must be blocked at VM dispatch.
    let traversal_path = format!("{}/../ifa_layer2_outside.txt", dir.display()).replace('\\', "/");
    let read_escape = format!(r#"ayanmo s = Odi.ka("{traversal_path}");"#);
    let err = run_with_caps(&read_escape, caps.clone())
        .expect_err("path traversal outside ReadFiles root must fail");
    assert!(
        matches!(err, IfaError::PermissionDenied(_)),
        "expected PermissionDenied on read traversal, got {err:?}"
    );

    let write_escape = format!(r#"Odi.ko("{traversal_path}", "pwn");"#);
    let err = run_with_caps(&write_escape, caps)
        .expect_err("path traversal outside WriteFiles root must fail");
    assert!(
        matches!(err, IfaError::PermissionDenied(_)),
        "expected PermissionDenied on write traversal, got {err:?}"
    );

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_file(&outside);
}

#[test]
fn vm_dispatch_enforces_ssrf_even_with_wildcard_network_grant() {
    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Network {
        domains: vec!["*".to_string()],
    });

    for url in [
        "http://127.0.0.1:8080/secret",
        "http://169.254.169.254/latest/meta-data/",
    ] {
        let src = format!(r#"ayanmo r = Otura.gba("{url}");"#);
        let err = run_with_caps(&src, caps.clone())
            .expect_err("wildcard Network grant must still block SSRF targets");
        assert!(
            matches!(
                err,
                IfaError::SsrfBlocked(_) | IfaError::PermissionDenied(_)
            ),
            "expected SSRF/permission block for {url}, got {err:?}"
        );
    }
}

#[test]
fn vm_dispatch_enforces_intersect_attenuation_and_odu_deny_grid() {
    let mut full = CapabilitySet::new();
    full.grant(Ofun::Stdio);
    full.grant(Ofun::Crypto);

    let mut ceiling = CapabilitySet::new();
    ceiling.grant(Ofun::Stdio);

    let attenuated = full.intersect(&ceiling);
    run_with_caps(r#"Irosu.fo("allowed");"#, attenuated.clone())
        .expect("Stdio survives intersection");
    let err = run_with_caps(r#"ayanmo h = Irete.sha256("abc");"#, attenuated)
        .expect_err("Crypto stripped by intersect must fail at VM dispatch");
    assert!(
        matches!(err, IfaError::PermissionDenied(_)),
        "expected PermissionDenied after intersect, got {err:?}"
    );

    // Explicit OduGrid domain deny overrides Ofun::Crypto.
    let mut denied = full;
    denied.deny_odu_domain(ifa_types::OduDomain::Irete.dispatch_id().unwrap());
    let err = run_with_caps(r#"ayanmo h = Irete.sha256("abc");"#, denied)
        .expect_err("deny_odu_domain(Irete) must block Irete.sha256");
    assert!(
        matches!(err, IfaError::PermissionDenied(_)),
        "expected PermissionDenied on deny_odu_domain, got {err:?}"
    );
}

#[test]
fn vm_fuel_exhaustion_halts_mid_try_finally_without_bypass() {
    let src = r#"
        ayanmo ran_finally = false;
        gbiyanju {
            ayanmo i = 0;
            nigbati i < 1000 {
                i = i + 1;
            }
        } gba (e) {
            Irosu.fo("should_not_catch_fuel");
        } nipari {
            ran_finally = true;
        }
    "#;
    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Stdio);

    let (res, vm) = run_with_caps_and_fuel(src, caps, 40);
    let err = res.expect_err("40 fuel must exhaust inside 1000-iteration loop");
    assert!(
        matches!(err, IfaError::FuelExhausted { .. })
            || matches!(&err, IfaError::Custom(msg) if msg.contains("fuel exhausted")),
        "expected fuel exhaustion error, got {err:?}"
    );
    assert_eq!(
        vm.get_global("ran_finally").cloned(),
        Some(ifa_vm::IfaValue::Bool(false)),
        "fuel exhaustion must not be caught or bypassed by try/finally"
    );
}

#[test]
fn witness_replay_detects_bytecode_hash_mismatch() {
    let bytecode = compile_src(r#"ayanmo t = Iwori.now();"#, "witness_l2.ifa");
    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Time);

    let mut registry = StdRegistry::new();
    registry.set_capabilities(caps.clone());
    let mut vm = IfaVM::new().with_registry(Box::new(registry));
    let expected_hash = 0xDEAD_BEEF_CAFE_BABEu64;
    vm.witness = Some(WitnessLog::record(expected_hash));
    vm.execute(&bytecode)
        .expect("recorded execution should pass");

    let recorded = vm.witness.take().expect("witness log attached");
    let recorded_head = recorded.chain_head;
    let events = recorded.events.clone();

    // Replaying with the matching bytecode_hash reproduces the exact chain_head.
    let mut reg_ok = StdRegistry::new();
    reg_ok.set_capabilities(caps.clone());
    let mut vm_ok = IfaVM::new().with_registry(Box::new(reg_ok));
    vm_ok.witness = Some(WitnessLog::replay(expected_hash, events.clone()));
    vm_ok.execute(&bytecode).expect("valid replay should pass");
    assert!(
        vm_ok.witness.take().unwrap().verify_head(&recorded_head),
        "matching replay must reproduce identical chain_head"
    );

    // Replaying with a tampered bytecode_hash must fail chain_head verification.
    let mut reg_bad = StdRegistry::new();
    reg_bad.set_capabilities(caps);
    let mut vm_bad = IfaVM::new().with_registry(Box::new(reg_bad));
    vm_bad.witness = Some(WitnessLog::replay(expected_hash ^ 1, events));
    vm_bad
        .execute(&bytecode)
        .expect("replay executes recorded events");
    assert!(
        !vm_bad.witness.take().unwrap().verify_head(&recorded_head),
        "tampered bytecode_hash must fail chain_head verification"
    );
}
