//! # Domain Operation Traits
//!
//! Traits that define the interface for Odù domain operations.
//! These traits can be implemented by ifa-std and called from ifa-vm.

use crate::error::IfaResult;
use crate::value_union::IfaValue;

// =============================================================================
// INFRASTRUCTURE TRAITS
// =============================================================================

/// CPU operations - parallel computing
pub trait CpuOps {
    /// Get number of available CPU threads
    fn num_threads() -> usize;

    /// Parallel sum of numeric values
    fn par_sum(data: &[IfaValue]) -> IfaResult<IfaValue>;

    /// Parallel map operation
    fn par_map<F>(data: &[IfaValue], f: F) -> IfaResult<Vec<IfaValue>>
    where
        F: Fn(&IfaValue) -> IfaValue + Sync + Send;

    /// Configure thread pool
    fn configure(threads: usize) -> IfaResult<()>;
}

/// GPU operations - compute shaders
pub trait GpuOps {
    /// Check if GPU is available
    fn available() -> bool;

    /// Get GPU info
    fn info() -> String;

    /// Matrix multiplication on GPU
    fn matmul(a: &[f32], b: &[f32], m: usize, n: usize, k: usize) -> IfaResult<Vec<f32>>;
}

/// Storage operations - key-value store
pub trait StorageOps {
    /// Get value by key
    fn get(key: &str) -> IfaResult<IfaValue>;

    /// Set key-value pair
    fn set(key: &str, value: IfaValue) -> IfaResult<()>;

    /// Delete key
    fn delete(key: &str) -> IfaResult<bool>;

    /// Check if key exists
    fn exists(key: &str) -> bool;
}

// Application stack operations (Backend, Frontend, Fidio, Crypto, ML, GameDev, IoT)
// are external packages loaded via `iba` package imports and do not have
// VM-level built-in traits.

