use std::fs;
use std::process::Command;

#[test]
fn test_cli_help() {
    let output = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("--help")
        .output()
        .expect("Failed to execute ifa binary");

    assert!(output.status.success(), "CLI help should succeed");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Ifá-Lang"),
        "Help should contain language name"
    );
    assert!(stdout.contains("run"), "Help should list run command");
    assert!(stdout.contains("check"), "Help should list check command");
}

#[test]
fn test_cli_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("--version")
        .output()
        .expect("Failed to execute ifa binary");

    assert!(output.status.success(), "CLI version should succeed");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("ifa"), "Version should contain binary name");
}

#[test]
fn test_cli_check_and_run_valid_file() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_valid");
    let _ = fs::create_dir_all(&dir);
    let file = dir.join("hello.ifa");
    fs::write(&file, "ayanmo x = 2 + 3;\nIrosu.fo(x);\n").unwrap();

    let check_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("check")
        .arg(&file)
        .output()
        .expect("Failed to execute ifa check");
    assert!(
        check_out.status.success(),
        "ifa check should succeed: {}",
        String::from_utf8_lossy(&check_out.stderr)
    );

    let run_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&file)
        .output()
        .expect("Failed to execute ifa run");
    assert!(
        run_out.status.success(),
        "ifa run should succeed.\nSTDOUT: {}\nSTDERR: {}",
        String::from_utf8_lossy(&run_out.stdout),
        String::from_utf8_lossy(&run_out.stderr)
    );
    assert!(String::from_utf8_lossy(&run_out.stdout).contains('5'));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_fmt_succeeds_without_unstable_flag() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_fmt");
    let _ = fs::create_dir_all(&dir);
    let file = dir.join("fmt.ifa");
    fs::write(&file, "ayanmo x = 1;\n").unwrap();

    let without_flag = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("fmt")
        .arg("--check")
        .arg(&file)
        .output()
        .expect("Failed to execute ifa fmt");
    assert!(
        without_flag.status.success(),
        "ifa fmt --check should succeed without --unstable: {}",
        String::from_utf8_lossy(&without_flag.stderr)
    );

    let with_flag = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("fmt")
        .arg(&file)
        .arg("--unstable")
        .arg("--check")
        .output()
        .expect("Failed to execute ifa fmt --unstable --check");
    assert!(
        with_flag.status.success(),
        "ifa fmt --unstable --check should succeed: {}",
        String::from_utf8_lossy(&with_flag.stderr)
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_test_runner_checks_expect_comments() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_test");
    let _ = fs::create_dir_all(&dir);
    let good = dir.join("pass_test.ifa");
    fs::write(&good, "# expect: 42\nIrosu.fo(40 + 2);\n").unwrap();

    let pass_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("test")
        .arg(&good)
        .output()
        .expect("Failed to execute ifa test");
    assert!(
        pass_out.status.success(),
        "ifa test should pass when # expect: matches.\nSTDOUT: {}\nSTDERR: {}",
        String::from_utf8_lossy(&pass_out.stdout),
        String::from_utf8_lossy(&pass_out.stderr)
    );

    let bad = dir.join("fail_test.ifa");
    fs::write(&bad, "# expect: 999\nIrosu.fo(40 + 2);\n").unwrap();

    let fail_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("test")
        .arg(&bad)
        .output()
        .expect("Failed to execute ifa test");
    assert!(
        !fail_out.status.success(),
        "ifa test must fail when # expect: does not match"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_embedded_bytecode_compilation_and_execution() {
    let dir = std::env::temp_dir().join(format!("ifa_cli_integ_emb_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let src_file = dir.join("calc.ifa");
    let bin_file = dir.join("calc.bin");
    fs::write(
        &src_file,
        r#"
ese add(a, b) {
    pada a + b;
}
ayanmo x = 15;
ayanmo y = 27;
ayanmo res = add(x, y);
"#,
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("bytecode")
        .arg(&src_file)
        .arg("--target")
        .arg("embedded")
        .arg("-o")
        .arg(&bin_file)
        .output()
        .expect("Failed to execute ifa bytecode --target embedded");

    assert!(
        output.status.success(),
        "ifa bytecode should succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    assert!(bin_file.is_file(), "Binary file must exist");
    let bytes = fs::read(&bin_file).unwrap();
    assert!(!bytes.is_empty(), "Bytecode cannot be empty");

    // Execute the compiled IFAE bytecode container on the real embedded VM
    let mut vm = ifa_embedded::EmbeddedVm::<256, 64>::default();
    let code = vm
        .load_image(&bytes)
        .expect("Failed to parse IFAE embedded image");
    let exit = vm.start(code).expect("Embedded VM failed to run bytecode");
    assert!(matches!(exit, ifa_embedded::VmExit::Halted(_)));
    // Local res should be at index 2 with value 42
    assert_eq!(vm.get_local(2), Some(&ifa_embedded::EmbeddedValue::Int(42)));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_embedded_check_rejects_unsupported() {
    let dir = std::env::temp_dir().join(format!("ifa_cli_integ_emb_check_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    // Write an ifa.toml manifest so capability check is enabled
    fs::write(
        dir.join("ifa.toml"),
        "[package]\nname = \"emb_test\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    let src_file = dir.join("invalid.ifa");
    fs::write(
        &src_file,
        r#"
gbiyanju {
    ayanmo x = 1;
} gba (e) {
    ayanmo x = 0;
}
"#,
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("check")
        .arg(&src_file)
        .arg("--target")
        .arg("embedded")
        .output()
        .expect("Failed to execute ifa check");

    assert!(
        !output.status.success(),
        "ifa check --target embedded must reject try/catch"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("EmbeddedTier0") || stderr.contains("Try/catch"),
        "Diagnostic should mention embedded target restrictions: {}",
        stderr
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_embedded_ikin_flash_strings_and_mmio_end_to_end() {
    use ifa_embedded::targets::RawMmio;
    use ifa_embedded::targets::stm32::{
        GPIO_BSRR_OFFSET, GPIOA_BASE, STM32_DEFAULT_BAUD, STM32_MMIO_BASE, Stm32GpioPin,
        Stm32MmioBus, Stm32Serial,
    };
    use ifa_embedded::{EmbeddedConfig, EmbeddedVm, InputPin, VmExit};

    RawMmio::reset_sim_bus();

    let dir = std::env::temp_dir().join(format!("ifa_cli_integ_ikin_mmio_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);

    let src_file = dir.join("mcu_demo.ifa");
    let bin_file = dir.join("mcu_demo.bin");
    let bsrr_addr = GPIOA_BASE + GPIO_BSRR_OFFSET;
    fs::write(
        &src_file,
        format!(
            r#"
Irosu.fo("Booting STM32...");
Storage.write32({bsrr_addr}, 32);
ayanmo count = 0;
nigba (count < 3) {{
    count = count + 1;
}}
Irosu.fo(count);
Irosu.so("DONE");
"#
        ),
    )
    .unwrap();

    // 1. Without `write` capability granted in `ifa.toml`, Babalawo must reject `Storage.write32`
    fs::write(
        dir.join("ifa.toml"),
        "[package]\nname = \"mcu_demo\"\nversion = \"0.1.0\"\n\n[capabilities]\nstdio = true\n",
    )
    .unwrap();
    let denied = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("bytecode")
        .arg(&src_file)
        .arg("--target")
        .arg("embedded")
        .arg("-o")
        .arg(&bin_file)
        .output()
        .expect("Failed to execute ifa bytecode --target embedded");
    assert!(
        !denied.status.success(),
        "Storage.write32 must be rejected when write capability is undeclared"
    );

    // 2. Grant `stdio = true` and `write = ["*"]` and compile + execute end-to-end
    fs::write(
        dir.join("ifa.toml"),
        "[package]\nname = \"mcu_demo\"\nversion = \"0.1.0\"\n\n[capabilities]\nstdio = true\nwrite = [\"*\"]\n",
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("bytecode")
        .arg(&src_file)
        .arg("--target")
        .arg("embedded")
        .arg("-o")
        .arg(&bin_file)
        .output()
        .expect("Failed to execute ifa bytecode --target embedded");

    assert!(
        output.status.success(),
        "ifa bytecode --target embedded with strings + MMIO must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let bytes = fs::read(&bin_file).unwrap();
    assert_eq!(
        &bytes[0..4],
        b"IFAE",
        "Embedded binary must start with IFAE header"
    );

    let pin_pa5 = Stm32GpioPin::with_port(0, 5, true);
    assert!(!pin_pa5.is_high());

    let mut bus = Stm32MmioBus::new();
    let mut serial = Stm32Serial::new(STM32_DEFAULT_BAUD);
    let mut vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig {
        mmio_base: STM32_MMIO_BASE,
    });
    vm.attach_mmio(&mut bus);
    vm.attach_serial(&mut serial);

    let code = vm.load_image(&bytes).expect("IFAE image must parse");
    let exit = vm.start(code).expect("EmbeddedVm execution failed");
    assert!(matches!(exit, VmExit::Halted(_)));

    // Verify UART diagnostic output from Flash Ikin string table + runtime integer formatting
    assert_eq!(
        std::str::from_utf8(serial.tx_bytes()).unwrap(),
        "Booting STM32...\n3\nDONE"
    );

    // Verify `Stm32GpioPin` directly observes PA5 high via unified MMIO bus
    assert!(
        pin_pa5.is_high(),
        "PA5 must be driven high by Storage.write32"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_flash_rejects_unknown_mcu_and_xtensa_esp32() {
    let dir = std::env::temp_dir().join(format!("ifa_cli_integ_flash_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let src_file = dir.join("blink.ifa");
    fs::write(&src_file, "ayanmo x = 1;\n").unwrap();

    // 1. Unknown chip family must fail immediately
    let bad = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("flash")
        .arg(&src_file)
        .arg("--target")
        .arg("avr8")
        .output()
        .expect("Failed to execute ifa flash");
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("Unsupported flash target"));

    // 2. Classic Xtensa `esp32` must be honestly distinguished from RISC-V `esp32c3`
    let xtensa = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("flash")
        .arg(&src_file)
        .arg("--target")
        .arg("esp32")
        .output()
        .expect("Failed to execute ifa flash --target esp32");
    assert!(!xtensa.status.success());
    assert!(
        String::from_utf8_lossy(&xtensa.stderr).contains("esp32c3"),
        "Expected guidance to use --target esp32c3, got: {}",
        String::from_utf8_lossy(&xtensa.stderr)
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_debug_dap_breakpoint_and_variables() {
    use std::io::Write;
    use std::process::Stdio;

    let dir = std::env::temp_dir().join(format!("ifa_cli_integ_dap_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let src_file = dir.join("dap_prog.ifa");
    fs::write(
        &src_file,
        "ese calc(n) {\n    ayanmo res = n * 3;\n    pada res;\n}\nayanmo out = calc(7);\n",
    )
    .unwrap();

    let encode_dap = |val: &str| format!("Content-Length: {}\r\n\r\n{}", val.len(), val);
    let path_json = format!("{:?}", src_file.display().to_string());

    let mut session_input = String::new();
    session_input.push_str(&encode_dap(
        r#"{"seq":1,"type":"request","command":"initialize","arguments":{}}"#,
    ));
    session_input.push_str(&encode_dap(&format!(
        r#"{{"seq":2,"type":"request","command":"launch","arguments":{{"program":{}}}}}"#,
        path_json
    )));
    session_input.push_str(&encode_dap(&format!(
        r#"{{"seq":3,"type":"request","command":"setBreakpoints","arguments":{{"source":{{"path":{}}},"breakpoints":[{{"line":3}}]}}}}"#,
        path_json
    )));
    session_input.push_str(&encode_dap(
        r#"{"seq":4,"type":"request","command":"configurationDone","arguments":{}}"#,
    ));
    session_input.push_str(&encode_dap(
        r#"{"seq":5,"type":"request","command":"stackTrace","arguments":{"threadId":1}}"#,
    ));
    session_input.push_str(&encode_dap(
        r#"{"seq":6,"type":"request","command":"variables","arguments":{"variablesReference":2}}"#,
    ));
    session_input.push_str(&encode_dap(
        r#"{"seq":7,"type":"request","command":"continue","arguments":{"threadId":1}}"#,
    ));
    session_input.push_str(&encode_dap(
        r#"{"seq":8,"type":"request","command":"disconnect","arguments":{}}"#,
    ));

    let mut child = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("debug")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Failed to spawn ifa debug");

    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(session_input.as_bytes())
        .unwrap();

    let output = child
        .wait_with_output()
        .expect("Failed waiting on ifa debug");
    assert!(
        output.status.success(),
        "ifa debug exited with error: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(r#""reason":"breakpoint""#),
        "Expected breakpoint stop event in DAP stdout: {}",
        stdout
    );
    assert!(
        stdout.contains(r#""name":"calc""#) && stdout.contains(r#""line":3"#),
        "Expected real frame name and line 3 in stackTrace: {}",
        stdout
    );
    assert!(
        stdout.contains(r#""name":"res""#) && stdout.contains(r#""value":"21""#),
        "Expected local variable res=21 in variables response: {}",
        stdout
    );
    assert!(
        stdout.contains(r#""event":"terminated""#),
        "Expected terminated event after continue: {}",
        stdout
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_sandbox_wasm_fails_closed() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_wasm_fail_closed");
    let _ = fs::create_dir_all(&dir);
    let file = dir.join("hello.ifa");
    fs::write(&file, "Irosu.fo(\"should not run\");\n").unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&file)
        .arg("--sandbox")
        .arg("wasm")
        .output()
        .expect("Failed to execute ifa run --sandbox wasm");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if out.status.success() {
        // Headless guest artifact is embedded: verify denied capabilities still fail closed inside OmniBox.
        let denied_file = dir.join("denied.ifa");
        fs::write(&denied_file, "Odi.ka(\"secret.txt\");\n").unwrap();
        let denied_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
            .arg("run")
            .arg(&denied_file)
            .arg("--sandbox")
            .arg("wasm")
            .output()
            .expect("Failed to execute denied ifa run --sandbox wasm");
        assert!(
            !denied_out.status.success(),
            "denied Odi.ka inside --sandbox wasm must fail closed"
        );
    } else {
        assert!(
            !stdout.contains("should not run"),
            "untrusted code must not execute when wasm sandbox fails closed"
        );
        assert!(
            stderr.contains("Refusing to run untrusted code on the host VM")
                || stdout.contains("Refusing to run untrusted code on the host VM"),
            "expected fail-closed message, got stdout={stdout} stderr={stderr}"
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_fuel_and_witness_replay() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_fuel_witness");
    let _ = fs::create_dir_all(&dir);

    // 1. --fuel halts infinite loop
    let loop_file = dir.join("loop.ifa");
    fs::write(&loop_file, "nigba (otito) {\n ayanmo x = 1;\n}\n").unwrap();
    let fuel_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&loop_file)
        .arg("--fuel")
        .arg("50")
        .output()
        .expect("Failed to execute ifa run --fuel");
    assert!(
        !fuel_out.status.success(),
        "--fuel 50 must halt infinite loop"
    );
    let fuel_stdout = String::from_utf8_lossy(&fuel_out.stdout);
    assert!(
        fuel_stdout.contains("fuel exhausted"),
        "expected FuelExhausted message, got: {fuel_stdout}"
    );

    // 2. --witness + --replay
    let rng_file = dir.join("rng.ifa");
    let witness_file = dir.join("run.witness.json");
    fs::write(
        &rng_file,
        "ayanmo r = Owonrin.yan_laarin(1, 100000);\npada r;\n",
    )
    .unwrap();

    let rec_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&rng_file)
        .arg("--witness")
        .arg(&witness_file)
        .output()
        .expect("Failed to execute ifa run --witness");
    assert!(
        rec_out.status.success(),
        "ifa run --witness failed: {}",
        String::from_utf8_lossy(&rec_out.stderr)
    );
    assert!(witness_file.exists(), "witness JSON file should be created");

    let rep_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&rng_file)
        .arg("--replay")
        .arg(&witness_file)
        .output()
        .expect("Failed to execute ifa run --replay");
    assert!(
        rep_out.status.success(),
        "ifa run --replay failed:\nSTDOUT:\n{}\nSTDERR:\n{}",
        String::from_utf8_lossy(&rep_out.stdout),
        String::from_utf8_lossy(&rep_out.stderr)
    );

    let rec_stdout = String::from_utf8_lossy(&rec_out.stdout);
    let rep_stdout = String::from_utf8_lossy(&rep_out.stdout);
    assert_eq!(
        rec_stdout, rep_stdout,
        "replayed output must match recorded run"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_signed_witness_and_runb_replay() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_signed_witness");
    let _ = fs::create_dir_all(&dir);
    let src = dir.join("signed.ifa");
    let ifab = dir.join("signed.ifab");
    let witness_file = dir.join("signed.witness.json");
    fs::write(&src, "ayanmo r = Owonrin.yan_laarin(1, 50000);\npada r;\n").unwrap();

    // 1. Compile to .ifab
    let bc_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("bytecode")
        .arg(&src)
        .arg("-o")
        .arg(&ifab)
        .output()
        .expect("ifa bytecode failed");
    assert!(bc_out.status.success(), "ifa bytecode failed");

    // 2. Record signed witness via `ifa runb --witness --sign-witness`
    let rec_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("runb")
        .arg(&ifab)
        .arg("--witness")
        .arg(&witness_file)
        .arg("--sign-witness")
        .output()
        .expect("ifa runb --witness --sign-witness failed");
    assert!(
        rec_out.status.success(),
        "runb --witness --sign-witness failed: {}",
        String::from_utf8_lossy(&rec_out.stderr)
    );

    let json_raw = fs::read_to_string(&witness_file).unwrap();
    assert!(
        json_raw.contains("\"signature\": ["),
        "expected Ed25519 signature"
    );

    // 3. Replay via `ifa runb --replay`
    let rep_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("runb")
        .arg(&ifab)
        .arg("--replay")
        .arg(&witness_file)
        .output()
        .expect("ifa runb --replay failed");
    assert!(
        rep_out.status.success(),
        "runb --replay failed: {}",
        String::from_utf8_lossy(&rep_out.stderr)
    );

    // 4. Tamper with chain_head and verify Ed25519 verification rejects it
    let mut tampered: serde_json::Value = serde_json::from_str(&json_raw).unwrap();
    tampered["chain_head"][0] =
        serde_json::json!(tampered["chain_head"][0].as_u64().unwrap() ^ 0xFF);
    let tampered_file = dir.join("tampered.witness.json");
    fs::write(
        &tampered_file,
        serde_json::to_string_pretty(&tampered).unwrap(),
    )
    .unwrap();

    let bad_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("runb")
        .arg(&ifab)
        .arg("--replay")
        .arg(&tampered_file)
        .output()
        .expect("ifa runb --replay tampered failed");
    assert!(
        !bad_out.status.success(),
        "tampered witness signature must fail verification"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_check_effects_and_standalone_verify() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_effects_verify");
    let _ = fs::create_dir_all(&dir);
    let file = dir.join("script.ifa");
    fs::write(&file, "Irosu.fo(\"hello effects\");\n").unwrap();

    let effects_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("check")
        .arg(&file)
        .arg("--effects")
        .output()
        .expect("ifa check --effects failed");
    assert!(
        effects_out.status.success(),
        "ifa check --effects failed: {}",
        String::from_utf8_lossy(&effects_out.stderr)
    );
    let eff_stdout = String::from_utf8_lossy(&effects_out.stdout);
    assert!(
        eff_stdout.contains("Inferred effects/capabilities:") && eff_stdout.contains("stdio"),
        "expected stdio in --effects output, got:\n{eff_stdout}"
    );

    let witness_file = dir.join("out.witness.json");
    let run_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&file)
        .arg("--witness")
        .arg(&witness_file)
        .arg("--sign-witness")
        .output()
        .expect("ifa run --witness --sign-witness failed");
    assert!(run_out.status.success());

    let raw = fs::read_to_string(&witness_file).unwrap();
    let wf: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(wf["algorithm"], serde_json::json!("ed25519"));

    let verify_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("verify")
        .arg(&witness_file)
        .arg(&file)
        .output()
        .expect("ifa verify failed");
    assert!(
        verify_out.status.success(),
        "ifa verify failed: {}",
        String::from_utf8_lossy(&verify_out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&verify_out.stdout).contains("Verified witness"),
        "expected Verified witness banner"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_native_vs_wasm_sandbox_differential_witness() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_diff_wasm_witness");
    let _ = fs::create_dir_all(&dir);
    let file = dir.join("program.ifa");
    fs::write(
        &file,
        "ayanmo x = 6 * 7;\nIrosu.fo(\"diff:\");\nIrosu.fo(x);\n",
    )
    .unwrap();

    let native_witness = dir.join("native.witness.json");
    let wasm_witness = dir.join("wasm.witness.json");

    let native_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&file)
        .arg("--witness")
        .arg(&native_witness)
        .output()
        .expect("ifa run --witness failed");
    assert!(
        native_out.status.success(),
        "native run failed: {}",
        String::from_utf8_lossy(&native_out.stderr)
    );

    let wasm_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&file)
        .arg("--sandbox")
        .arg("wasm")
        .arg("--witness")
        .arg(&wasm_witness)
        .output()
        .expect("ifa run --sandbox wasm --witness failed");
    assert!(
        wasm_out.status.success(),
        "wasm sandbox run failed: {}",
        String::from_utf8_lossy(&wasm_out.stderr)
    );

    let native_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&native_witness).unwrap()).unwrap();
    let wasm_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&wasm_witness).unwrap()).unwrap();

    assert_eq!(
        native_json["chain_head"], wasm_json["chain_head"],
        "native and OmniBox wasm sandbox must produce identical WitnessLog chain_head"
    );

    let native_bytes: Vec<u8> =
        serde_json::from_value(native_json["events_bincode"].clone()).unwrap();
    let wasm_bytes: Vec<u8> = serde_json::from_value(wasm_json["events_bincode"].clone()).unwrap();
    let native_events = ifa_vm::witness::WitnessLog::decode_events(&native_bytes).unwrap();
    let wasm_events = ifa_vm::witness::WitnessLog::decode_events(&wasm_bytes).unwrap();
    assert_eq!(native_events.len(), wasm_events.len());
    for (n, w) in native_events.iter().zip(wasm_events.iter()) {
        assert_eq!(n.domain_id, w.domain_id);
        assert_eq!(n.method, w.method);
        assert_eq!(n.args_digest, w.args_digest);
        assert_eq!(
            bincode::serialize(&n.result).unwrap(),
            bincode::serialize(&w.result).unwrap()
        );
    }

    // Second OmniBox run must yield the exact same chain_head.
    let wasm_witness_2 = dir.join("wasm2.witness.json");
    let wasm_out_2 = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&file)
        .arg("--sandbox")
        .arg("wasm")
        .arg("--witness")
        .arg(&wasm_witness_2)
        .output()
        .expect("second ifa run --sandbox wasm --witness failed");
    assert!(wasm_out_2.status.success());
    let wasm_json_2: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&wasm_witness_2).unwrap()).unwrap();
    assert_eq!(
        wasm_json["chain_head"], wasm_json_2["chain_head"],
        "repeated OmniBox wasm runs must produce identical WitnessLog chain_head"
    );

    let replay_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&file)
        .arg("--sandbox")
        .arg("wasm")
        .arg("--replay")
        .arg(&wasm_witness)
        .output()
        .expect("ifa run --sandbox wasm --replay failed");
    assert!(
        replay_out.status.success(),
        "wasm sandbox replay failed: {}",
        String::from_utf8_lossy(&replay_out.stderr)
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_run_resolves_entry_relative_imports_from_other_cwd() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_entry_rel_imports");
    let other_cwd = std::env::temp_dir().join("ifa_cli_integ_other_cwd");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&other_cwd);
    fs::create_dir_all(dir.join("pkg")).unwrap();
    fs::create_dir_all(&other_cwd).unwrap();

    fs::write(
        dir.join("pkg/mod.ifa"),
        "gbangba ese answer() { pada 42; }\n",
    )
    .unwrap();
    let entry = dir.join("main.ifa");
    fs::write(&entry, "iba pkg;\nIrosu.fo(pkg.answer());\n").unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .current_dir(&other_cwd)
        .arg("run")
        .arg(&entry)
        .output()
        .expect("Failed to execute ifa run from different cwd");

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "ifa run failed from other cwd: stdout={stdout} stderr={stderr}"
    );
    assert!(
        stdout.contains("42"),
        "expected 42 in stdout, got: {stdout}"
    );

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&other_cwd);
}

#[test]
fn test_cli_run_enforces_ifa_toml_capability_ceiling() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_manifest_ceiling");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    fs::write(
        dir.join("ifa.toml"),
        "[package]\nname = \"capped\"\nversion = \"0.1.0\"\n\n[capabilities]\nstdio = true\nread = []\n",
    )
    .unwrap();
    let secret = dir.join("secret.txt");
    fs::write(&secret, "top-secret").unwrap();
    let entry = dir.join("main.ifa");
    let secret_str = secret.to_string_lossy().replace('\\', "/");
    fs::write(&entry, format!("Irosu.fo(Odi.ka(\"{secret_str}\"));\n")).unwrap();

    // Even with --allow-all, ifa.toml read=[] must cap authority and deny Odi.ka.
    let out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&entry)
        .arg("--allow-all")
        .output()
        .expect("Failed to execute ifa run with ifa.toml ceiling");

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "expected ifa.toml ceiling to deny Odi.ka even with --allow-all: stdout={stdout} stderr={stderr}"
    );
    assert!(
        !stdout.contains("top-secret"),
        "secret file contents must not leak: {stdout}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_check_rejects_error_in_imported_module() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_multifile_baba");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // Imported module has an undeclared variable error; entry file itself is clean.
    fs::write(
        dir.join("helper.ifa"),
        "gbangba ese bad() { pada missing_var; }\n",
    )
    .unwrap();
    let entry = dir.join("main.ifa");
    fs::write(&entry, "iba helper;\nIrosu.fo(1);\n").unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("check")
        .arg(&entry)
        .output()
        .expect("Failed to execute ifa check");

    assert!(
        !out.status.success(),
        "ifa check must reject Babalawo error inside imported module"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_runb_rejects_stale_source_hash() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_runb_source_hash");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let src = dir.join("prog.ifa");
    let bin = dir.join("prog.ifab");
    fs::write(&src, "Irosu.fo(100);\n").unwrap();

    let comp = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("bytecode")
        .arg(&src)
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("Failed to compile bytecode");
    assert!(comp.status.success());

    // Modify source after compilation; `ifa runb` must reject the stale .ifab.
    fs::write(&src, "Irosu.fo(200);\n").unwrap();
    let runb = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("runb")
        .arg(&bin)
        .output()
        .expect("Failed to run ifa runb");
    let stderr = String::from_utf8_lossy(&runb.stderr);
    assert!(
        !runb.status.success(),
        "ifa runb must reject stale bytecode when source hash changed"
    );
    assert!(
        stderr.contains("source_hash mismatch"),
        "expected source_hash mismatch error, got: {stderr}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_pack_standalone_governed_executable() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_pack");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let src = dir.join("app.ifa");
    let packed = dir.join(if cfg!(windows) {
        "app_packed.exe"
    } else {
        "app_packed"
    });
    fs::write(&src, "Irosu.fo(\"packed-ok\");\n").unwrap();

    let pack_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("pack")
        .arg(&src)
        .arg("-o")
        .arg(&packed)
        .arg("--fuel")
        .arg("10000")
        .output()
        .expect("Failed to execute ifa pack");
    assert!(
        pack_out.status.success(),
        "ifa pack failed: {}",
        String::from_utf8_lossy(&pack_out.stderr)
    );

    let run_out = Command::new(&packed)
        .output()
        .expect("Failed to execute packed binary");
    let stdout = String::from_utf8_lossy(&run_out.stdout);
    assert!(
        run_out.status.success(),
        "packed binary failed: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );
    assert!(stdout.contains("packed-ok"), "unexpected stdout: {stdout}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_pack_signed_manifest_verifies_and_rejects_tamper() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_pack_signed");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let src = dir.join("app.ifa");
    let packed = dir.join(if cfg!(windows) {
        "app_signed.exe"
    } else {
        "app_signed"
    });
    fs::write(&src, "Irosu.fo(\"packed-signed\");\n").unwrap();

    let pack_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("pack")
        .arg(&src)
        .arg("-o")
        .arg(&packed)
        .arg("--sign")
        .output()
        .expect("Failed to execute ifa pack --sign");
    assert!(
        pack_out.status.success(),
        "ifa pack --sign failed: {}",
        String::from_utf8_lossy(&pack_out.stderr)
    );

    let run_out = Command::new(&packed)
        .output()
        .expect("Failed to execute signed packed binary");
    assert!(
        run_out.status.success(),
        "signed packed binary failed: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );
    assert!(String::from_utf8_lossy(&run_out.stdout).contains("packed-signed"));

    // Tamper with the last byte of the signature inside the manifest (just before the 16-byte trailer).
    let mut bytes = fs::read(&packed).unwrap();
    let sig_byte_idx = bytes.len() - 17;
    bytes[sig_byte_idx] ^= 0xFF;
    fs::write(&packed, &bytes).unwrap();

    let tampered_out = Command::new(&packed)
        .output()
        .expect("Failed to execute tampered packed binary");
    assert!(
        !tampered_out.status.success(),
        "tampered signed packed binary must fail closed"
    );
    let err_text = String::from_utf8_lossy(&tampered_out.stderr);
    assert!(
        err_text.contains("signature verification failed") || err_text.contains("IFAPACK"),
        "expected signature failure diagnostic, got: {err_text}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_pack_verify_enforces_external_trust_root() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_pack_trust_root");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let src = dir.join("app.ifa");
    fs::write(&src, "Irosu.fo(\"trusted-ok\");\n").unwrap();

    let signed = dir.join(if cfg!(windows) {
        "signed.exe"
    } else {
        "signed"
    });
    let unsigned = dir.join(if cfg!(windows) {
        "unsigned.exe"
    } else {
        "unsigned"
    });
    let pub_key = dir.join("publisher.pub");
    let wrong_key = dir.join("wrong.pub");
    fs::write(&wrong_key, [0x42u8; 32]).unwrap();

    let pack_signed = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["pack"])
        .arg(&src)
        .args(["--sign", "--emit-pub"])
        .arg(&pub_key)
        .arg("-o")
        .arg(&signed)
        .output()
        .expect("Failed to execute ifa pack --sign --emit-pub");
    assert!(
        pack_signed.status.success(),
        "ifa pack failed: {}",
        String::from_utf8_lossy(&pack_signed.stderr)
    );

    let pack_unsigned = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["pack"])
        .arg(&src)
        .arg("-o")
        .arg(&unsigned)
        .output()
        .expect("Failed to execute unsigned ifa pack");
    assert!(pack_unsigned.status.success());

    // 1. Matching trust key passes pack-verify and runtime IFA_PACK_TRUST_KEY.
    let verify_ok = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("pack-verify")
        .arg(&signed)
        .arg("--trust-key")
        .arg(&pub_key)
        .output()
        .expect("Failed to execute ifa pack-verify");
    assert!(
        verify_ok.status.success(),
        "pack-verify with matching key failed: {}",
        String::from_utf8_lossy(&verify_ok.stderr)
    );

    let run_trusted = Command::new(&signed)
        .env("IFA_PACK_TRUST_KEY", &pub_key)
        .output()
        .expect("Failed to execute signed binary with IFA_PACK_TRUST_KEY");
    assert!(
        run_trusted.status.success(),
        "running with matching IFA_PACK_TRUST_KEY failed: {}",
        String::from_utf8_lossy(&run_trusted.stderr)
    );

    // 2. Wrong trust key fails both pack-verify and runtime execution.
    let verify_wrong = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("pack-verify")
        .arg(&signed)
        .arg("--trust-key")
        .arg(&wrong_key)
        .output()
        .expect("Failed to execute pack-verify with wrong key");
    assert!(!verify_wrong.status.success(), "wrong key must fail verify");

    let run_wrong = Command::new(&signed)
        .env("IFA_PACK_TRUST_KEY", &wrong_key)
        .output()
        .expect("Failed to execute signed binary with wrong key");
    assert!(
        !run_wrong.status.success(),
        "wrong IFA_PACK_TRUST_KEY must reject execution"
    );

    // 3. Unsigned bundle must fail when a trust root is enforced.
    let verify_unsigned = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("pack-verify")
        .arg(&unsigned)
        .arg("--trust-key")
        .arg(&pub_key)
        .output()
        .expect("Failed to execute pack-verify on unsigned");
    assert!(
        !verify_unsigned.status.success(),
        "unsigned bundle must fail pack-verify"
    );

    let run_unsigned = Command::new(&unsigned)
        .env("IFA_PACK_TRUST_KEY", &pub_key)
        .output()
        .expect("Failed to execute unsigned binary with IFA_PACK_TRUST_KEY");
    assert!(
        !run_unsigned.status.success(),
        "unsigned bundle must fail when IFA_PACK_TRUST_KEY is set"
    );

    let _ = fs::remove_dir_all(&dir);
}
