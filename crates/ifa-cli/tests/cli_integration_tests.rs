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
Odi.write32({bsrr_addr}, 32);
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
    let fuel_stderr = String::from_utf8_lossy(&fuel_out.stderr);
    assert!(
        fuel_stderr.contains("fuel exhausted"),
        "expected FuelExhausted message on stderr, got: {fuel_stderr}"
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
fn test_cli_disasm_prints_opcodes() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_disasm");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let src = dir.join("sample.ifa");
    fs::write(&src, "ayanmo x = 1 + 2;\nIrosu.fo(x);\n").unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("disasm")
        .arg(&src)
        .output()
        .expect("Failed to execute ifa disasm");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "ifa disasm failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("PushInt 3"), "missing PushInt 3: {stdout}");
    assert!(
        stdout.contains("CallOduFast"),
        "missing CallOduFast: {stdout}"
    );
    assert!(
        stdout.contains("6 instructions"),
        "missing summary: {stdout}"
    );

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

#[test]
fn test_cli_pack_selects_core_vs_full_runner_stub() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_pack_stub_select");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let ifa_copy = dir.join(if cfg!(windows) { "ifa.exe" } else { "ifa" });
    let core_stub = dir.join(if cfg!(windows) {
        "ifa-runner-core.exe"
    } else {
        "ifa-runner-core"
    });
    let full_stub = dir.join(if cfg!(windows) {
        "ifa-runner-full.exe"
    } else {
        "ifa-runner-full"
    });

    let bin_bytes = fs::read(env!("CARGO_BIN_EXE_ifa")).unwrap();
    fs::write(&ifa_copy, &bin_bytes).unwrap();
    fs::write(&core_stub, &bin_bytes).unwrap();
    // Give full_stub a distinct length (> PackManifest trailer) so packed output size proves which stub was chosen.
    let mut full_bytes = bin_bytes.clone();
    full_bytes.extend(std::iter::repeat_n(b'P', 4096));
    fs::write(&full_stub, &full_bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&ifa_copy, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&core_stub, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&full_stub, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let core_src = dir.join("core_app.ifa");
    fs::write(&core_src, "Irosu.fo(\"core-stub\");\n").unwrap();
    let core_out = dir.join(if cfg!(windows) {
        "core_app.exe"
    } else {
        "core_app"
    });
    let pack_core = Command::new(&ifa_copy)
        .args(["pack"])
        .arg(&core_src)
        .arg("-o")
        .arg(&core_out)
        .output()
        .expect("ifa pack core_app failed");
    assert!(
        pack_core.status.success(),
        "pack core failed: {}",
        String::from_utf8_lossy(&pack_core.stderr)
    );

    let full_src = dir.join("full_app.ifa");
    fs::write(&full_src, "Otura.gba(\"https://example.com\");\n").unwrap();
    let full_out = dir.join(if cfg!(windows) {
        "full_app.exe"
    } else {
        "full_app"
    });
    let pack_full = Command::new(&ifa_copy)
        .args(["pack"])
        .arg(&full_src)
        .args(["--allow-net", "example.com"])
        .arg("-o")
        .arg(&full_out)
        .output()
        .expect("ifa pack full_app failed");
    assert!(
        pack_full.status.success(),
        "pack full failed: {}",
        String::from_utf8_lossy(&pack_full.stderr)
    );

    let core_len = fs::metadata(&core_out).unwrap().len();
    let full_len = fs::metadata(&full_out).unwrap().len();
    assert!(
        full_len >= full_bytes.len() as u64 && core_len < full_bytes.len() as u64,
        "expected core_out ({core_len}) to use core_stub and full_out ({full_len}) to use full_stub ({})",
        full_bytes.len()
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_run_forwards_script_args_and_keeps_stdout_pipe_clean() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_script_args");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let src = dir.join("echo_args.ifa");
    fs::write(
        &src,
        "ayanmo args = Ogbe.args();\nIrosu.fo(args[0] + \"|\" + args[1]);\n",
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg(&src)
        .args(["alpha", "--my-flag"])
        .output()
        .expect("Failed to run ifa script.ifa");
    assert!(
        out.status.success(),
        "ifa script.ifa failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(stdout.trim(), "alpha|--my-flag");
    assert!(
        stderr.contains("Ifa-Lang Interpreter"),
        "expected banner on stderr, got: {stderr}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_run_allow_exec_grants_specific_program() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_allow_exec");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let prog = env!("CARGO_BIN_EXE_ifa").replace('\\', "/");
    let args_literal = "[\"--version\"]";
    let src = dir.join("exec_test.ifa");
    fs::write(
        &src,
        format!("ayanmo r = Ogunda.sise(\"{prog}\", {args_literal});\nIrosu.fo(r[\"stdout\"]);\n"),
    )
    .unwrap();

    let denied = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&src)
        .output()
        .expect("Failed to run without --allow-exec");
    assert!(
        !denied.status.success(),
        "Ogunda.sise must fail without --allow-exec"
    );

    let allowed = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&src)
        .args(["--allow-exec", &prog])
        .output()
        .expect("Failed to run with --allow-exec");
    assert!(
        allowed.status.success(),
        "Ogunda.sise failed with --allow-exec {prog}: {}",
        String::from_utf8_lossy(&allowed.stderr)
    );
    assert!(String::from_utf8_lossy(&allowed.stdout).contains("ifa"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_pack_inspect_and_runtime_stub() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_pack_inspect");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let src = dir.join("app.ifa");
    let packed = dir.join(if cfg!(windows) {
        "app_inspect.exe"
    } else {
        "app_inspect"
    });
    fs::write(&src, "Irosu.fo(\"SHOULD_NOT_RUN_ON_INSPECT\");\n").unwrap();

    let ifa_bin = std::path::PathBuf::from(env!("CARGO_BIN_EXE_ifa"));
    let pack_out = Command::new(&ifa_bin)
        .arg("pack")
        .arg(&src)
        .arg("-o")
        .arg(&packed)
        .arg("--allow-net")
        .arg("api.example.com")
        .arg("--fuel")
        .arg("42000")
        .arg("--runtime")
        .arg(&ifa_bin)
        .output()
        .expect("Failed to execute ifa pack --runtime");
    assert!(
        pack_out.status.success(),
        "ifa pack --runtime failed: {}",
        String::from_utf8_lossy(&pack_out.stderr)
    );

    // 1. `ifa pack-verify <file>` without --trust-key inspects manifest details.
    let inspect_cli = Command::new(&ifa_bin)
        .arg("pack-verify")
        .arg(&packed)
        .output()
        .expect("Failed to execute ifa pack-verify inspect");
    assert!(
        inspect_cli.status.success(),
        "pack-verify inspect failed: {}",
        String::from_utf8_lossy(&inspect_cli.stderr)
    );
    let cli_stdout = String::from_utf8_lossy(&inspect_cli.stdout);
    assert!(
        cli_stdout.contains("api.example.com"),
        "missing granted domain in:\n{cli_stdout}"
    );
    assert!(
        cli_stdout.contains("Some(42000)"),
        "missing fuel budget in:\n{cli_stdout}"
    );
    assert!(
        cli_stdout.contains("UNSIGNED"),
        "missing signature status in:\n{cli_stdout}"
    );

    // 2. `IFA_PACK_INSPECT=1` self-inspects without executing the bundled program.
    let self_inspect = Command::new(&packed)
        .env("IFA_PACK_INSPECT", "1")
        .output()
        .expect("Failed to execute packed binary with IFA_PACK_INSPECT=1");
    assert!(self_inspect.status.success());
    let self_stdout = String::from_utf8_lossy(&self_inspect.stdout);
    assert!(self_stdout.contains("api.example.com"));
    assert!(
        !self_stdout.contains("SHOULD_NOT_RUN_ON_INSPECT"),
        "IFA_PACK_INSPECT=1 must exit before executing bytecode"
    );

    // 3. Re-packing onto an already-packed binary must be rejected.
    let repack_bad = Command::new(&ifa_bin)
        .arg("pack")
        .arg(&src)
        .arg("-o")
        .arg(dir.join("bad.exe"))
        .arg("--runtime")
        .arg(&packed)
        .output()
        .expect("Failed to run repack check");
    assert!(
        !repack_bad.status.success(),
        "packing onto an already-packed runtime stub must fail"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_build_std_bridge_executes_registered_odu_methods() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_build_bridge");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let src = dir.join("bridge_app.ifa");
    let out_bin = dir.join(if cfg!(windows) {
        "bridge_app.exe"
    } else {
        "bridge_app"
    });
    fs::write(
        &src,
        r#"
        ayanmo q = Obara.big_div("100", "3");
        ayanmo h = Irete.sha256("abc");
        Irosu.fo(q);
        Irosu.fo(h);
        Irosu.fo_asise("stderr-bridge-ok");
        "#,
    )
    .unwrap();

    let build_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("build")
        .arg(&src)
        .arg("-o")
        .arg(&out_bin)
        .arg("--offline")
        .output()
        .expect("Failed to execute ifa build");
    assert!(
        build_out.status.success(),
        "ifa build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build_out.stdout),
        String::from_utf8_lossy(&build_out.stderr)
    );

    let run_out = Command::new(&out_bin)
        .output()
        .expect("Failed to run built native binary");
    assert!(
        run_out.status.success(),
        "native binary failed: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&run_out.stdout);
    let stderr = String::from_utf8_lossy(&run_out.stderr);
    assert!(
        stdout.contains("33"),
        "expected BigInt quotient 33 in stdout:\n{stdout}"
    );
    assert!(
        stdout.contains("[Int(186), Int(120), Int(22), Int(191)"),
        "expected real SHA-256 byte list of 'abc' (0xba, 0x78, 0x16, 0xbf, ...) in stdout:\n{stdout}"
    );
    assert!(
        stderr.contains("stderr-bridge-ok"),
        "expected stderr output in:\n{stderr}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_ase_cert_chain_mint_delegate_pack_and_verify() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_ase_cert_chain");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let root_priv = dir.join("root.pk8");
    let root_pub = dir.join("root.pub");
    let inter_priv = dir.join("inter.pk8");
    let inter_pub = dir.join("inter.pub");
    let app_priv = dir.join("app.pk8");
    let app_pub = dir.join("app.pub");

    for (priv_p, pub_p) in [
        (&root_priv, &root_pub),
        (&inter_priv, &inter_pub),
        (&app_priv, &app_pub),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_ifa"))
            .args(["cert", "keygen", "--out-priv"])
            .arg(priv_p)
            .arg("--out-pub")
            .arg(pub_p)
            .output()
            .expect("ifa cert keygen failed");
        assert!(
            out.status.success(),
            "cert keygen failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let root_chain = dir.join("root_chain.json");
    let mint = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["cert", "mint", "--issuer-key"])
        .arg(&root_priv)
        .arg("--subject-pub")
        .arg(&inter_pub)
        .arg("--out")
        .arg(&root_chain)
        .args([
            "--allow-net",
            "api.example.com",
            "--allow-time",
            "--deny-odu",
            "ogunda",
            "--fuel",
            "50000",
            "--ttl-secs",
            "3600",
        ])
        .output()
        .expect("ifa cert mint failed");
    assert!(
        mint.status.success(),
        "cert mint failed: {}",
        String::from_utf8_lossy(&mint.stderr)
    );

    let full_chain = dir.join("full_chain.json");
    let delegate = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["cert", "delegate", "--parent-chain"])
        .arg(&root_chain)
        .arg("--issuer-key")
        .arg(&inter_priv)
        .arg("--subject-pub")
        .arg(&app_pub)
        .arg("--out")
        .arg(&full_chain)
        .args(["--fuel", "10000", "--ttl-secs", "600"])
        .output()
        .expect("ifa cert delegate failed");
    assert!(
        delegate.status.success(),
        "cert delegate failed: {}",
        String::from_utf8_lossy(&delegate.stderr)
    );

    // Escalation must be rejected at delegation time (fuel > parent, extra capability).
    let bad_chain = dir.join("bad_chain.json");
    let escalated = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["cert", "delegate", "--parent-chain"])
        .arg(&root_chain)
        .arg("--issuer-key")
        .arg(&inter_priv)
        .arg("--subject-pub")
        .arg(&app_pub)
        .arg("--out")
        .arg(&bad_chain)
        .args(["--allow-exec", "ifa", "--fuel", "10000"])
        .output()
        .expect("ifa cert delegate escalation test failed");
    assert!(
        !escalated.status.success(),
        "escalated Àṣẹ delegation must fail"
    );

    let verify_chain = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["cert", "verify"])
        .arg(&full_chain)
        .arg("--trust-key")
        .arg(&root_pub)
        .output()
        .expect("ifa cert verify failed");
    assert!(
        verify_chain.status.success(),
        "cert verify failed: {}",
        String::from_utf8_lossy(&verify_chain.stderr)
    );

    let src = dir.join("ase_app.ifa");
    fs::write(&src, "Irosu.fo(\"ase-ok\");\n").unwrap();
    let packed_exe = dir.join(if cfg!(windows) {
        "ase_app.exe"
    } else {
        "ase_app"
    });

    // Packing with fuel exceeding leaf cert must fail.
    let over_fuel = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["pack"])
        .arg(&src)
        .arg("--cert-chain")
        .arg(&full_chain)
        .arg("--sign-key")
        .arg(&app_priv)
        .args(["--fuel", "20000"])
        .arg("-o")
        .arg(&packed_exe)
        .output()
        .expect("ifa pack over-fuel failed");
    assert!(
        !over_fuel.status.success(),
        "packing with fuel > leaf cert fuel_slice must fail"
    );

    // Valid pack within leaf cert bounds.
    let pack = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["pack"])
        .arg(&src)
        .arg("--cert-chain")
        .arg(&full_chain)
        .arg("--sign-key")
        .arg(&app_priv)
        .args(["--fuel", "5000"])
        .arg("-o")
        .arg(&packed_exe)
        .output()
        .expect("ifa pack with cert_chain failed");
    assert!(
        pack.status.success(),
        "pack with cert_chain failed: {}",
        String::from_utf8_lossy(&pack.stderr)
    );

    let verify_ok = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["pack-verify"])
        .arg(&packed_exe)
        .arg("--trust-key")
        .arg(&root_pub)
        .output()
        .expect("ifa pack-verify failed");
    assert!(
        verify_ok.status.success(),
        "pack-verify with root trust key failed: {}",
        String::from_utf8_lossy(&verify_ok.stderr)
    );
    let verify_stdout = String::from_utf8_lossy(&verify_ok.stdout);
    assert!(verify_stdout.contains("2 cert(s)"));

    let verify_wrong_root = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["pack-verify"])
        .arg(&packed_exe)
        .arg("--trust-key")
        .arg(&app_pub)
        .output()
        .expect("ifa pack-verify wrong root failed");
    assert!(
        !verify_wrong_root.status.success(),
        "pack-verify with non-root key must fail"
    );

    let witness_path = dir.join("ase_witness.json");
    let run_ok = Command::new(&packed_exe)
        .env("IFA_PACK_TRUST_KEY", &root_pub)
        .env("IFA_PACK_WITNESS", &witness_path)
        .output()
        .expect("running Àṣẹ packed executable failed");
    assert!(
        run_ok.status.success(),
        "running Àṣẹ packed executable failed: {}",
        String::from_utf8_lossy(&run_ok.stderr)
    );
    assert!(String::from_utf8_lossy(&run_ok.stdout).contains("ase-ok"));

    let witness_raw = fs::read_to_string(&witness_path).expect("witness file should be written");
    let mut witness_json: serde_json::Value =
        serde_json::from_str(&witness_raw).expect("witness JSON should parse");
    assert!(
        witness_json
            .get("cert_chain_hash")
            .and_then(|v| v.as_array())
            .is_some_and(|a| a.len() == 32),
        "witness file must record 32-byte cert_chain_hash: {witness_raw}"
    );

    let replay_ok = Command::new(&packed_exe)
        .env("IFA_PACK_TRUST_KEY", &root_pub)
        .env("IFA_PACK_REPLAY", &witness_path)
        .output()
        .expect("packed exe IFA_PACK_REPLAY failed");
    assert!(
        replay_ok.status.success(),
        "replay with matching cert_chain_hash must succeed: {}",
        String::from_utf8_lossy(&replay_ok.stderr)
    );

    // Tampering cert_chain_hash must invalidate chain_head verification on replay.
    witness_json["cert_chain_hash"][0] =
        serde_json::json!((witness_json["cert_chain_hash"][0].as_u64().unwrap() ^ 0xFF) as u8);
    let tampered_path = dir.join("ase_witness_tampered.json");
    fs::write(
        &tampered_path,
        serde_json::to_string_pretty(&witness_json).unwrap(),
    )
    .unwrap();
    let replay_tampered = Command::new(&packed_exe)
        .env("IFA_PACK_TRUST_KEY", &root_pub)
        .env("IFA_PACK_REPLAY", &tampered_path)
        .output()
        .expect("packed exe IFA_PACK_REPLAY on tampered cert_chain_hash failed");
    assert!(
        !replay_tampered.status.success(),
        "tampered cert_chain_hash must fail witness replay"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_run_allow_crypto_grants_irete_sha256() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_allow_crypto");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let src = dir.join("crypto_test.ifa");
    fs::write(&src, "Irosu.fo(Irete.sha256_hex(\"abc\"));\n").unwrap();

    let denied = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&src)
        .output()
        .expect("Failed to run without --allow-crypto");
    assert!(
        !denied.status.success(),
        "Irete.sha256_hex must fail without --allow-crypto"
    );

    let allowed = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&src)
        .arg("--allow-crypto")
        .output()
        .expect("Failed to run with --allow-crypto");
    assert!(
        allowed.status.success(),
        "Irete.sha256_hex failed with --allow-crypto: {}",
        String::from_utf8_lossy(&allowed.stderr)
    );
    assert!(
        String::from_utf8_lossy(&allowed.stdout)
            .contains("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_run_closure_with_odu_call() {
    let dir = std::env::temp_dir().join(format!("ifa_cli_closure_odu_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let src_file = dir.join("closure_odu.ifa");
    fs::write(
        &src_file,
        r#"
ese make_logger(prefix) {
    ese log_it(x) -> effects(Impure) {
        Irosu.fo(prefix);
        Irosu.fo(x);
    }
    pada log_it;
}

ayanmo log_fn = make_logger("tag:");
log_fn("hello");
"#,
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("run")
        .arg(&src_file)
        .output()
        .expect("Failed to run ifa");
    assert!(
        out.status.success(),
        "closure calling Irosu.fo failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("tag:"), "stdout was:\n{stdout}");
    assert!(stdout.contains("hello"), "stdout was:\n{stdout}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cli_explain_lists_and_explains_rules() {
    let list_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["explain", "--list"])
        .output()
        .expect("Failed to run ifa explain --list");
    assert!(list_out.status.success());
    let list_stdout = String::from_utf8_lossy(&list_out.stdout);
    assert!(list_stdout.contains("EXPLICIT_MOVE_REQUIRED"));
    assert!(list_stdout.contains("UNUSED_FUTURE"));

    let explain_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["explain", "explicit_move_required"])
        .output()
        .expect("Failed to run ifa explain explicit_move_required");
    assert!(explain_out.status.success());
    let explain_stdout = String::from_utf8_lossy(&explain_out.stdout);
    assert!(explain_stdout.contains("EXPLICIT_MOVE_REQUIRED"));
    assert!(explain_stdout.contains("yanda"));
    assert!(explain_stdout.contains("Example (fixed):"));

    let unknown_out = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["explain", "NO_SUCH_RULE"])
        .output()
        .expect("Failed to run ifa explain NO_SUCH_RULE");
    assert!(!unknown_out.status.success());
}

#[test]
fn test_cli_witness_diff_detects_matching_and_diverged_runs() {
    let dir = std::env::temp_dir().join("ifa_cli_integ_witness_diff");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let src = dir.join("prog.ifa");
    fs::write(&src, "ayanmo a = Ogbe.args();\nIrosu.fo(a);\n").unwrap();

    let w1 = dir.join("run1.witness");
    let w2 = dir.join("run2.witness");
    let w3 = dir.join("run3.witness");

    let run1 = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["run", "--witness"])
        .arg(&w1)
        .arg(&src)
        .arg("--")
        .arg("same")
        .output()
        .expect("run1 failed");
    assert!(
        run1.status.success(),
        "run1 failed: {}",
        String::from_utf8_lossy(&run1.stderr)
    );

    let run2 = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["run", "--witness"])
        .arg(&w2)
        .arg(&src)
        .arg("--")
        .arg("same")
        .output()
        .expect("run2 failed");
    assert!(
        run2.status.success(),
        "run2 failed: {}",
        String::from_utf8_lossy(&run2.stderr)
    );

    let run3 = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .args(["run", "--witness"])
        .arg(&w3)
        .arg(&src)
        .args(["--", "one", "two"])
        .output()
        .expect("run3 failed");
    assert!(
        run3.status.success(),
        "run3 failed: {}",
        String::from_utf8_lossy(&run3.stderr)
    );

    let same_diff = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("witness-diff")
        .arg(&w1)
        .arg(&w2)
        .output()
        .expect("witness-diff same failed");
    assert!(
        same_diff.status.success(),
        "identical runs should match: {}",
        String::from_utf8_lossy(&same_diff.stderr)
    );
    assert!(String::from_utf8_lossy(&same_diff.stdout).contains("Witness logs match"));

    let diverged_diff = Command::new(env!("CARGO_BIN_EXE_ifa"))
        .arg("witness-diff")
        .arg(&w1)
        .arg(&w3)
        .output()
        .expect("witness-diff diverged failed");
    assert!(!diverged_diff.status.success());
    let err_txt = format!(
        "{}{}",
        String::from_utf8_lossy(&diverged_diff.stdout),
        String::from_utf8_lossy(&diverged_diff.stderr)
    );
    assert!(err_txt.contains("Event mismatch at index 0"), "{err_txt}");

    let _ = fs::remove_dir_all(&dir);
}
