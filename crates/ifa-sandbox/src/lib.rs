//! # Ìgbálẹ̀ Sandbox (OmniBox)
//!
//! Secure runtime environment for Ifá-Lang, providing both native and WASM isolation.
//!
//! ## Ọ̀fún Capability System
//!
//! The sandbox enforces a deny-by-default security model using the Ọ̀fún system.
//! No code can access files, network, or environment without explicit capability grants.
//!
//! ## Modules
//!
//! - `capability` - Definition of the Ọ̀fún capability types
//! - `config` - Sandbox configuration and security profiles
//! - `igbale` - OS-level process isolation wrapper
//! - `omnibox` - WASM-based isolated runtime

pub mod capability;
pub mod config;
pub mod igbale;
pub mod omnibox;

pub use capability::{CapabilitySet, Ofun};
pub use config::{SandboxConfig, SecurityProfile};
pub use ifa_types::pack::{
    AseCert, ase_cert_signing_payload, verify_ase_chain, verify_manifest_against_leaf_cert,
};
pub use igbale::{Igbale, SandboxResult, demo as igbale_demo};
pub use omnibox::{CrossroadsHandler, OmniBox, OmniBoxInstance, OmniBoxVal};
pub use wasmtime::Module as CompiledModule;
