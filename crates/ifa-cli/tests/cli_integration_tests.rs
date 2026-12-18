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
    fs::write(dir.join("ifa.toml"), "[package]\nname = \"emb_test\"\nversion = \"0.1.0\"\n").unwrap();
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
        GPIOA_BASE, GPIO_BSRR_OFFSET, STM32_DEFAULT_BAUD, STM32_MMIO_BASE, Stm32GpioPin,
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
    assert_eq!(&bytes[0..4], b"IFAE", "Embedded binary must start with IFAE header");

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
    assert!(pin_pa5.is_high(), "PA5 must be driven high by Storage.write32");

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

    let output = child.wait_with_output().expect("Failed waiting on ifa debug");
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
    assert!(
        !out.status.success(),
        "ifa run --sandbox wasm must fail closed"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stdout.contains("should not run"),
        "untrusted code must not execute when wasm sandbox fails closed"
    );
    assert!(
        stderr.contains("Refusing to run untrusted code on the host VM")
            || stdout.contains("Refusing to run untrusted code on the host VM"),
        "expected fail-closed message, got stdout={stdout} stderr={stderr}"
    );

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
    assert!(!fuel_out.status.success(), "--fuel 50 must halt infinite loop");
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
    assert_eq!(rec_stdout, rep_stdout, "replayed output must match recorded run");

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
    assert!(json_raw.contains("\"signature\": ["), "expected Ed25519 signature");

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
    tampered["chain_head"][0] = serde_json::json!(
        tampered["chain_head"][0].as_u64().unwrap() ^ 0xFF
    );
    let tampered_file = dir.join("tampered.witness.json");
    fs::write(&tampered_file, serde_json::to_string_pretty(&tampered).unwrap()).unwrap();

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
