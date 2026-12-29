//! Cross-domain interoperability, authorization, and resource lifecycle tests.

use ifa_std::vm_registry::StdRegistry;
use ifa_types::capability::{CapabilitySet, OduGrid};
use ifa_types::registry::{ResourceState, set_current_epoch_id};
use ifa_types::{IfaError, IfaValue};
use ifa_vm::bytecode::Bytecode;
use ifa_vm::native::{OduRegistry, VmContext};
use ifa_vm::vm::IfaVM;
use tempfile::tempdir;

#[test]
fn test_call_and_call_fast_enforce_identical_authorization() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("auth.txt");
    let path_str = path.to_str().unwrap().to_string();

    let mut caps = CapabilitySet::default();
    caps.grant_all();
    // Deny Odi.ka (method 0x01) ONLY — must NOT clear Odi WRITE bit (bit 1)!
    caps.deny_odu(3, 0x01);

    let mut reg = StdRegistry::new();
    reg.set_capabilities(caps);
    let bc = Bytecode::new("test");
    let mut vm = IfaVM::new();
    let mut ctx = VmContext {
        vm: &mut vm,
        bytecode: &bc,
    };

    // Writing (0x02) must still succeed on both call paths.
    reg.call(
        3,
        "ko",
        vec![IfaValue::str(path_str.clone()), IfaValue::str("ok")],
        &mut ctx,
    )
    .expect("Odi.ko should still be allowed when only Odi.ka is denied");
    reg.call_fast(
        3,
        0x0302,
        vec![IfaValue::str(path_str.clone()), IfaValue::str("ok2")],
        &mut ctx,
    )
    .expect("Odi.ko fast call should still be allowed");

    // Reading (0x0301) must be denied on BOTH call and call_fast.
    let err_named = reg
        .call(3, "ka", vec![IfaValue::str(path_str.clone())], &mut ctx)
        .unwrap_err();
    assert!(matches!(err_named, IfaError::PermissionDenied(_)));

    let err_fast = reg
        .call_fast(3, 0x0301, vec![IfaValue::str(path_str)], &mut ctx)
        .unwrap_err();
    assert!(matches!(err_fast, IfaError::PermissionDenied(_)));
}

#[test]
fn test_clone_registry_preserves_taboo_matrix() {
    let mut caps = CapabilitySet::default();
    caps.grant_all();
    let mut reg = StdRegistry::new();
    reg.set_capabilities(caps);
    // Ban Irosu (4) -> Odi (3)
    reg.register_taboo(4, 3);

    let bc = Bytecode::new("test");
    let mut vm1 = IfaVM::new();
    let mut ctx1 = VmContext {
        vm: &mut vm1,
        bytecode: &bc,
    };
    reg.call(4, "mo", vec![], &mut ctx1).unwrap();

    // Forked registry must still enforce the taboo and inherited history.
    let cloned = reg.clone_registry();
    let mut vm2 = IfaVM::new();
    let mut ctx2 = VmContext {
        vm: &mut vm2,
        bytecode: &bc,
    };
    let dir = tempdir().unwrap();
    let res = cloned.call(
        3,
        "wa",
        vec![IfaValue::str(dir.path().to_str().unwrap())],
        &mut ctx2,
    );
    assert!(matches!(res, Err(IfaError::PermissionDenied(_))));
}

#[test]
fn test_odi_to_irete_to_odi_buffer_composition_and_typed_close() {
    let dir = tempdir().unwrap();
    let src_path = dir.path().join("input.txt");
    let dst_path = dir.path().join("digest.txt");

    let mut caps = CapabilitySet::default();
    caps.grant_all();
    let mut reg = StdRegistry::new();
    reg.set_capabilities(caps);
    let bc = Bytecode::new("test");
    let mut vm = IfaVM::new();
    let mut ctx = VmContext {
        vm: &mut vm,
        bytecode: &bc,
    };

    // 1. Write sample file via Odi handle
    let wf = reg
        .call(
            3,
            "open",
            vec![
                IfaValue::str(src_path.to_str().unwrap()),
                IfaValue::str("w"),
            ],
            &mut ctx,
        )
        .unwrap();
    reg.call(
        3,
        "write",
        vec![wf.clone(), IfaValue::str("Hello Ifa-Lang!")],
        &mut ctx,
    )
    .unwrap();
    reg.call(3, "close", vec![wf.clone()], &mut ctx).unwrap();
    // Double close must error cleanly
    assert!(reg.call(3, "close", vec![wf], &mut ctx).is_err());

    // 2. Read in small 5-byte chunks via reusable Ika.buf -> accumulate -> Irete.hash -> Odi.ko
    let rf = reg
        .call(
            3,
            "open",
            vec![
                IfaValue::str(src_path.to_str().unwrap()),
                IfaValue::str("r"),
            ],
            &mut ctx,
        )
        .unwrap();
    let buf = reg
        .call(10, "buf", vec![IfaValue::int(5)], &mut ctx)
        .unwrap();

    // Wrong-type close must fail and keep both handles alive
    assert!(reg.call(3, "close", vec![buf.clone()], &mut ctx).is_err());
    assert!(
        reg.call(10, "buf_close", vec![rf.clone()], &mut ctx)
            .is_err()
    );

    let mut collected = String::new();
    loop {
        let n = reg
            .call(3, "read_into", vec![rf.clone(), buf.clone()], &mut ctx)
            .unwrap();
        if matches!(n, IfaValue::Int(0)) {
            break;
        }
        let s = reg
            .call(10, "buf_to_str", vec![buf.clone()], &mut ctx)
            .unwrap();
        collected.push_str(&s.to_string());
    }
    assert_eq!(collected, "Hello Ifa-Lang!");

    let digest = reg
        .call(13, "hash", vec![IfaValue::str(collected)], &mut ctx)
        .unwrap();
    reg.call(
        3,
        "ko",
        vec![IfaValue::str(dst_path.to_str().unwrap()), digest.clone()],
        &mut ctx,
    )
    .unwrap();

    // Scope cleanup closes outstanding handles
    set_current_epoch_id(42);
    let scoped_buf = reg
        .call(10, "buf", vec![IfaValue::int(16)], &mut ctx)
        .unwrap();
    let tok = match scoped_buf {
        IfaValue::Resource(ref r) => **r,
        _ => panic!("expected resource"),
    };
    assert_eq!(ctx.resource_registry().state(tok), ResourceState::Open);
    assert_eq!(ctx.resource_registry().close_scope(42), 1);
    assert_eq!(ctx.resource_registry().state(tok), ResourceState::Closed);
    set_current_epoch_id(0);

    reg.call(3, "close", vec![rf], &mut ctx).unwrap();
    reg.call(10, "buf_close", vec![buf], &mut ctx).unwrap();

    // OduGrid effect mask check: revoking WRITE on Odi blocks Odi.ko
    let mut restricted = CapabilitySet::default();
    restricted.grant_all();
    let mut grid = OduGrid::ALL;
    grid.revoke(3, 1); // bit 1 = WRITE
    restricted.attenuate_odu(grid);
    let mut reg2 = StdRegistry::new();
    reg2.set_capabilities(restricted);
    let mut vm2 = IfaVM::new();
    let mut ctx2 = VmContext {
        vm: &mut vm2,
        bytecode: &bc,
    };
    assert!(matches!(
        reg2.call(
            3,
            "ko",
            vec![
                IfaValue::str(dst_path.to_str().unwrap()),
                IfaValue::str("x")
            ],
            &mut ctx2,
        ),
        Err(IfaError::PermissionDenied(_))
    ));
}
