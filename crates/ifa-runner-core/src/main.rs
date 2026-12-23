use ifa_types::capability::{CapabilitySet, OduGrid, Ofun};
use ifa_types::pack::{
    PackManifest, denied_cell_count, format_hex_bytes, pack_signing_payload,
    read_pack_manifest_from_path,
};
use ifa_types::{IfaError, IfaValue};
use std::path::{Path, PathBuf};

fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    use ring::digest::{Context, SHA256};
    let mut ctx = Context::new(&SHA256);
    ctx.update(data);
    let digest = ctx.finish();
    let mut out = [0u8; 32];
    out.copy_from_slice(digest.as_ref());
    out
}

fn resolve_env_pack_trust_key() -> Result<Option<Vec<u8>>, String> {
    let Some(path) = std::env::var_os("IFA_PACK_TRUST_KEY") else {
        return Ok(None);
    };
    if path.is_empty() {
        return Ok(None);
    }
    let path = PathBuf::from(path);
    std::fs::read(&path).map(Some).map_err(|e| {
        format!(
            "Failed to read IFA_PACK_TRUST_KEY '{}': {e}",
            path.display()
        )
    })
}

fn verify_ed25519_manifest(manifest: &PackManifest, pk: &[u8], sig: &[u8]) -> Result<(), String> {
    let alg = manifest.algorithm.as_deref().unwrap_or("ed25519");
    if alg != "ed25519" {
        return Err(format!("IFAPACK unsupported signature algorithm '{alg}'"));
    }
    let payload = pack_signing_payload(manifest)?;
    let mut crypto_caps = CapabilitySet::new();
    crypto_caps.grant(Ofun::Crypto);
    let irete = ifa_std::odu::irete::Irete::new(ifa_std::esu::Esu::new(crypto_caps));
    let ok = irete
        .ed25519_verify(pk, &payload, sig)
        .map_err(|e| format!("IFAPACK signature verify error: {e}"))?;
    if !ok {
        return Err(
            "IFAPACK signature verification failed: manifest was tampered with".to_string(),
        );
    }
    Ok(())
}

fn verify_pack_manifest(manifest: &PackManifest, trust_key: Option<&[u8]>) -> Result<(), String> {
    if !manifest.cert_chain.is_empty() {
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut crypto_caps = CapabilitySet::new();
        crypto_caps.grant(Ofun::Crypto);
        let irete = ifa_std::odu::irete::Irete::new(ifa_std::esu::Esu::new(crypto_caps));
        let verify_fn = |pk: &[u8], payload: &[u8], sig: &[u8]| -> Result<bool, String> {
            irete
                .ed25519_verify(pk, payload, sig)
                .map_err(|e| format!("Àṣẹ certificate verify error: {e}"))
        };
        ifa_types::pack::verify_ase_chain(
            &manifest.cert_chain,
            trust_key,
            now_unix,
            &sha256_bytes,
            &verify_fn,
        )?;
        let leaf = manifest.cert_chain.last().unwrap();
        ifa_types::pack::verify_manifest_against_leaf_cert(manifest, leaf)?;
        let sig = manifest.signature.as_ref().ok_or_else(|| {
            "IFAPACK bundle with Àṣẹ cert_chain must be signed by leaf subject_key".to_string()
        })?;
        return verify_ed25519_manifest(manifest, &leaf.subject_key, sig);
    }

    if let Some(trusted_pk) = trust_key {
        let sig = manifest.signature.as_ref().ok_or_else(|| {
            "IFAPACK bundle is unsigned; trust policy requires an Ed25519 signature".to_string()
        })?;
        if let Some(ref embedded_pk) = manifest.public_key
            && embedded_pk.as_slice() != trusted_pk
        {
            return Err(
                "IFAPACK signature verification failed: manifest public_key does not match trusted key"
                    .to_string(),
            );
        }
        return verify_ed25519_manifest(manifest, trusted_pk, sig);
    }

    if let Some(ref sig) = manifest.signature {
        let pk = manifest
            .public_key
            .as_ref()
            .ok_or_else(|| "IFAPACK manifest has signature without public_key".to_string())?;
        verify_ed25519_manifest(manifest, pk, sig)?;
    }
    Ok(())
}

fn print_pack_manifest_summary(path: &Path, manifest: &PackManifest, trusted: bool) {
    let sig_status = match (&manifest.signature, &manifest.public_key) {
        (Some(_), Some(pk)) => {
            let fp = format_hex_bytes(&sha256_bytes(pk));
            if trusted {
                format!("VERIFIED (ed25519 pubkey sha256:{fp})")
            } else {
                format!("SIGNED (unpinned ed25519 pubkey sha256:{fp})")
            }
        }
        _ => "UNSIGNED".to_string(),
    };
    let denied_cells = denied_cell_count(manifest);

    println!("📦 IFAPACK manifest: {}", path.display());
    println!("   VM version   : {}", manifest.vm_version);
    println!(
        "   Source SHA256: {}",
        format_hex_bytes(&manifest.source_hash)
    );
    println!("   Signature    : {sig_status}");
    println!("   Fuel budget  : {:?}", manifest.fuel);
    println!("   Task quantum : {:?}", manifest.quantum);
    println!("   Denied cells : {denied_cells}");
    if manifest.capabilities.is_empty() {
        println!("   Capabilities : (none - pure compute)");
    } else {
        println!("   Capabilities : {} granted", manifest.capabilities.len());
        for cap in &manifest.capabilities {
            println!("     - {cap:?}");
        }
    }
}

fn run() -> Result<(), i32> {
    let exe_path = std::env::current_exe().map_err(|e| {
        eprintln!("Failed to locate executable: {e}");
        1
    })?;
    let Some(manifest) = read_pack_manifest_from_path(&exe_path).map_err(|e| {
        eprintln!("{e}");
        1
    })?
    else {
        eprintln!("ifa-runner-core is a runtime stub for IFAPACK executables.");
        return Err(1);
    };

    let inspect_only = std::env::var_os("IFA_PACK_INSPECT")
        .is_some_and(|v| !v.is_empty() && v != "0")
        || std::env::args().nth(1).as_deref() == Some("--ifa-pack-inspect");

    if !inspect_only && manifest.vm_version != env!("CARGO_PKG_VERSION") {
        eprintln!(
            "IFAPACK VM version mismatch: bundle built for {}, runtime is {}",
            manifest.vm_version,
            env!("CARGO_PKG_VERSION")
        );
        return Err(1);
    }
    if !inspect_only && manifest.bytecode_format_version != ifa_bytecode::format::VERSION {
        eprintln!(
            "IFAPACK bytecode format version mismatch: bundle built for v{}, runtime expects v{}",
            manifest.bytecode_format_version,
            ifa_bytecode::format::VERSION
        );
        return Err(1);
    }

    let env_trust_key = resolve_env_pack_trust_key().map_err(|e| {
        eprintln!("{e}");
        1
    })?;
    verify_pack_manifest(&manifest, env_trust_key.as_deref()).map_err(|e| {
        eprintln!("{e}");
        1
    })?;

    let bytecode = ifa_vm::Bytecode::from_bytes(&manifest.bytecode_bytes).map_err(|e| {
        eprintln!("Invalid bundled bytecode: {e}");
        1
    })?;
    if bytecode.source_hash != Some(manifest.source_hash) {
        eprintln!("IFAPACK integrity error: bundled bytecode source_hash mismatch");
        return Err(1);
    }

    if inspect_only {
        print_pack_manifest_summary(&exe_path, &manifest, env_trust_key.is_some());
        return Ok(());
    }

    let mut caps = CapabilitySet::new();
    for c in manifest.capabilities {
        caps.grant(c);
    }
    caps.attenuate_odu(OduGrid::from_bytes(manifest.odu_grid));
    let deny_grid = OduGrid::from_bytes(manifest.deny_grid);
    for dom in 0..16u8 {
        for m in 0..16u8 {
            if deny_grid.allows(dom, m) {
                caps.deny_odu(dom, m);
            }
        }
    }

    let mut vm = ifa_vm::IfaVM::new();
    if let Some(f) = manifest.fuel {
        vm.set_fuel(f);
    }
    if let Some(q) = manifest.quantum {
        vm = vm.with_task_quantum(q);
    }
    let mut registry = ifa_std::vm_registry::StdRegistry::new();
    registry.set_capabilities(caps);
    vm = vm.with_registry(Box::new(registry));

    let args: Vec<IfaValue> = std::env::args().skip(1).map(IfaValue::str).collect();
    vm.set_global("sys.args", IfaValue::list(args));

    match vm.execute_to_completion(&bytecode) {
        Ok(v) => {
            if !matches!(v, IfaValue::Null) {
                println!("{v}");
            }
            Ok(())
        }
        Err(IfaError::Exit(code)) => Err(code),
        Err(e) => {
            let bt = vm.format_backtrace(&bytecode);
            if bt.is_empty() {
                eprintln!("Runtime error: {e}");
            } else {
                eprintln!("Runtime error: {e}\nBacktrace:\n{bt}");
            }
            Err(1)
        }
    }
}

fn main() {
    if let Err(code) = run() {
        std::process::exit(code);
    }
}
