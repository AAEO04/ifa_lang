//! End-to-end tests for Coop Wasm FFI, host bridge functions (`register_bridge_fn`),
//! `Ẹbọ` scoped resource cleanup, two-way `FuelBudget` accounting, and `WitnessLog` replay.

use ifa_std::sandbox_shim::{CapabilitySet, Ofun};
use ifa_std::vm_registry::{StdRegistry, domain};
use ifa_vm::IfaVM;
use ifa_vm::IfaValue;
use ifa_vm::bytecode::Bytecode;
use ifa_vm::error::IfaError;
use ifa_vm::native::{OduRegistry, VmContext};

#[test]
fn host_bridge_fn_enforces_capabilities_rejects_handles_and_redacts_secrets() {
    let mut reg = StdRegistry::new();
    reg.register_bridge_fn(
        "kv",
        "get",
        Ofun::Bridge {
            language: "host".into(),
            target: "kv:get".into(),
        },
        false,
        |args| {
            let key = args.first().map(|v| v.to_string()).unwrap_or_default();
            Ok(IfaValue::str(format!("val:{key}")))
        },
    );
    reg.register_bridge_fn(
        "auth",
        "token",
        Ofun::Bridge {
            language: "host".into(),
            target: "auth:token".into(),
        },
        true,
        |_args| Ok(IfaValue::str("super_secret_host_api_key")),
    );
    reg.register_bridge_fn(
        "bad",
        "handle",
        Ofun::Bridge {
            language: "host".into(),
            target: "bad:handle".into(),
        },
        false,
        |_args| {
            Ok(IfaValue::Resource(std::sync::Arc::new(
                ifa_types::ResourceToken(99),
            )))
        },
    );

    // Without capability grants, Coop.host fails closed.
    {
        let mut vm = IfaVM::new();
        let bc = Bytecode::new("host_deny");
        let mut ctx = VmContext {
            vm: &mut vm,
            bytecode: &bc,
        };
        let err = reg
            .call(
                domain::COOP,
                "host",
                vec![
                    IfaValue::str("kv"),
                    IfaValue::str("get"),
                    IfaValue::list(vec![IfaValue::str("port")]),
                ],
                &mut ctx,
            )
            .expect_err("missing Bridge cap must fail closed");
        assert!(matches!(err, IfaError::PermissionDenied(_)), "{err:?}");
    }

    // Grant only kv:get and auth:token, and verify secret redaction in WitnessLog.
    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Bridge {
        language: "host".into(),
        target: "kv:get".into(),
    });
    caps.grant(Ofun::Bridge {
        language: "host".into(),
        target: "auth:token".into(),
    });
    caps.grant(Ofun::Bridge {
        language: "host".into(),
        target: "bad:handle".into(),
    });
    reg.set_capabilities(caps);

    let mut vm = IfaVM::new();
    let bc = Bytecode::new("host_ok");
    let mut witness = ifa_vm::witness::WitnessLog::record(bc.hash());

    {
        let mut ctx = VmContext {
            vm: &mut vm,
            bytecode: &bc,
        };
        let v = reg
            .call(
                domain::COOP,
                "host",
                vec![
                    IfaValue::str("kv"),
                    IfaValue::str("get"),
                    IfaValue::list(vec![IfaValue::str("port")]),
                ],
                &mut ctx,
            )
            .unwrap();
        assert_eq!(v, IfaValue::str("val:port"));
        witness
            .record_event_with_redaction(1, domain::COOP, "host", &[], &v, vm.witness_redact_next)
            .unwrap();
        vm.witness_redact_next = false;
    }

    {
        let mut ctx = VmContext {
            vm: &mut vm,
            bytecode: &bc,
        };
        let secret = reg
            .call(
                domain::COOP,
                "host",
                vec![IfaValue::str("auth"), IfaValue::str("token")],
                &mut ctx,
            )
            .unwrap();
        assert!(ctx.vm.witness_redact_next);
        witness
            .record_event_with_redaction(
                2,
                domain::COOP,
                "host",
                &[],
                &secret,
                vm.witness_redact_next,
            )
            .unwrap();
        vm.witness_redact_next = false;
    }

    assert!(matches!(
        &witness.events[1].result,
        ifa_types::IfaShared::Str(s) if s.starts_with("__REDACTED__:")
    ));

    // Raw ResourceToken return from host bridge must be rejected.
    {
        let mut ctx = VmContext {
            vm: &mut vm,
            bytecode: &bc,
        };
        let err = reg
            .call(
                domain::COOP,
                "host",
                vec![IfaValue::str("bad"), IfaValue::str("handle")],
                &mut ctx,
            )
            .expect_err("raw ResourceToken return must be rejected");
        assert!(err.to_string().contains("ResourceToken"), "{err}");
    }
}

#[cfg(all(feature = "wasm_ffi", not(target_arch = "wasm32")))]
#[test]
fn coop_wasm_e2e_persistent_state_bytes_abi_fuel_and_ebo_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let wasm_path = dir.path().join("plugin.wasm");
    let wasm = wat::parse_str(
        r#"(module
            (memory (export "memory") 1)
            (global $counter (mut i64) (i64.const 0))
            (global $bump (mut i32) (i32.const 1024))
            (func (export "inc") (result i64)
                (global.set $counter (i64.add (global.get $counter) (i64.const 1)))
                (global.get $counter)
            )
            (func (export "spin") (result i64)
                (loop $l (br $l))
                (i64.const 0)
            )
            (func (export "alloc") (param $n i32) (result i32)
                (local $p i32)
                (local.set $p (global.get $bump))
                (global.set $bump (i32.add (local.get $p) (local.get $n)))
                (local.get $p)
            )
            (func (export "dealloc") (param i32 i32))
            (func (export "to_upper") (param $ptr i32) (param $len i32) (result i64)
                (local $i i32)
                (local $b i32)
                (loop $loop
                    (if (i32.lt_s (local.get $i) (local.get $len))
                        (then
                            (local.set $b (i32.load8_u (i32.add (local.get $ptr) (local.get $i))))
                            (if (i32.and (i32.ge_s (local.get $b) (i32.const 97))
                                         (i32.le_s (local.get $b) (i32.const 122)))
                                (then
                                    (i32.store8
                                        (i32.add (local.get $ptr) (local.get $i))
                                        (i32.sub (local.get $b) (i32.const 32)))
                                )
                            )
                            (local.set $i (i32.add (local.get $i) (i32.const 1)))
                            (br $loop)
                        )
                    )
                )
                (i64.or
                    (i64.shl (i64.extend_i32_u (local.get $ptr)) (i64.const 32))
                    (i64.extend_i32_u (local.get $len))
                )
            )
        )"#,
    )
    .unwrap();
    std::fs::write(&wasm_path, &wasm).unwrap();

    let mut caps = CapabilitySet::new();
    caps.grant(Ofun::Bridge {
        language: "wasm".into(),
        target: "plugin.wasm".into(),
    });
    caps.grant(Ofun::ReadFiles {
        root: dir.path().to_path_buf(),
    });

    let mut reg = StdRegistry::new();
    reg.set_capabilities(caps);

    let mut vm = IfaVM::new().with_fuel(500);
    let bc = Bytecode::new("coop_e2e");

    // Enter an Ẹbọ epoch, load the Wasm plugin, call inc() twice + call_str, then exit Ẹbọ.
    let epoch_id = vm.opon.begin_epoch_id("coop_scope").unwrap();
    vm.ctx.epoch_stack.push(epoch_id);

    let handle = {
        let mut ctx = VmContext {
            vm: &mut vm,
            bytecode: &bc,
        };
        reg.call(
            domain::COOP,
            "load",
            vec![IfaValue::str(wasm_path.to_string_lossy().to_string())],
            &mut ctx,
        )
        .expect("Coop.load should succeed")
    };
    let token = match &handle {
        IfaValue::Resource(tok) => **tok,
        other => panic!("expected ResourceToken, got {other:?}"),
    };
    assert!(vm.resource_registry.contains(token));

    // Persistent instance state across calls.
    {
        let mut ctx = VmContext {
            vm: &mut vm,
            bytecode: &bc,
        };
        let r1 = reg
            .call(
                domain::COOP,
                "call",
                vec![handle.clone(), IfaValue::str("inc")],
                &mut ctx,
            )
            .unwrap();
        let r2 = reg
            .call(
                domain::COOP,
                "call",
                vec![handle.clone(), IfaValue::str("inc")],
                &mut ctx,
            )
            .unwrap();
        assert_eq!(r1, IfaValue::int(1));
        assert_eq!(r2, IfaValue::int(2));

        let upper = reg
            .call(
                domain::COOP,
                "call_str",
                vec![
                    handle.clone(),
                    IfaValue::str("to_upper"),
                    IfaValue::str("ase"),
                ],
                &mut ctx,
            )
            .unwrap();
        assert_eq!(upper, IfaValue::str("ASE"));
    }

    // Infinite loop inside Wasm must exhaust VM fuel cleanly.
    {
        let mut ctx = VmContext {
            vm: &mut vm,
            bytecode: &bc,
        };
        let err = reg
            .call(
                domain::COOP,
                "call",
                vec![handle.clone(), IfaValue::str("spin")],
                &mut ctx,
            )
            .expect_err("infinite loop must exhaust FuelBudget");
        assert!(matches!(err, IfaError::FuelExhausted { .. }), "{err:?}");
    }

    // Exiting the Ẹbọ epoch must close the ResourceToken and drop the Wasm instance.
    vm.ctx.epoch_stack.pop();
    vm.opon.end_epoch_id(epoch_id).unwrap();
    assert!(
        !vm.resource_registry.contains(token),
        "Ẹbọ epoch exit must close Coop ResourceToken"
    );

    let mut ctx = VmContext {
        vm: &mut vm,
        bytecode: &bc,
    };
    let after_drop = reg
        .call(
            domain::COOP,
            "call",
            vec![handle, IfaValue::str("inc")],
            &mut ctx,
        )
        .expect_err("calling dropped handle must fail");
    assert!(after_drop.to_string().contains("not found"), "{after_drop}");
}
