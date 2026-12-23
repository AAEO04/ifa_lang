//! # Rust Transpiler Module
//!
//! Transpiles Ifá-Lang AST to Rust source code for native compilation.
//!
//! ## Structure
//! - `constants.rs` - Odù domain and method name constants
//! - `core.rs` - Main transpiler struct and entry point
//! - `statements.rs` - Statement transpilation
//! - `expressions.rs` - Expression transpilation
//! - `domains.rs` - Odù domain call transpilation

pub mod constants;
pub mod core;
mod domains;
mod expressions;
mod statements;

pub use self::core::{RustTranspiler, transpile_to_rust};

#[cfg(test)]
mod tests {
    use super::*;
    use ifa_parser::parse;

    #[test]
    fn test_simple_transpile() {
        let source = r#"
        ayanmo x = 10;
        Irosu.fo(x);
        "#;

        let program = parse(source).unwrap();
        let rust_code = transpile_to_rust(&program);
        assert!(rust_code.contains("__IFA_GLOBAL_x"));
        assert!(rust_code.contains("fn main()"));
        assert!(rust_code.contains("// @ifa line:2"));
    }

    #[test]
    fn test_file_io_transpile_exposes_errors() {
        let source = r#"
        ayanmo contents = Odi.ka("missing.txt");
        Odi.ko("out.txt", "hello");
        "#;

        let program = parse(source).unwrap();
        let rust_code = transpile_to_rust(&program);

        assert!(rust_code.contains("\"IoError\""));
        assert!(!rust_code.contains("std::fs::write(&p, &c).ok()"));
    }

    #[test]
    fn test_exponentiation_transpile() {
        let source = r#"
        ayanmo a = 2;
        ayanmo b = 3;
        ayanmo x = a ** b;
        "#;
        let program = parse(source).unwrap();
        let rust_code = transpile_to_rust(&program);
        assert!(rust_code.contains(".pow(&"));
    }

    #[test]
    fn test_literal_folding_transpile() {
        let source = r#"
        ayanmo x = 1 + 2;
        ayanmo y = 3.5 * 2.0;
        "#;
        let program = parse(source).unwrap();
        let rust_code = transpile_to_rust(&program);
        // Literal folding wraps raw arithmetic in IfaValue at the boundary
        assert!(rust_code.contains("IfaValue::Int(1i64 + 2i64)"));
        assert!(rust_code.contains("IfaValue::Float(3.5f64 * 2f64)"));
    }

    #[test]
    fn test_ailewu_ebo_alloc_and_ptr_parity_transpile() {
        let source = r#"
        ailewu {
            ebo "e" {
                ayanmo p = alloc(42);
                Irosu.fo(*p);
            }
        }
        "#;
        let program = parse(source).unwrap();
        let rust_code = transpile_to_rust(&program);
        assert!(rust_code.contains("Ptr { epoch_id: u32, offset: u32 }"));
        assert!(rust_code.contains("let _ebo_guard = __ebo_begin();"));
        assert!(rust_code.contains("__opon_alloc("));
        assert!(rust_code.contains("__opon_load("));
        assert!(!rust_code.contains("unsafe {"));
        assert!(!rust_code.contains("Arc<std::sync::Mutex"));
    }

    #[test]
    fn test_alloc_outside_ailewu_emits_compile_error() {
        let source = r#"
        ebo "e" {
            ayanmo p = alloc(42);
        }
        "#;
        let program = parse(source).unwrap();
        let rust_code = transpile_to_rust(&program);
        assert!(rust_code.contains("compile_error!"));
    }

    #[test]
    fn test_ori_and_opon_directives_emit_compile_error() {
        let ori_prog = parse("#ori 500;\nayanmo x = 1;").unwrap();
        let ori_rust = transpile_to_rust(&ori_prog);
        assert!(ori_rust.contains("compile_error!"));
        assert!(ori_rust.contains("#ori 500ms is VM-only"));

        let opon_prog = parse("#opon kekere;\nayanmo x = 1;").unwrap();
        let opon_rust = transpile_to_rust(&opon_prog);
        assert!(opon_rust.contains("compile_error!"));
        assert!(opon_rust.contains("#opon kekere is VM-only"));
    }

    #[test]
    fn test_transpiler_resolves_mod_ifa_fallback() {
        let dir = std::env::temp_dir().join("ifa_transpiler_mod_fallback_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("pkg")).unwrap();
        std::fs::write(dir.join("pkg/mod.ifa"), "gbangba ese greet() { pada 7; }\n").unwrap();

        let prog = parse("iba pkg;\nayanmo x = pkg.greet();\n").unwrap();
        let mut transpiler = RustTranspiler::new().with_base_path(dir.clone());
        let rust_code = transpiler.transpile_program(&prog);
        assert!(rust_code.contains("pub mod pkg;"));
        assert!(transpiler.external_modules.contains_key("pkg.rs"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_string_literal_injection_and_escapes_are_properly_quoted() {
        let source = r#"
        ayanmo x = '"); std::process::Command::new("cmd").spawn().unwrap(); //';
        ayanmo y = "line1\nline2\\";
        ayanmo z = $"hello {x} \"world\" \\";
        "#;
        let program = parse(source).unwrap();
        let rust_code = transpile_to_rust(&program);

        // Must never emit an unescaped `"); std::process::Command` breakout into Rust code.
        assert!(
            !rust_code.contains("\"\"); std::process::Command"),
            "unescaped string breakout detected in generated Rust:\n{rust_code}"
        );
        assert!(
            rust_code
                .contains("\\\"); std::process::Command::new(\\\"cmd\\\").spawn().unwrap(); //"),
            "expected Debug-escaped string payload in generated Rust:\n{rust_code}"
        );
        assert!(
            rust_code.contains("line1\\\\nline2\\\\\\\\"),
            "expected raw backslash escapes preserved via Debug formatting:\n{rust_code}"
        );
    }

    #[test]
    fn test_std_bridge_fallback_for_registered_odu_methods() {
        let source = r#"
        ayanmo st = Odi.ipo("Cargo.toml");
        ayanmo q = Obara.big_div("100", "3");
        ayanmo h = Irete.sha256("hello");
        Irosu.fo_asise("warn");
        "#;
        let program = parse(source).unwrap();
        let rust_code = transpile_to_rust(&program);

        assert!(rust_code.contains("crate::__ifa_call_odu("));
        assert!(rust_code.contains("struct __IfaStdBridge"));
        assert!(rust_code.contains("eprintln!(\"{}\","));
        assert!(
            !rust_code.contains("DefaultHasher"),
            "Irete.sha256 must route through real StdRegistry SHA-256, not DefaultHasher"
        );
        assert!(!rust_code.contains("compile_error!"));
    }

    #[test]
    fn test_unregistered_odu_method_still_emits_compile_error() {
        let source = r#"
        ayanmo bad = Odi.nonexistent_method_xyz("a");
        "#;
        let program = parse(source).unwrap();
        let rust_code = transpile_to_rust(&program);
        assert!(rust_code.contains("compile_error!"));
        assert!(!rust_code.contains("struct __IfaStdBridge"));
    }

    #[test]
    fn test_for_loop_transpiles_list_str_and_panics_on_non_iterable() {
        let source = r#"
        fun ch ninu "ọṣẹ" {
            Irosu.fo(ch);
        }
        "#;
        let program = parse(source).unwrap();
        let rust_code = transpile_to_rust(&program);
        assert!(rust_code.contains("IfaValue::List(items) => items"));
        assert!(rust_code.contains("IfaValue::Str(s) => s.chars()"));
        assert!(rust_code.contains("Cannot iterate over"));
    }
}
