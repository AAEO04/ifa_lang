use crate::capability::{CapabilitySet, OduGrid, Ofun};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub const PACK_MAGIC: &[u8; 8] = b"IFAPACK\0";
/// Maximum Àṣẹ certificate chain depth accepted by verifiers (prevents unbounded verification DoS).
pub const MAX_ASE_CHAIN_LEN: usize = 32;

/// Delegated capability certificate in an Àṣẹ chain.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct AseCert {
    pub issuer_key: Vec<u8>,
    pub subject_key: Vec<u8>,
    pub capabilities: Vec<Ofun>,
    pub odu_grid: [u8; 32],
    pub deny_grid: [u8; 32],
    pub fuel_slice: Option<u64>,
    pub expiry_unix_secs: Option<u64>,
    pub parent_hash: Option<[u8; 32]>,
    pub signature: Vec<u8>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PackManifest {
    pub vm_version: String,
    pub bytecode_format_version: u16,
    pub source_hash: [u8; 32],
    pub bytecode_bytes: Vec<u8>,
    pub capabilities: Vec<Ofun>,
    pub odu_grid: [u8; 32],
    pub deny_grid: [u8; 32],
    pub fuel: Option<u64>,
    pub quantum: Option<usize>,
    #[serde(default)]
    pub algorithm: Option<String>,
    #[serde(default)]
    pub public_key: Option<Vec<u8>>,
    #[serde(default)]
    pub signature: Option<Vec<u8>>,
    #[serde(default)]
    pub cert_chain: Vec<AseCert>,
}

pub fn ase_cert_signing_payload(cert: &AseCert) -> Result<Vec<u8>, String> {
    bincode::serialize(&(
        b"IFA_ASE_CERT_V1",
        &cert.issuer_key,
        &cert.subject_key,
        &cert.capabilities,
        &cert.odu_grid,
        &cert.deny_grid,
        &cert.fuel_slice,
        &cert.expiry_unix_secs,
        &cert.parent_hash,
    ))
    .map_err(|e| format!("Failed to encode Àṣẹ certificate payload: {e}"))
}

fn cert_capability_set(cert: &AseCert) -> CapabilitySet {
    let mut caps = CapabilitySet::new();
    for c in &cert.capabilities {
        caps.grant(c.clone());
    }
    caps.attenuate_odu(OduGrid::from_bytes(cert.odu_grid));
    let deny = OduGrid::from_bytes(cert.deny_grid);
    for dom in 0..16u8 {
        for m in 0..16u8 {
            if deny.allows(dom, m) {
                caps.deny_odu(dom, m);
            }
        }
    }
    caps
}

/// Callback signature for Ed25519 signature verification: `(public_key, payload, signature) -> Result<bool, String>`.
pub type Ed25519VerifyFn<'a> = dyn Fn(&[u8], &[u8], &[u8]) -> Result<bool, String> + 'a;

/// Verify an Àṣẹ capability certificate chain from root to leaf, enforcing strict
/// attenuation of capabilities, Odù grids, deny masks, fuel slices, and expirations.
pub fn verify_ase_chain(
    certs: &[AseCert],
    trusted_root_pk: Option<&[u8]>,
    now_unix_secs: u64,
    sha256_fn: &dyn Fn(&[u8]) -> [u8; 32],
    verify_ed25519: &Ed25519VerifyFn<'_>,
) -> Result<CapabilitySet, String> {
    let (root, rest) = certs
        .split_first()
        .ok_or_else(|| "Àṣẹ certificate chain is empty".to_string())?;
    if certs.len() > MAX_ASE_CHAIN_LEN {
        return Err(format!(
            "Àṣẹ certificate chain exceeds maximum depth ({} > {MAX_ASE_CHAIN_LEN})",
            certs.len()
        ));
    }
    if let Some(root_pk) = trusted_root_pk
        && root.issuer_key.as_slice() != root_pk
    {
        return Err("Àṣẹ root certificate issuer_key does not match trusted root".to_string());
    }

    if let Some(exp) = root.expiry_unix_secs
        && now_unix_secs > exp
    {
        return Err("Àṣẹ certificate #0 is expired".to_string());
    }
    let root_payload = ase_cert_signing_payload(root)?;
    if !verify_ed25519(&root.issuer_key, &root_payload, &root.signature)? {
        return Err("Àṣẹ certificate #0 signature verification failed".to_string());
    }
    if root.parent_hash.is_some() {
        return Err("Àṣẹ root certificate must not specify parent_hash".to_string());
    }

    let mut prev_payload_hash = sha256_fn(&root_payload);
    let mut prev_caps = cert_capability_set(root);

    for (offset, cert) in rest.iter().enumerate() {
        let idx = offset + 1;
        if let Some(exp) = cert.expiry_unix_secs
            && now_unix_secs > exp
        {
            return Err(format!("Àṣẹ certificate #{idx} is expired"));
        }

        let payload = ase_cert_signing_payload(cert)?;
        let ok = verify_ed25519(&cert.issuer_key, &payload, &cert.signature)?;
        if !ok {
            return Err(format!(
                "Àṣẹ certificate #{idx} signature verification failed"
            ));
        }

        let caps = cert_capability_set(cert);
        let parent = &certs[idx - 1];
        if cert.issuer_key != parent.subject_key {
            return Err(format!(
                "Àṣẹ certificate #{idx} issuer_key does not match parent subject_key"
            ));
        }
        if cert.parent_hash != Some(prev_payload_hash) {
            return Err(format!("Àṣẹ certificate #{idx} parent_hash mismatch"));
        }

        for cap in &cert.capabilities {
            if !prev_caps.check(cap) {
                return Err(format!(
                    "Àṣẹ certificate #{idx} escalates capability: {cap}"
                ));
            }
        }
        for i in 0..32 {
            if (cert.odu_grid[i] & !parent.odu_grid[i]) != 0 {
                return Err(format!(
                    "Àṣẹ certificate #{idx} escalates odu_grid byte {i}"
                ));
            }
            if (parent.deny_grid[i] & !cert.deny_grid[i]) != 0 {
                return Err(format!(
                    "Àṣẹ certificate #{idx} drops parent deny_grid bit at byte {i}"
                ));
            }
        }
        if let Some(pf) = parent.fuel_slice {
            match cert.fuel_slice {
                Some(cf) if cf <= pf => {}
                _ => {
                    return Err(format!(
                        "Àṣẹ certificate #{idx} exceeds parent fuel_slice ({pf})"
                    ));
                }
            }
        }
        if let Some(pe) = parent.expiry_unix_secs {
            match cert.expiry_unix_secs {
                Some(ce) if ce <= pe => {}
                _ => {
                    return Err(format!(
                        "Àṣẹ certificate #{idx} exceeds parent expiry ({pe})"
                    ));
                }
            }
        }

        prev_payload_hash = sha256_fn(&payload);
        prev_caps = caps;
    }

    Ok(prev_caps)
}

/// Verify that a PackManifest does not exceed the leaf Àṣẹ certificate's grants.
pub fn verify_manifest_against_leaf_cert(
    manifest: &PackManifest,
    leaf: &AseCert,
) -> Result<(), String> {
    if manifest.public_key.as_deref() != Some(leaf.subject_key.as_slice()) {
        return Err(
            "IFAPACK manifest public_key does not match leaf Àṣẹ certificate subject_key"
                .to_string(),
        );
    }
    let leaf_caps = cert_capability_set(leaf);
    for cap in &manifest.capabilities {
        if !leaf_caps.check(cap) {
            return Err(format!(
                "IFAPACK manifest escalates capability beyond leaf Àṣẹ certificate: {cap}"
            ));
        }
    }
    for i in 0..32 {
        if (manifest.odu_grid[i] & !leaf.odu_grid[i]) != 0 {
            return Err(format!(
                "IFAPACK manifest escalates odu_grid beyond leaf Àṣẹ certificate (byte {i})"
            ));
        }
        if (leaf.deny_grid[i] & !manifest.deny_grid[i]) != 0 {
            return Err(format!(
                "IFAPACK manifest drops leaf Àṣẹ certificate deny_grid bit (byte {i})"
            ));
        }
    }
    if let Some(lf) = leaf.fuel_slice {
        match manifest.fuel {
            Some(mf) if mf <= lf => {}
            _ => {
                return Err(format!(
                    "IFAPACK manifest fuel exceeds leaf Àṣẹ certificate fuel_slice ({lf})"
                ));
            }
        }
    }
    Ok(())
}

pub fn pack_signing_payload(manifest: &PackManifest) -> Result<Vec<u8>, String> {
    if manifest.cert_chain.is_empty() {
        bincode::serialize(&(
            b"IFA_PACK_V1",
            &manifest.vm_version,
            &manifest.bytecode_format_version,
            &manifest.source_hash,
            &manifest.bytecode_bytes,
            &manifest.capabilities,
            &manifest.odu_grid,
            &manifest.deny_grid,
            &manifest.fuel,
            &manifest.quantum,
        ))
        .map_err(|e| format!("Failed to encode pack signing payload: {e}"))
    } else {
        bincode::serialize(&(
            b"IFA_PACK_V2",
            &manifest.vm_version,
            &manifest.bytecode_format_version,
            &manifest.source_hash,
            &manifest.bytecode_bytes,
            &manifest.capabilities,
            &manifest.odu_grid,
            &manifest.deny_grid,
            &manifest.fuel,
            &manifest.quantum,
            &manifest.cert_chain,
        ))
        .map_err(|e| format!("Failed to encode pack signing payload: {e}"))
    }
}

pub fn read_pack_manifest_from_path(exe_path: &Path) -> Result<Option<PackManifest>, String> {
    let mut f = std::fs::File::open(exe_path).map_err(|e| e.to_string())?;
    let file_len = f.metadata().map_err(|e| e.to_string())?.len();
    if file_len < 16 {
        return Ok(None);
    }
    f.seek(SeekFrom::End(-16)).map_err(|e| e.to_string())?;
    let mut tail = [0u8; 16];
    f.read_exact(&mut tail).map_err(|e| e.to_string())?;
    if &tail[8..16] != PACK_MAGIC {
        return Ok(None);
    }
    let manifest_len = u64::from_le_bytes(tail[0..8].try_into().unwrap());
    if manifest_len == 0 || manifest_len + 16 > file_len {
        return Err("Corrupt IFAPACK bundle trailer".to_string());
    }
    f.seek(SeekFrom::End(-(16 + manifest_len as i64)))
        .map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; manifest_len as usize];
    f.read_exact(&mut buf).map_err(|e| e.to_string())?;

    bincode::deserialize(&buf)
        .map(Some)
        .map_err(|e| format!("Invalid IFAPACK manifest: {e}"))
}

pub fn format_hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn denied_cell_count(manifest: &PackManifest) -> usize {
    let deny_grid = OduGrid::from_bytes(manifest.deny_grid);
    let mut denied_cells = 0usize;
    for dom in 0..16u8 {
        for m in 0..16u8 {
            if deny_grid.allows(dom, m) {
                denied_cells += 1;
            }
        }
    }
    denied_cells
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_pack_manifest_roundtrip_and_signing_payload() {
        let manifest = PackManifest {
            vm_version: "1.3.1".to_string(),
            bytecode_format_version: 2,
            source_hash: [0xAB; 32],
            bytecode_bytes: vec![1, 2, 3, 4],
            capabilities: vec![Ofun::Stdio, Ofun::Time],
            odu_grid: [0xFF; 32],
            deny_grid: [0; 32],
            fuel: Some(10_000),
            quantum: Some(64),
            algorithm: None,
            public_key: None,
            signature: None,
            cert_chain: Vec::new(),
        };

        let payload1 = pack_signing_payload(&manifest).unwrap();
        let mut manifest_with_sig = manifest.clone();
        manifest_with_sig.signature = Some(vec![9, 9, 9]);
        let payload2 = pack_signing_payload(&manifest_with_sig).unwrap();
        assert_eq!(
            payload1, payload2,
            "signature must not alter signing payload"
        );

        let dir = std::env::temp_dir().join("ifa_pack_roundtrip_test");
        let _ = std::fs::create_dir_all(&dir);
        let bin_path = dir.join("bundle.bin");
        let encoded = bincode::serialize(&manifest).unwrap();
        {
            let mut f = std::fs::File::create(&bin_path).unwrap();
            f.write_all(b"STUB_BYTES").unwrap();
            f.write_all(&encoded).unwrap();
            f.write_all(&(encoded.len() as u64).to_le_bytes()).unwrap();
            f.write_all(PACK_MAGIC).unwrap();
        }

        let loaded = read_pack_manifest_from_path(&bin_path).unwrap().unwrap();
        assert_eq!(loaded.vm_version, "1.3.1");
        assert_eq!(loaded.fuel, Some(10_000));
        assert_eq!(loaded.capabilities.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_ase_cert_chain_attenuation_and_tamper_rejection() {
        let sha = |b: &[u8]| -> [u8; 32] {
            let mut out = [0u8; 32];
            for (i, byte) in b.iter().enumerate() {
                out[i % 32] ^= *byte;
            }
            out
        };
        let verify = |pk: &[u8], payload: &[u8], sig: &[u8]| -> Result<bool, String> {
            let mut expected = sha(payload).to_vec();
            expected.extend_from_slice(pk);
            Ok(sig == expected.as_slice())
        };
        let sign = |pk: &[u8], cert: &mut AseCert| {
            let payload = ase_cert_signing_payload(cert).unwrap();
            let mut sig = sha(&payload).to_vec();
            sig.extend_from_slice(pk);
            cert.signature = sig;
        };

        let root_pk = vec![1u8; 32];
        let leaf_pk = vec![2u8; 32];
        let app_pk = vec![3u8; 32];

        let mut root = AseCert {
            issuer_key: root_pk.clone(),
            subject_key: leaf_pk.clone(),
            capabilities: vec![Ofun::Stdio, Ofun::Time],
            odu_grid: [0xFF; 32],
            deny_grid: [0x01; 32],
            fuel_slice: Some(10_000),
            expiry_unix_secs: Some(2_000),
            parent_hash: None,
            signature: Vec::new(),
        };
        sign(&root_pk, &mut root);
        let root_hash = sha(&ase_cert_signing_payload(&root).unwrap());

        let mut child = AseCert {
            issuer_key: leaf_pk.clone(),
            subject_key: app_pk,
            capabilities: vec![Ofun::Stdio],
            odu_grid: [0x0F; 32],
            deny_grid: [0x03; 32],
            fuel_slice: Some(5_000),
            expiry_unix_secs: Some(1_500),
            parent_hash: Some(root_hash),
            signature: Vec::new(),
        };
        sign(&leaf_pk, &mut child);

        let caps = verify_ase_chain(
            &[root.clone(), child.clone()],
            Some(&root_pk),
            1_000,
            &sha,
            &verify,
        )
        .expect("valid chain should verify");
        assert!(caps.check(&Ofun::Stdio));
        assert!(!caps.check(&Ofun::Time));

        // Expired
        assert!(
            verify_ase_chain(
                &[root.clone(), child.clone()],
                Some(&root_pk),
                1_600,
                &sha,
                &verify
            )
            .is_err()
        );

        // Capability escalation
        let mut escalated = child.clone();
        escalated.capabilities.push(Ofun::Crypto);
        sign(&leaf_pk, &mut escalated);
        assert!(
            verify_ase_chain(
                &[root.clone(), escalated],
                Some(&root_pk),
                1_000,
                &sha,
                &verify
            )
            .is_err()
        );

        // Depth limit DoS guard
        let oversized = vec![root; MAX_ASE_CHAIN_LEN + 1];
        assert!(verify_ase_chain(&oversized, Some(&root_pk), 1_000, &sha, &verify).is_err());
    }
}
