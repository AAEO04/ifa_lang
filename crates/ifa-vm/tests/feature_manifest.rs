#![cfg(feature = "std")]
//! Layer 4 — Static Feature Manifest & Consistency Audit.
//!
//! Extracts the static language surface (`grammar.pest` rules, `OpCode` variants,
//! `OduDomain` / `ODU_METHODS`), verifies bilingual & dispatch consistency,
//! measures static test/corpus reachability, and writes `target/feature-manifest.json`.

use ifa_types::odu_metadata::{ODU_METHODS, method_name_from_id, resolve_method_id};
use ifa_vm::compile;
use serde::Serialize;
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
struct FeatureManifest {
    grammar_rule_count: usize,
    opcode_count: usize,
    odu_domain_count: usize,
    odu_method_count: usize,
    corpus_emitted_opcodes: usize,
    unemitted_opcodes_in_corpus: Vec<String>,
    yoruba_equals_english: Vec<String>,
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn collect_files_with_ext(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files_with_ext(&path, ext, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some(ext) {
            out.push(path);
        }
    }
}

fn extract_grammar_rules(pest_src: &str) -> Vec<String> {
    let mut rules = Vec::new();
    for line in pest_src.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if let Some((lhs, _)) = trimmed.split_once('=') {
            let name = lhs.trim();
            if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                rules.push(name.to_string());
            }
        }
    }
    rules
}

fn extract_opcodes(bytecode_lib_src: &str) -> Vec<(String, u8)> {
    let mut in_enum = false;
    let mut out = Vec::new();
    for line in bytecode_lib_src.lines() {
        let t = line.trim();
        if t.starts_with("pub enum OpCode") {
            in_enum = true;
            continue;
        }
        if in_enum {
            if t == "}" {
                break;
            }
            if t.is_empty() || t.starts_with("//") || t.starts_with('#') {
                continue;
            }
            if let Some((name_part, val_part)) = t.split_once('=') {
                let name = name_part.trim();
                let hex = val_part.trim().trim_end_matches(',').trim();
                if let Some(hex_digits) = hex.strip_prefix("0x")
                    && let Ok(byte) = u8::from_str_radix(hex_digits, 16)
                {
                    out.push((name.to_string(), byte));
                }
            }
        }
    }
    out
}

#[test]
fn static_feature_manifest_and_bilingual_dispatch_audit() {
    let root = repo_root();

    let pest_src = fs::read_to_string(root.join("crates/ifa-parser/src/grammar.pest"))
        .expect("read grammar.pest");
    let grammar_rules = extract_grammar_rules(&pest_src);
    assert!(
        grammar_rules.len() >= 100,
        "expected >= 100 grammar rules, found {}",
        grammar_rules.len()
    );

    let bytecode_src = fs::read_to_string(root.join("crates/ifa-bytecode/src/lib.rs"))
        .expect("read ifa-bytecode/src/lib.rs");
    let opcodes = extract_opcodes(&bytecode_src);
    assert!(
        opcodes.len() >= 80,
        "expected >= 80 OpCode variants, found {}",
        opcodes.len()
    );

    // Collect all opcodes emitted at real instruction boundaries by compiling .ifa fixtures
    let mut ifa_files = Vec::new();
    collect_files_with_ext(&root.join("tests"), "ifa", &mut ifa_files);
    ifa_files.sort();
    let mut emitted_bytes = HashSet::new();
    for path in &ifa_files {
        if let Ok(src) = fs::read_to_string(path)
            && let Ok(bc) = compile(&src)
            && let Ok(decoded) = ifa_bytecode::validator::collect_opcodes(&bc.code)
        {
            for op in decoded {
                emitted_bytes.insert(op.to_u8());
            }
        }
    }

    let mut unemitted_opcodes = Vec::new();
    for (name, byte) in &opcodes {
        if !emitted_bytes.contains(byte) {
            unemitted_opcodes.push(name.clone());
        }
    }

    // Gate against silent opcode regressions: any newly added OpCode not in this
    // explicit allowlist must be exercised by at least one fixture under `tests/*.ifa`.
    const KNOWN_UNEMITTED_OPCODES: &[&str] = &[
        "Push",
        "Swap",
        "Load8",
        "Load16",
        "Load32",
        "Load64",
        "Store8",
        "Store16",
        "Store32",
        "Store64",
        "Ref",
        "StoreUpvalue",
        "MoveLocal",
        "Sub",
        "Mod",
        "Neg",
        "Pow",
        "And",
        "Or",
        "Xor",
        "Shl",
        "Shr",
        "Sar",
        "Ne",
        "Le",
        "Ge",
        "Await",
        "MoveGlobal",
        "MoveUpvalue",
        "ParallelFor",
        "ToInt",
        "ToFloat",
        "ToBool",
        "Len",
        "Append",
        "PushList",
        "PushMap",
        "SetField",
        "BuildSet",
        "SetAdd",
        "SetHas",
        "SetRemove",
        "Print",
        "PrintRaw",
        "Input",
        "DefineClass",
        "AssertType",
        "SetOriLimit",
    ];
    let unexpected_unemitted: Vec<&String> = unemitted_opcodes
        .iter()
        .filter(|op| !KNOWN_UNEMITTED_OPCODES.contains(&op.as_str()))
        .collect();
    assert!(
        unexpected_unemitted.is_empty(),
        "New or regressed unemitted opcodes not covered by tests/*.ifa: {unexpected_unemitted:?}"
    );

    // Audit ODU_METHODS bilingual & dispatch consistency
    let mut odu_method_count = 0usize;
    let mut yoruba_equals_english = Vec::new();
    let mut domain_names = BTreeSet::new();

    for (domain, methods) in ODU_METHODS {
        domain_names.insert(format!("{domain:?}"));
        for m in *methods {
            odu_method_count += 1;
            assert!(
                !m.yoruba.is_empty(),
                "{domain:?} {:04X} empty yoruba",
                m.method_id
            );
            assert!(
                !m.english.is_empty(),
                "{domain:?} {:04X} empty english",
                m.method_id
            );
            if m.yoruba == m.english {
                yoruba_equals_english.push(format!("{domain:?}.{}", m.english));
            }
            assert!(
                resolve_method_id(*domain, m.yoruba).is_some(),
                "resolve_method_id failed for yoruba {domain:?}.{}",
                m.yoruba
            );
            assert!(
                resolve_method_id(*domain, m.english).is_some(),
                "resolve_method_id failed for english {domain:?}.{}",
                m.english
            );
            if let Some(did) = domain.dispatch_id() {
                let resolved_name = method_name_from_id(did, m.method_id);
                assert_eq!(
                    resolved_name,
                    Some(m.yoruba),
                    "method_name_from_id mismatch for {domain:?} {:04X}",
                    m.method_id
                );
            }
        }
    }

    assert!(
        yoruba_equals_english.is_empty(),
        "ODU_METHODS entries with yoruba == english: {yoruba_equals_english:?}"
    );
    assert!(
        odu_method_count >= 200,
        "expected >= 200 ODU_METHODS, found {odu_method_count}"
    );

    let manifest = FeatureManifest {
        grammar_rule_count: grammar_rules.len(),
        opcode_count: opcodes.len(),
        odu_domain_count: domain_names.len(),
        odu_method_count,
        corpus_emitted_opcodes: opcodes.len() - unemitted_opcodes.len(),
        unemitted_opcodes_in_corpus: unemitted_opcodes,
        yoruba_equals_english,
    };

    let out_path = root.join("target").join("feature-manifest.json");
    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let json = serde_json::to_string_pretty(&manifest).expect("serialize manifest");
    fs::write(&out_path, json).expect("write target/feature-manifest.json");

    println!(
        "Feature manifest: {} grammar rules, {} opcodes ({} emitted in tests/*.ifa), {} domains, {} ODU methods",
        manifest.grammar_rule_count,
        manifest.opcode_count,
        manifest.corpus_emitted_opcodes,
        manifest.odu_domain_count,
        manifest.odu_method_count
    );
}
