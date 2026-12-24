//! # ifa-types - Shared Types for Ifá-Lang
//!
//! This crate provides the shared type system used across all Ifá-Lang runtimes:
//! - Interpreter (ifa-vm)
//! - Native compilation (ifa-std)
//! - Bytecode VM (ifa-vm)
//! - Transpiler output
//!
//! ## Core Types
//!
//! - [`IfaValue`] - Dynamic value container
//! - [`IfaError`] / [`IfaResult`] - Error handling
//! - [`OduDomain`] - The 16 Odù domains + infrastructure/stacks
// Removed unsafe deny to allow GC pointers
#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(feature = "alloc")]
extern crate alloc;

// Unused imports from std/alloc removed (re-exports handling types internally)

pub mod slab;
#[cfg(feature = "std")]
pub mod token;

#[cfg(feature = "std")]
pub mod ast;
#[cfg(feature = "std")]
pub mod binary_ops;
#[cfg(feature = "std")]
pub mod compact_str;
#[cfg(feature = "std")]
pub mod domain;
#[cfg(feature = "std")]
pub mod error;
#[cfg(feature = "std")]
#[allow(unsafe_code)]
pub mod gc;
#[cfg(feature = "std")]
pub mod methods;
#[cfg(feature = "std")]
pub mod odu_metadata;
#[cfg(feature = "std")]
pub mod registry;
#[cfg(feature = "std")]
pub mod shared;
#[cfg(feature = "std")]
pub mod target;
#[cfg(feature = "std")]
pub mod traits;
#[cfg(feature = "std")]
pub mod value_union; // Unified Type System (Internal)

#[cfg(all(feature = "std", feature = "vm"))]
pub mod bytecode;

#[cfg(all(feature = "std", feature = "serde"))]
pub mod pack;

// Re-exports for convenience
#[cfg(feature = "std")]
pub use compact_str::CompactString;
#[cfg(feature = "std")]
pub use domain::OduDomain;
#[cfg(feature = "std")]
pub use error::{IfaError, IfaResult, SpannedError, format_error};
#[cfg(feature = "std")]
pub use gc::{Color, CycleHeader, CycleNode, IfaGc};
#[cfg(feature = "std")]
pub use registry::{ResourceRegistry, get_current_actor_id, set_current_actor_id};
#[cfg(feature = "std")]
pub use shared::IfaShared;
#[cfg(feature = "std")]
pub use token::ResourceToken;
#[cfg(feature = "std")]
pub use traits::*;
#[cfg(feature = "std")]
pub use value_union::IfaValue; // New Tagged Union

#[cfg(all(feature = "std", feature = "vm"))]
pub use value_union::ActorData;

#[cfg(feature = "std")]
pub use ast::Statement;

// Re-export OpCode from the micro-crate
pub use ifa_bytecode::{ErrorCode, InvalidOpCode, OpCode};

#[cfg(all(feature = "std", feature = "vm"))]
pub use bytecode::Bytecode;
// std-only Extensions for OpCode
#[cfg(feature = "std")]
mod opcode_ext {
    // OpCode Display impl is now in ifa-bytecode directly
}

#[cfg(feature = "std")]
pub mod capability;
#[cfg(feature = "std")]
pub use capability::{CapabilitySet, CapabilityViolation, Ofun};
