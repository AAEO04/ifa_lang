//! # Project Generator
//!
//! Generates standalone Rust projects from transpiled Ifá-Lang code.
//!
//! Creates a complete Cargo project with:
//! - Cargo.toml with appropriate dependencies
//! - src/main.rs with the transpiled code

use crate::transpiler::core::RustTranspiler;
use ifa_types::ast::Program;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Project configuration derived from transpiled code analysis
pub struct ProjectConfig {
    pub name: String,
    pub needs_tokio: bool,
    pub needs_reqwest: bool,
    pub needs_rand: bool,
    pub needs_ifa_std: bool,
    pub needs_ifa_vm: bool,
    pub ifa_std_features: Vec<String>,
}

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            name: "ifa_project".to_string(),
            needs_tokio: false,
            needs_reqwest: false,
            needs_rand: false,
            needs_ifa_std: false,
            needs_ifa_vm: false,
            ifa_std_features: Vec::new(),
        }
    }
}

fn infer_ifa_std_features<'a>(
    rust_code: &str,
    external_modules: impl Iterator<Item = &'a String>,
) -> Vec<String> {
    let ext: Vec<&str> = external_modules.map(String::as_str).collect();
    let has = |needle: &str| rust_code.contains(needle) || ext.iter().any(|c| c.contains(needle));
    let mut features = Vec::new();
    if has("ifa_std::odu::irete") {
        features.push("crypto".to_string());
    }
    if has("ifa_std::odu::otura") {
        features.push("network".to_string());
    }
    if has("ifa_std::odu::odi") && (has("sqlite") || has("db_")) {
        features.push("database".to_string());
    }
    if has("ifa_std::odu::osa") {
        features.push("async_runtime".to_string());
    }
    if has("ifa_std::odu::ose") {
        features.push("tui".to_string());
    }
    features
}

/// Generate a complete Cargo project from an Ifá program
pub fn generate_project(
    program: &Program,
    project_name: &str,
    output_dir: &Path,
) -> io::Result<ProjectConfig> {
    // Create directory structure
    let src_dir = output_dir.join("src");
    fs::create_dir_all(&src_dir)?;

    // Transpile the program
    let mut transpiler = RustTranspiler::new();
    let rust_code = transpiler.transpile_program(program);

    // Create project config from transpiler state
    let needs_ifa_std = rust_code.contains("ifa_std::")
        || transpiler
            .external_modules
            .values()
            .any(|c| c.contains("ifa_std::"));
    let needs_ifa_vm = rust_code.contains("ifa_vm::")
        || transpiler
            .external_modules
            .values()
            .any(|c| c.contains("ifa_vm::"));
    let ifa_std_features = if needs_ifa_std {
        infer_ifa_std_features(&rust_code, transpiler.external_modules.values())
    } else {
        Vec::new()
    };
    let config = ProjectConfig {
        name: project_name.to_string(),
        needs_tokio: transpiler.needs_tokio,
        needs_reqwest: transpiler.needs_reqwest,
        needs_rand: transpiler.needs_rand,
        needs_ifa_std,
        needs_ifa_vm,
        ifa_std_features,
    };

    // Generate Cargo.toml
    let cargo_toml = generate_cargo_toml(&config);
    fs::write(output_dir.join("Cargo.toml"), cargo_toml)?;

    // Write main.rs
    fs::write(src_dir.join("main.rs"), rust_code)?;

    // Generate .gitignore
    let gitignore = "/target\nCargo.lock\n";
    fs::write(output_dir.join(".gitignore"), gitignore)?;

    Ok(config)
}

/// Generate a complete Cargo project from an Ifá program with type environment for optimization
pub fn generate_project_with_types(
    program: &Program,
    project_name: &str,
    output_dir: &Path,
    type_env: std::collections::HashMap<String, ifa_types::ast::TypeHint>,
    base_path: Option<std::path::PathBuf>,
) -> io::Result<ProjectConfig> {
    // Create directory structure
    let src_dir = output_dir.join("src");
    fs::create_dir_all(&src_dir)?;

    // Transpile the program
    let mut transpiler = RustTranspiler::new().with_type_env(type_env);
    if let Some(bp) = base_path {
        transpiler = transpiler.with_base_path(bp);
    }
    let rust_code = transpiler.transpile_program(program);

    // Create project config from transpiler state
    let needs_ifa_std = rust_code.contains("ifa_std::")
        || transpiler
            .external_modules
            .values()
            .any(|c| c.contains("ifa_std::"));
    let needs_ifa_vm = rust_code.contains("ifa_vm::")
        || transpiler
            .external_modules
            .values()
            .any(|c| c.contains("ifa_vm::"));
    let ifa_std_features = if needs_ifa_std {
        infer_ifa_std_features(&rust_code, transpiler.external_modules.values())
    } else {
        Vec::new()
    };
    let config = ProjectConfig {
        name: project_name.to_string(),
        needs_tokio: transpiler.needs_tokio,
        needs_reqwest: transpiler.needs_reqwest,
        needs_rand: transpiler.needs_rand,
        needs_ifa_std,
        needs_ifa_vm,
        ifa_std_features,
    };

    // Generate Cargo.toml
    let cargo_toml = generate_cargo_toml(&config);
    fs::write(output_dir.join("Cargo.toml"), cargo_toml)?;

    // Write main.rs
    fs::write(src_dir.join("main.rs"), rust_code)?;

    // Write external modules
    for (name, content) in transpiler.external_modules.iter() {
        fs::write(src_dir.join(name), content)?;
    }

    // Generate .gitignore
    let gitignore = "/target\nCargo.lock\n";
    fs::write(output_dir.join(".gitignore"), gitignore)?;

    Ok(config)
}

fn crate_path_str(crate_dir: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(|p| p.join(crate_dir))
        .unwrap_or_else(|| PathBuf::from(crate_dir))
        .display()
        .to_string()
        .replace('\\', "/")
}

fn generate_cargo_toml(config: &ProjectConfig) -> String {
    let mut deps = Vec::new();

    if config.needs_tokio {
        deps.push("tokio = { version = \"1\", features = [\"full\"] }".to_string());
    }

    if config.needs_reqwest {
        deps.push("reqwest = { version = \"0.12\", features = [\"blocking\"] }".to_string());
    }

    if config.needs_rand {
        deps.push("rand = \"0.8\"".to_string());
    }

    if config.needs_ifa_std {
        if config.ifa_std_features.is_empty() {
            deps.push(format!(
                "ifa-std = {{ path = \"{}\", default-features = false }}",
                crate_path_str("ifa-std")
            ));
        } else {
            let feats = config
                .ifa_std_features
                .iter()
                .map(|f| format!("\"{f}\""))
                .collect::<Vec<_>>()
                .join(", ");
            deps.push(format!(
                "ifa-std = {{ path = \"{}\", default-features = false, features = [{feats}] }}",
                crate_path_str("ifa-std")
            ));
        }
    }

    if config.needs_ifa_vm {
        deps.push(format!(
            "ifa-vm = {{ path = \"{}\", default-features = false }}",
            crate_path_str("ifa-vm")
        ));
    }

    let deps_str = if deps.is_empty() {
        String::new()
    } else {
        format!("\n{}", deps.join("\n"))
    };

    format!(
        r#"[package]
name = "{name}"
version = "0.1.0"
edition = "2024"

# Generated by Ifá-Lang Transpiler
# Àṣẹ - May it be so

[dependencies]{deps_str}

[profile.release]
opt-level = 3
lto = "thin"
"#,
        name = config.name,
        deps_str = deps_str
    )
}

/// Expose RustTranspiler fields for project generation
impl RustTranspiler {
    pub fn needs_tokio(&self) -> bool {
        self.needs_tokio
    }

    pub fn needs_reqwest(&self) -> bool {
        self.needs_reqwest
    }

    pub fn needs_rand(&self) -> bool {
        self.needs_rand
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_project_includes_ifa_std_when_referenced() {
        let program = ifa_parser::parse("ayanmo r = Obara.fikun_odidi(100, 200, 2);").unwrap();
        let dir = std::env::temp_dir().join("ifa_proj_gen_ifa_std_test");
        let _ = fs::remove_dir_all(&dir);
        let config = generate_project(&program, "test_proj", &dir).unwrap();
        assert!(config.needs_ifa_std);
        let cargo_toml = fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        assert!(cargo_toml.contains("ifa-std = { path ="));
        assert!(cargo_toml.contains("default-features = false"));
        assert!(!cargo_toml.contains("features = ["));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn generate_project_prunes_ifa_std_features() {
        let crypto_toml = generate_cargo_toml(&ProjectConfig {
            name: "crypto_proj".to_string(),
            needs_ifa_std: true,
            ifa_std_features: vec!["crypto".to_string()],
            ..Default::default()
        });
        assert!(crypto_toml.contains("default-features = false, features = [\"crypto\"]"));
        assert!(!crypto_toml.contains("network"));
    }
}
