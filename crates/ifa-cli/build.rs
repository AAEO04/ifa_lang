use std::path::PathBuf;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_wasm_guest)");
    println!("cargo:rerun-if-env-changed=IFA_WASM_GUEST_PATH");

    let candidate = std::env::var_os("IFA_WASM_GUEST_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/wasm32-unknown-unknown/release/ifa_wasm_guest.wasm")
        });

    println!("cargo:rerun-if-changed={}", candidate.display());
    if candidate.is_file() {
        let abs = std::fs::canonicalize(&candidate).unwrap_or(candidate);
        println!("cargo:rustc-cfg=has_wasm_guest");
        println!("cargo:rustc-env=IFA_WASM_GUEST_WASM={}", abs.display());
    }
}
