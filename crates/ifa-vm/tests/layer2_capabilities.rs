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
use ifa_vm::witness::{WitnessDivergence, WitnessLog};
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

#[test]
fn vm_dispatch_gates_odi_kv_open_with_read_and_write() {
    let dir = std::env::temp_dir().join("ifa_layer2_kv_open");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let db_str = dir
        .join("store.db")
        .display()
        .to_string()
        .replace('\\', "/");
    let src = format!(r#"ayanmo kv = Odi.kv_open("{db_str}");"#);

    let err_none = run_with_caps(&src, CapabilitySet::new())
        .expect_err("Odi.kv_open must fail without capabilities");
    assert!(matches!(err_none, IfaError::PermissionDenied(_)));

    let mut caps_ro = CapabilitySet::new();
    caps_ro.grant(Ofun::ReadFiles { root: dir.clone() });
    let err_ro =
        run_with_caps(&src, caps_ro).expect_err("Odi.kv_open must fail with ReadFiles alone");
    assert!(matches!(err_ro, IfaError::PermissionDenied(_)));

    let mut caps_rw = CapabilitySet::new();
    caps_rw.grant(Ofun::ReadFiles { root: dir.clone() });
    caps_rw.grant(Ofun::WriteFiles { root: dir.clone() });
    let res_rw = run_with_caps(&src, caps_rw);
    assert!(
        !matches!(res_rw, Err(IfaError::PermissionDenied(_))),
        "Odi.kv_open with ReadFiles + WriteFiles must pass capability gate: {res_rw:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn vm_dispatch_gates_coop_host_bridge_and_redacts_secrets() {
    let src = r#"ayanmo tok = Coop.host("vault", "token", []); pada tok;"#;
    let bytecode = compile_src(src, "coop_bridge_l2.ifa");

    let reg_none = StdRegistry::new();
    reg_none.register_bridge_fn(
        "vault",
        "token",
        Ofun::Bridge {
            language: "host".into(),
            target: "vault:token".into(),
        },
        true,
        |_| Ok(IfaValue::str("super-secret-value")),
    );
    let mut vm_none = IfaVM::new().with_registry(Box::new(reg_none));
    let err = vm_none
        .execute(&bytecode)
        .expect_err("Coop.host must be denied without Ofun::Bridge");
    assert!(matches!(err, IfaError::PermissionDenied(_)));

    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Bridge {
        language: "host".into(),
        target: "vault:token".into(),
    });
    let mut reg_ok = StdRegistry::new();
    reg_ok.set_capabilities(caps);
    reg_ok.register_bridge_fn(
        "vault",
        "token",
        Ofun::Bridge {
            language: "host".into(),
            target: "vault:token".into(),
        },
        true,
        |_| Ok(IfaValue::str("super-secret-value")),
    );
    let mut vm_ok = IfaVM::new().with_registry(Box::new(reg_ok));
    vm_ok.witness = Some(WitnessLog::record(bytecode.hash()));
    let val = vm_ok
        .execute(&bytecode)
        .expect("Coop.host with Ofun::Bridge should succeed");
    assert_eq!(val, IfaValue::str("super-secret-value"));

    let log = vm_ok.witness.take().unwrap();
    assert_eq!(log.events.len(), 1);
    assert!(
        matches!(&log.events[0].result, ifa_types::IfaShared::Str(s) if s.starts_with("__REDACTED__:")),
        "secret bridge output must be redacted in WitnessLog"
    );

    // Replay of redacted secret call must fail closed.
    let mut vm_replay = IfaVM::new()
        .with_registry(Box::new(StdRegistry::new()))
        .with_witness_replay(log);
    let replay_err = vm_replay
        .execute(&bytecode)
        .expect_err("replay of redacted secret bridge call must fail closed");
    assert!(
        matches!(replay_err, IfaError::Runtime(_)),
        "expected Runtime error on redacted secret replay, got {replay_err:?}"
    );
}

#[test]
fn witness_diff_and_authority_binding_at_vm_layer() {
    let bc = compile_src(r#"ayanmo t = Iwori.now();"#, "witness_diff_l2.ifa");
    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Time);

    let run_with_auth = |auth: Option<[u8; 32]>| -> WitnessLog {
        let mut reg = StdRegistry::new();
        reg.set_capabilities(caps.clone());
        let mut vm = IfaVM::new().with_registry(Box::new(reg));
        vm.witness = Some(WitnessLog::record_with_authority(bc.hash(), auth));
        vm.execute(&bc).expect("Iwori.now should succeed");
        vm.witness.take().unwrap()
    };

    let a1 = Some([0x11u8; 32]);
    let a2 = Some([0x22u8; 32]);
    let log1 = run_with_auth(a1);
    let log2 = run_with_auth(a2);

    assert!(log1.diff(&log1).is_none());
    assert!(matches!(
        log1.diff(&log2),
        Some(WitnessDivergence::AuthorityMismatch { .. })
    ));

    // Distinct crossroads call sequence produces EventMismatch.
    let bc_other = compile_src(
        r#"ayanmo t = Iwori.now(); ayanmo r = Owonrin.range(1, 5);"#,
        "witness_diff_l2_b.ifa",
    );
    let mut caps2 = caps;
    caps2.grant(Ofun::Random);
    let mut reg_other = StdRegistry::new();
    reg_other.set_capabilities(caps2);
    let mut vm_other = IfaVM::new().with_registry(Box::new(reg_other));
    vm_other.witness = Some(WitnessLog::record_with_authority(bc.hash(), a1));
    vm_other.execute(&bc_other).expect("other run should pass");
    let log_other = vm_other.witness.take().unwrap();
    assert!(matches!(
        log1.diff(&log_other),
        Some(WitnessDivergence::LengthMismatch { .. } | WitnessDivergence::EventMismatch { .. })
    ));
}

#[test]
fn vm_phase0_rejects_disallowed_odu_domain_before_execution() {
    let bc = compile_src(
        r#"
        ayanmo x = Otura.get("https://example.com");
    "#,
        "phase0_domain_gate.ifa",
    );
    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Network {
        domains: vec!["*".to_string()],
    });
    let mut reg = StdRegistry::new();
    reg.set_capabilities(caps);

    // Allow only Irosu (4), disallow Otura (12)
    let mut vm = IfaVM::new()
        .with_registry(Box::new(reg))
        .with_allowed_domains(1u32 << 4);
    let err = vm
        .execute(&bc)
        .expect_err("Phase 0c must reject disallowed Otura domain before execution");
    assert!(matches!(err, ifa_types::IfaError::PermissionDenied(_)));
}
