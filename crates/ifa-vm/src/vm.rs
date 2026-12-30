//! # Ifá-Lang Virtual Machine
//!
//! Stack-based bytecode interpreter for Ifá-Lang.
//!
//! ### ✅ ARCHITECTURAL STATUS (String Operations)
//! `OpCode::Add` is polymorphic (supporting Int/Float arithmetic, List concatenation, and String concatenation).
//! `OpCode::Concat (0x27)` is a strict `Str + Str` Concat-only instruction.
//!
//! Refer to `patch.md` for the Phase 7 Hardening Roadmap.

use crate::actor::ActorTable;
use crate::bytecode::{Bytecode, OpCode};
use crate::error::{IfaError, IfaResult};
use crate::native::{OduRegistry, VmContext};
use crate::opon::Opon;
use bincode::Options;
use ifa_types::registry::ResourceRegistry;
use ifa_types::value_union::{
    BytecodeFnData, ClosureData, FutureState, IfaValue, ResultPayload, UpvalueCell,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::Arc as RegistryArc;
use std::sync::{Arc, Mutex};

/// Call frame for function calls
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallFrame {
    /// Return address (instruction pointer to return to)
    pub return_addr: usize,
    /// Base pointer (stack index where this frame's parameters/locals start)
    pub base_ptr: usize,
    /// Stack index to truncate to when this frame returns (drops callee slot when present).
    pub return_sp: usize,
    /// Local variable count
    pub local_count: usize,
    /// Captured closure environment for this frame (if executing a closure).
    #[serde(skip)]
    pub closure_env: Option<Arc<Vec<UpvalueCell>>>,
    /// Whether this frame returns an async value (wrap in Future)
    pub async_return: bool,
    /// Shared function descriptor (`Arc` bump on call — zero heap allocation).
    #[serde(skip)]
    pub fn_data: Option<Arc<BytecodeFnData>>,
    /// Memoization cache key `(fn_start_ip, serialized_args)` for `ìrántí` functions.
    #[serde(skip)]
    pub memo_key: Option<(usize, Vec<u8>)>,
    /// Active epoch stack depth when this frame was entered.
    #[serde(default)]
    pub epoch_depth: usize,
}

/// Resolved stack frame entry for debugging and stack traces (ordered innermost -> outermost).
#[derive(Debug, Clone)]
pub struct StackFrameInfo {
    pub name: String,
    pub source_name: String,
    pub line: u32,
    pub ip: usize,
    pub fn_start_ip: usize,
    pub base_ptr: usize,
    pub closure_env: Option<Arc<Vec<UpvalueCell>>>,
}

impl CallFrame {
    fn new(
        return_addr: usize,
        base_ptr: usize,
        return_sp: usize,
        closure_env: Option<Arc<Vec<UpvalueCell>>>,
        async_return: bool,
        fn_data: Option<Arc<BytecodeFnData>>,
    ) -> Self {
        Self {
            return_addr,
            base_ptr,
            return_sp,
            local_count: 0,
            closure_env,
            async_return,
            fn_data,
            memo_key: None,
            epoch_depth: 0,
        }
    }
}

/// Recovery frame for exception handling (The Shield of Ọ̀kànràn)
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RecoveryFrame {
    /// Stack depth to restore to
    pub stack_depth: usize,
    /// Call frame depth to restore to
    pub call_depth: usize,
    /// Instruction pointer to jump to (Catch Handler)
    pub catch_ip: usize,
    /// Absolute IP of the finally block, if one exists.
    /// §12.4: MUST execute on all exit paths.
    pub finally_ip: Option<usize>,
    /// Whether this frame can still catch and enter its `gba` block.
    /// After control has entered catch, the frame remains only to ensure
    /// `nipari` still runs on return/throw/error from the catch body.
    pub can_catch: bool,
    /// Active epoch stack depth when this try block was entered.
    #[serde(default)]
    pub epoch_depth: usize,
}

/// Typed continuation stored when a `Return` or `Throw` is intercepted
/// by a `finally` block. `FinallyEnd` reads this to complete the operation
/// after cleanup has run. No value-stack pollution.
#[derive(Debug, Clone)]
pub enum FinallyResumption {
    /// A `pada` (return) was intercepted. Execute the frame pop after cleanup.
    Return { return_value: IfaValue },
    /// A `ta` (throw) was intercepted. Re-propagate after cleanup.
    Propagate { error: IfaError },
}

/// Depth-watermarked pending `nipari` (`finally`) continuation owned by a task's
/// `ExecutionContext`. Discarded automatically if the `finally` block itself aborts.
#[derive(Debug, Clone)]
pub struct PendingFinally {
    pub call_depth: usize,
    pub recovery_depth: usize,
    pub resumption: FinallyResumption,
}

use crate::vm_ikin::Ikin;
use crate::vm_iroke;

pub trait BytecodeCache: Send + Sync {
    fn get_bytecode(&self, cache_key: &str) -> Option<(u64, Bytecode)>;
    fn put_bytecode(&self, cache_key: &str, hash: u64, bytecode: &Bytecode);
}

const MAX_SNAPSHOT_BYTES: u64 = 64 * 1024 * 1024;
/// E2: Linker/module state extracted from hot IfaVM body for cache locality.
pub struct ModuleState {
    pub imported: std::collections::HashSet<String>,
    pub import_guard: crate::module_resolver::ImportGuard,
    pub resolver: crate::module_resolver::ModuleResolver,
    pub module_cache: std::collections::HashMap<String, CachedModule>,
    pub module_exports: std::collections::HashMap<String, IfaValue>,
    pub module_bytecode: std::collections::HashMap<String, Bytecode>,
    pub module_globals: std::collections::HashMap<String, GlobalState>,
    pub current_file: Option<std::path::PathBuf>,
    pub external_cache: Option<std::sync::Arc<dyn BytecodeCache>>,
}

impl Default for ModuleState {
    fn default() -> Self {
        ModuleState {
            imported: std::collections::HashSet::new(),
            import_guard: crate::module_resolver::ImportGuard::new(),
            resolver: crate::module_resolver::ModuleResolver::new(vec![]),
            module_cache: std::collections::HashMap::new(),
            module_exports: std::collections::HashMap::new(),
            module_bytecode: std::collections::HashMap::new(),
            module_globals: std::collections::HashMap::new(),
            current_file: None,
            external_cache: None,
        }
    }
}

#[derive(Clone)]
pub struct CachedModule {
    mtime: std::time::SystemTime,
    size: u64,
    bytecode: Bytecode,
    export_names: Vec<String>,
}

/// The Ifá Virtual Machine
#[derive(Serialize, Deserialize)]
pub struct IfaVM {
    /// Execution Context (State Locality)
    pub ctx: ExecutionContext,

    /// Global variables
    globals: GlobalState,
    /// Bytecode string index -> GlobalState slot.
    /// I1: Direct Vec index replaces HashMap. Populated on first access per bytecode string index.
    #[serde(skip)]
    global_string_slots: Vec<Option<usize>>,
    /// Name -> GlobalState slot. O(1) lookup for the public get_global/set_global API.
    /// Rebuilt lazily after deserialization via ensure_global_slot.
    #[serde(skip)]
    global_names_index: HashMap<String, usize>,
    /// Memory (Opon)
    pub opon: Opon,
    /// Stack capacity limit
    stack_limit: Option<usize>,
    /// Call frame capacity limit
    frame_limit: Option<usize>,
    /// Active memory directive
    pub opon_size: crate::bytecode::OponSize,
    /// Whether periodic cycle collection and suspect buffering are enabled.
    pub gc_enabled: bool,

    /// Function Registry (Standard Library)
    #[serde(skip)]
    pub registry: Option<RegistryArc<dyn OduRegistry>>,
    /// Per-VM resource handle store (replaces global REGISTRY).
    /// Arc-wrapped so background dispatch threads (storage, GPU init) can
    /// clone the pointer and register handles without borrowing the VM.
    #[serde(skip)]
    pub resource_registry: RegistryArc<ResourceRegistry>,
    /// Execution ticks (for GC/Interrupts)
    pub ticks: usize,

    /// The Sacred Nuts - Runtime Constant Pool
    pub ikin: Ikin,

    /// Async task queue (cooperative scheduler)
    #[serde(skip)]
    task_queue: VecDeque<Task>,
    /// Nesting depth inside `run_task_slice` (>0 means we are executing a spawned task).
    task_depth: usize,

    /// H2: Process-wide actor handle registry. Shared across VM + spawned actors.
    #[serde(skip)]
    pub actor_table: Arc<ActorTable>,

    /// E2: All module/linker state in one cache-friendly sub-struct.
    /// Access via `self.module.resolver`, `self.module.module_cache`, etc.
    #[serde(skip)]
    pub module: ModuleState,

    /// H2: Actor ID of this VM if executing inside an actor context
    #[serde(skip)]
    pub actor_id: Option<u64>,

    /// Spiritual Capacity/Time Limit (Ori limit)
    #[serde(skip)]
    pub ori_limit: Option<u64>,

    /// Ẹbọ Conserved Affine Fuel Budget (optional bounded execution)
    #[serde(skip)]
    pub fuel: Option<crate::ebo::FuelBudget>,

    /// Deterministic cooperative scheduler tick quantum (None = run until Yield/return)
    #[serde(skip)]
    pub task_quantum: Option<usize>,

    /// Witnessed execution log (`Record` or `Replay` mode) for `crossroads` calls
    #[serde(skip)]
    pub witness: Option<crate::witness::WitnessLog>,

    /// Set by host bridge functions marked `is_secret` so `WitnessLog` redacts the return value.
    #[serde(skip)]
    pub witness_redact_next: bool,

    /// Per-VM memoization cache for pure `ìrántí` (`memoize`) functions
    #[serde(skip)]
    pub memo_cache: std::collections::HashMap<(usize, Vec<u8>), IfaValue>,

    /// Optional line-execution tracker for `ifa test --coverage`
    #[serde(skip)]
    pub executed_lines: Option<std::collections::HashSet<usize>>,

    /// In-memory `Opon` / `Ọ̀yẹ̀kú` state checkpoints keyed by name
    #[serde(skip)]
    pub checkpoints: std::collections::HashMap<String, Vec<u8>>,

    /// Optional Phase-0 Odù domain allowlist bitmask (`1 << domain_id`) enforced by `ifa-bytecode`
    #[serde(skip)]
    pub allowed_domain_mask: Option<u32>,
}

#[derive(Clone)]
struct Task {
    func: IfaValue,
    args: Vec<IfaValue>,
    future: ifa_types::value_union::FutureCell,
    ctx: ExecutionContext,
    started: bool,
    base_depth: usize,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ExecutionContext {
    pub stack: Vec<IfaValue>,
    pub frames: Vec<CallFrame>,
    pub ip: usize,
    pub halted: bool,
    pub recovery_stack: Vec<RecoveryFrame>,
    /// Stack of (continue_ip, break_ip) for each active loop.
    /// Pushed when a loop starts (at the JumpIfFalse checking the condition),
    /// popped when the loop exits naturally or via break.
    pub loop_stack: Vec<(usize, usize)>,
    /// Per-task stack of active abnormal `finally` continuations (§12.4).
    #[serde(skip)]
    pub pending_finally: Vec<PendingFinally>,
    /// Per-task active Ẹbọ epoch IDs (innermost last).
    #[serde(default)]
    pub epoch_stack: Vec<u32>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct GlobalState {
    pub names: Vec<String>,
    pub values: Vec<Option<IfaValue>>,
}

impl Drop for IfaVM {
    fn drop(&mut self) {
        let actor_id = ifa_types::registry::get_current_actor_id().unwrap_or(0);
        let _ = self.resource_registry.close_all_for_actor(Some(actor_id));
    }
}

impl IfaVM {
    fn error_to_catch_value(error: &IfaError) -> IfaValue {
        error
            .user_value()
            .map(|v| v.thaw())
            .unwrap_or_else(|| IfaValue::str(error.to_string()))
    }

    fn find_global_slot(&self, name: &str) -> Option<usize> {
        // O(1) index first; fall back to linear scan only after deserialization
        // before any ensure_global_slot has been called for this name.
        self.global_names_index
            .get(name)
            .copied()
            .or_else(|| self.globals.names.iter().position(|n| n == name))
    }

    fn reset_global_string_slots(&mut self, string_count: usize) {
        self.global_string_slots.clear();
        self.global_string_slots.resize(string_count, None);
        // Do NOT clear global_names_index here — the name->slot mapping survives
        // across module switches; only the bytecode-index cache is invalidated.
    }

    fn ensure_global_slot(&mut self, name: &str) -> usize {
        if let Some(slot) = self.find_global_slot(name) {
            // Warm the index in case we reached here via the linear fallback.
            self.global_names_index
                .entry(name.to_string())
                .or_insert(slot);
            return slot;
        }

        let slot = self.globals.names.len();
        self.globals.names.push(name.to_string());
        self.globals.values.push(None);
        self.global_names_index.insert(name.to_string(), slot);
        slot
    }

    fn resolve_global_slot(&mut self, bytecode: &Bytecode, idx: usize) -> IfaResult<usize> {
        if idx >= bytecode.strings.len() {
            return Err(IfaError::Custom("Invalid global name index".into()));
        }

        if idx >= self.global_string_slots.len() {
            self.global_string_slots
                .resize(bytecode.strings.len(), None);
        }

        // Fast path: slot already resolved for this string index.
        if let Some(slot) = self.global_string_slots[idx] {
            return Ok(slot);
        }

        // Slow path: first access for this string index — resolve name -> slot.
        let name = bytecode
            .strings
            .get(idx)
            .ok_or(IfaError::Custom("Invalid global name index".into()))?;
        let slot = self.ensure_global_slot(name);
        self.global_string_slots[idx] = Some(slot);
        Ok(slot)
    }

    fn load_global_slot(&mut self, bytecode: &Bytecode, idx: usize) -> IfaResult<()> {
        let slot = self.resolve_global_slot(bytecode, idx)?;
        let value = self
            .globals
            .values
            .get(slot)
            .and_then(Option::as_ref)
            .cloned()
            .ok_or_else(|| IfaError::UndefinedVariable(self.globals.names[slot].clone()))?;
        if matches!(value, IfaValue::Moved) {
            return Err(IfaError::UndefinedVariable(format!(
                "Use of moved global variable '{}'",
                self.globals.names[slot]
            )));
        }
        self.push(value)
    }

    fn move_global_slot(&mut self, bytecode: &Bytecode, idx: usize) -> IfaResult<()> {
        let slot = self.resolve_global_slot(bytecode, idx)?;
        let value = self
            .globals
            .values
            .get_mut(slot)
            .and_then(|val| val.replace(IfaValue::Moved))
            .ok_or_else(|| IfaError::UndefinedVariable(self.globals.names[slot].clone()))?;
        if matches!(value, IfaValue::Moved) {
            return Err(IfaError::UndefinedVariable(format!(
                "Use of moved global variable '{}'",
                self.globals.names[slot]
            )));
        }
        self.push(value)
    }

    fn store_global_slot(&mut self, bytecode: &Bytecode, idx: usize) -> IfaResult<()> {
        let slot = self.resolve_global_slot(bytecode, idx)?;
        let value = self.pop()?;
        if slot >= self.globals.values.len() {
            return Err(IfaError::Custom("Global slot out of bounds".into()));
        }
        self.globals.values[slot] = Some(value);
        Ok(())
    }

    /// Get a global variable by name.
    pub fn get_global(&self, name: &str) -> Option<&IfaValue> {
        self.find_global_slot(name)
            .and_then(|slot| self.globals.values.get(slot))
            .and_then(Option::as_ref)
    }

    /// Get all globals
    pub fn globals(&self) -> &GlobalState {
        &self.globals
    }

    /// Set or replace a global variable.
    pub fn set_global(&mut self, name: impl Into<String>, value: IfaValue) {
        let name = name.into();
        let slot = self.ensure_global_slot(&name);
        self.globals.values[slot] = Some(value);
    }

    /// Create new VM
    pub fn new() -> Self {
        let mut module_paths = Vec::new();
        if let Ok(cwd) = std::env::current_dir() {
            module_paths.push(cwd);
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            module_paths.push(dir.join("lib"));
        }
        let mut vm = IfaVM {
            ctx: ExecutionContext {
                stack: Vec::new(),
                frames: Vec::new(),
                ip: 0,
                halted: false,
                recovery_stack: Vec::with_capacity(32),
                loop_stack: Vec::new(),
                pending_finally: Vec::new(),
                epoch_stack: Vec::new(),
            },
            globals: GlobalState::default(),
            global_string_slots: Vec::new(),
            global_names_index: HashMap::new(),
            opon: Opon::create_default(),
            stack_limit: Some(4096),
            frame_limit: Some(512),
            opon_size: crate::bytecode::OponSize::Ailopin,
            gc_enabled: true,
            registry: None,
            resource_registry: RegistryArc::new(ResourceRegistry::new()),
            ticks: 0,
            ikin: Ikin::new(),
            task_queue: VecDeque::new(),
            task_depth: 0,
            actor_table: ActorTable::new(),
            module: ModuleState {
                imported: std::collections::HashSet::new(),
                import_guard: crate::module_resolver::ImportGuard::new(),
                module_cache: std::collections::HashMap::new(),
                module_exports: std::collections::HashMap::new(),
                module_bytecode: std::collections::HashMap::new(),
                module_globals: std::collections::HashMap::new(),
                resolver: crate::module_resolver::ModuleResolver::new(module_paths),
                current_file: None,
                external_cache: None,
            },
            actor_id: None,
            ori_limit: None,
            fuel: None,
            task_quantum: None,
            witness: None,
            witness_redact_next: false,
            memo_cache: std::collections::HashMap::new(),
            executed_lines: None,
            checkpoints: std::collections::HashMap::new(),
            allowed_domain_mask: None,
        };

        // Register standard enum `RoundingMode`
        let mut rm_map = std::collections::HashMap::new();
        rm_map.insert("HalfEven".to_string(), IfaValue::str("HalfEven"));
        rm_map.insert("HalfUp".to_string(), IfaValue::str("HalfUp"));
        rm_map.insert("HalfDown".to_string(), IfaValue::str("HalfDown"));
        rm_map.insert("Floor".to_string(), IfaValue::str("Floor"));
        rm_map.insert("Ceil".to_string(), IfaValue::str("Ceil"));
        rm_map.insert("Up".to_string(), IfaValue::str("Up"));
        rm_map.insert("Down".to_string(), IfaValue::str("Down"));
        vm.set_global("RoundingMode", IfaValue::map(rm_map));

        vm
    }

    /// Attach a function registry (Standard Library)
    pub fn with_registry(mut self, registry: Box<dyn OduRegistry>) -> Self {
        self.registry = Some(RegistryArc::from(registry));
        self
    }

    /// Restrict bytecode execution to the Odù domains enabled in `allowed_domain_mask` (`1 << domain_id`).
    pub fn with_allowed_domains(mut self, allowed_domain_mask: u32) -> Self {
        self.allowed_domain_mask = Some(allowed_domain_mask);
        self
    }

    /// Set or update the Phase-0 Odù domain allowlist bitmask (`1 << domain_id`).
    pub fn set_allowed_domains(&mut self, allowed_domain_mask: u32) {
        self.allowed_domain_mask = Some(allowed_domain_mask);
    }

    /// Create a VM configured for sandboxed execution with a fixed fuel budget.
    pub fn sandboxed(fuel: u64) -> Self {
        let mut vm = Self::new();
        vm.stack_limit = Some(1024);
        vm.frame_limit = Some(128);
        vm.fuel = Some(crate::ebo::FuelBudget::new(fuel));
        vm
    }

    /// Create VM with custom Opon size
    pub fn with_opon(opon: Opon) -> Self {
        let mut module_paths = Vec::new();
        if let Ok(cwd) = std::env::current_dir() {
            module_paths.push(cwd);
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            module_paths.push(dir.join("lib"));
        }
        let mut vm = IfaVM {
            ctx: ExecutionContext {
                stack: Vec::new(),
                frames: Vec::new(),
                ip: 0,
                halted: false,
                recovery_stack: Vec::with_capacity(32),
                loop_stack: Vec::new(),
                pending_finally: Vec::new(),
                epoch_stack: Vec::new(),
            },
            globals: GlobalState::default(),
            global_string_slots: Vec::new(),
            global_names_index: HashMap::new(),
            opon,
            stack_limit: Some(4096),
            frame_limit: Some(512),
            opon_size: crate::bytecode::OponSize::Ailopin,
            gc_enabled: true,
            registry: None,
            resource_registry: RegistryArc::new(ResourceRegistry::new()),
            ticks: 0,
            ikin: Ikin::new(),
            task_queue: VecDeque::new(),
            task_depth: 0,
            actor_table: ActorTable::new(),
            module: ModuleState {
                imported: std::collections::HashSet::new(),
                import_guard: crate::module_resolver::ImportGuard::new(),
                module_cache: std::collections::HashMap::new(),
                module_exports: std::collections::HashMap::new(),
                module_bytecode: std::collections::HashMap::new(),
                module_globals: std::collections::HashMap::new(),
                resolver: crate::module_resolver::ModuleResolver::new(module_paths),
                current_file: None,
                external_cache: None,
            },
            actor_id: None,
            ori_limit: None,
            fuel: None,
            task_quantum: None,
            witness: None,
            witness_redact_next: false,
            memo_cache: std::collections::HashMap::new(),
            executed_lines: None,
            checkpoints: std::collections::HashMap::new(),
            allowed_domain_mask: None,
        };

        // Register standard enum `RoundingMode`
        let mut rm_map = std::collections::HashMap::new();
        rm_map.insert("HalfEven".to_string(), IfaValue::str("HalfEven"));
        rm_map.insert("HalfUp".to_string(), IfaValue::str("HalfUp"));
        rm_map.insert("HalfDown".to_string(), IfaValue::str("HalfDown"));
        rm_map.insert("Floor".to_string(), IfaValue::str("Floor"));
        rm_map.insert("Ceil".to_string(), IfaValue::str("Ceil"));
        rm_map.insert("Up".to_string(), IfaValue::str("Up"));
        rm_map.insert("Down".to_string(), IfaValue::str("Down"));
        vm.set_global("RoundingMode", IfaValue::map(rm_map));

        vm
    }

    /// Create VM with custom file path (for module resolution)
    pub fn with_file(file: impl AsRef<std::path::Path>) -> Self {
        let mut vm = Self::new();
        let path = file.as_ref().to_path_buf();
        let mut resolver = crate::module_resolver::ModuleResolver::from_entry_file(&path);
        for existing in &vm.module.resolver.search_paths {
            resolver.add_search_path(existing.clone());
        }
        vm.module.resolver = resolver;
        vm.module.current_file = Some(path);
        vm
    }

    // =========================================================================
    // PERSISTENT STATE (SNAPSHOTS)
    // =========================================================================

    /// Create a binary snapshot of the VM state.
    /// Requires the original Bytecode to stamp the snapshot with an execution hash.
    pub fn snapshot(&self, bytecode: &Bytecode) -> IfaResult<Vec<u8>> {
        bincode::serialize(&(bytecode.hash(), self))
            .map_err(|e| IfaError::Custom(format!("Snapshot failed: {}", e)))
    }

    /// Create a JSON snapshot of the VM state (Inspection only)
    pub fn snapshot_json(&self) -> IfaResult<String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| IfaError::Custom(format!("JSON snapshot failed: {}", e)))
    }

    /// Resume VM execution from a binary snapshot.
    /// The `bytecode` provided MUST exactly match the bytecode that was executing when snapshotted.
    pub fn resume(snapshot: &[u8], bytecode: &Bytecode) -> IfaResult<Self> {
        let opts = bincode::DefaultOptions::new()
            .with_limit(MAX_SNAPSHOT_BYTES)
            .with_fixint_encoding()
            .allow_trailing_bytes();
        let (saved_hash, mut vm): (u64, IfaVM) = opts
            .deserialize(snapshot)
            .map_err(|e| IfaError::Custom(format!("Corrupted snapshot: {}", e)))?;

        if saved_hash != bytecode.hash() {
            return Err(IfaError::Custom(
                "InvalidSnapshot: The bytecode provided does not match the active bytecode at the time of the snapshot. Resuming would cause a VM segfault.".to_string()
            ));
        }

        vm.ikin.rebuild_bytecode_mapping(bytecode)?;

        Ok(vm)
    }

    // =========================================================================
    // STACK OPERATIONS
    // =========================================================================

    /// Push value onto stack
    #[inline(always)]
    pub fn push(&mut self, value: IfaValue) -> IfaResult<()> {
        if let Some(limit) = self.stack_limit
            && self.ctx.stack.len() >= limit
        {
            return Err(IfaError::StackOverflow {
                limit,
                directive: self.opon_size,
            });
        }
        self.ctx.stack.push(value);
        Ok(())
    }

    /// Allocate a value in the current task's active epoch (or static memory if none)
    /// and return an opaque `IfaValue::Ptr`. Rejects storing a `Ptr` into `Opon`.
    pub fn opon_alloc_ptr(&mut self, value: IfaValue) -> IfaResult<IfaValue> {
        if matches!(value, IfaValue::Ptr(_)) {
            return Err(IfaError::Runtime(
                "Cannot store Ptr into Opon memory (second-class pointer rule)".into(),
            ));
        }
        let epoch_id = self.ctx.epoch_stack.last().copied();
        let (id, offset) = self
            .opon
            .allocate_in_epoch(epoch_id, value)
            .map_err(|e| IfaError::Runtime(e.to_string()))?;
        Ok(IfaValue::ptr(id, offset))
    }

    fn load_ptr(&self, ptr: IfaValue) -> IfaResult<IfaValue> {
        match ptr {
            IfaValue::Ptr(p) => {
                if p.epoch_id == 0 && p.offset >= 0x4000_0000 {
                    Ok(IfaValue::int(0))
                } else {
                    self.opon
                        .get_in_epoch(p.epoch_id, p.offset)
                        .cloned()
                        .ok_or_else(|| {
                            IfaError::Runtime(format!(
                                "Dangling or out-of-bounds pointer <ptr:{}:{}>",
                                p.epoch_id, p.offset
                            ))
                        })
                }
            }
            _ => Err(IfaError::TypeError {
                expected: "Ptr".into(),
                got: ptr.type_name().into(),
            }),
        }
    }

    fn store_ptr(&mut self, ptr: IfaValue, val: IfaValue) -> IfaResult<()> {
        if matches!(val, IfaValue::Ptr(_)) {
            return Err(IfaError::Runtime(
                "Cannot store Ptr into Opon memory (second-class pointer rule)".into(),
            ));
        }
        match ptr {
            IfaValue::Ptr(p) => {
                if p.epoch_id == 0 && p.offset >= 0x4000_0000 {
                    self.opon.record("MMIO", "write", &val);
                    Ok(())
                } else {
                    self.opon
                        .try_set_in_epoch(p.epoch_id, p.offset, val)
                        .map_err(|e| IfaError::Runtime(e.to_string()))
                }
            }
            _ => Err(IfaError::TypeError {
                expected: "Ptr".into(),
                got: ptr.type_name().into(),
            }),
        }
    }

    /// Push CallFrame onto execution stack
    pub fn push_frame(&mut self, mut frame: CallFrame) -> IfaResult<()> {
        if let Some(limit) = self.frame_limit
            && self.ctx.frames.len() >= limit
        {
            return Err(IfaError::StackOverflow {
                limit,
                directive: self.opon_size,
            });
        }
        frame.epoch_depth = self.ctx.epoch_stack.len();
        self.ctx.frames.push(frame);
        Ok(())
    }

    /// Promote any `IfaValue::Resource` tokens reachable from `val` into `target_scope`
    /// so returned handles survive an unwinding Ẹbọ epoch.
    fn promote_returned_resources(val: &IfaValue, target_scope: u64, registry: &ResourceRegistry) {
        match val {
            IfaValue::Resource(tok) => {
                let _ = registry.move_to_scope(**tok, target_scope);
            }
            IfaValue::List(items) => {
                for item in items.borrow().iter() {
                    Self::promote_returned_resources(item, target_scope, registry);
                }
            }
            IfaValue::Map(map) => {
                for v in map.borrow().values() {
                    Self::promote_returned_resources(v, target_scope, registry);
                }
            }
            _ => {}
        }
    }

    /// Sync thread-local reactive cleanup target with the current task's innermost epoch.
    fn sync_active_epoch_cleanups(&self) {
        let active_epoch = self.ctx.epoch_stack.last().copied();
        ifa_types::registry::set_current_epoch_id(active_epoch.unwrap_or(0) as u64);
        let cleanups =
            active_epoch.and_then(|id| self.opon.get_epoch(id).map(|e| e.cleanups.clone()));
        crate::idahun::ACTIVE_EPOCH_CLEANUPS.with(|cell| {
            *cell.borrow_mut() = cleanups;
        });
    }

    /// Unwind active Ẹbọ epochs for the current task down to `target_depth` (LIFO).
    fn unwind_epochs_to(&mut self, target_depth: usize) -> IfaResult<()> {
        let mut first_err: Option<IfaError> = None;
        while self.ctx.epoch_stack.len() > target_depth {
            let epoch_id = self.ctx.epoch_stack.pop().unwrap();
            let _ = self.resource_registry.close_scope(epoch_id as u64);
            if let Err(e) = self.opon.end_epoch_id(epoch_id)
                && first_err.is_none()
            {
                first_err = Some(IfaError::Runtime(format!("Ẹbọ epoch error: {}", e)));
            }
        }
        self.sync_active_epoch_cleanups();
        match first_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// Pop value from stack
    #[inline(always)]
    pub fn pop(&mut self) -> IfaResult<IfaValue> {
        self.ctx.stack.pop().ok_or(IfaError::StackUnderflow)
    }

    /// Peek at top of stack
    pub fn peek(&self) -> IfaResult<&IfaValue> {
        self.ctx.stack.last().ok_or(IfaError::StackUnderflow)
    }

    /// Build a structured call stack from innermost frame (`index 0`) to `<main>`.
    pub fn stack_trace(&self, bytecode: &Bytecode) -> Vec<StackFrameInfo> {
        let n = self.ctx.frames.len();
        let mut trace = Vec::with_capacity(n + 1);

        let resolve_fn = |frame: &CallFrame| -> (String, usize) {
            match frame.fn_data.as_deref() {
                Some(fd) if !fd.name.is_empty() => (fd.name.clone(), fd.start_ip),
                Some(fd) => ("<anonymous>".to_string(), fd.start_ip),
                None => ("<anonymous>".to_string(), 0),
            }
        };

        if n == 0 {
            trace.push(StackFrameInfo {
                name: "<main>".to_string(),
                source_name: bytecode.source_name.clone(),
                line: bytecode.get_line(self.ctx.ip).unwrap_or(1),
                ip: self.ctx.ip,
                fn_start_ip: 0,
                base_ptr: 0,
                closure_env: None,
            });
            return trace;
        }

        let top = &self.ctx.frames[n - 1];
        let (top_name, top_start_ip) = resolve_fn(top);
        trace.push(StackFrameInfo {
            name: top_name,
            source_name: bytecode.source_name.clone(),
            line: bytecode.get_line(self.ctx.ip).unwrap_or(1),
            ip: self.ctx.ip,
            fn_start_ip: top_start_ip,
            base_ptr: top.base_ptr,
            closure_env: top.closure_env.clone(),
        });

        for k in (0..n - 1).rev() {
            let callee = &self.ctx.frames[k + 1];
            let cur = &self.ctx.frames[k];
            let call_ip = callee.return_addr.saturating_sub(1);
            let (cur_name, cur_start_ip) = resolve_fn(cur);
            trace.push(StackFrameInfo {
                name: cur_name,
                source_name: bytecode.source_name.clone(),
                line: bytecode.get_line(call_ip).unwrap_or(1),
                ip: call_ip,
                fn_start_ip: cur_start_ip,
                base_ptr: cur.base_ptr,
                closure_env: cur.closure_env.clone(),
            });
        }

        let first_callee = &self.ctx.frames[0];
        let main_call_ip = first_callee.return_addr.saturating_sub(1);
        trace.push(StackFrameInfo {
            name: "<main>".to_string(),
            source_name: bytecode.source_name.clone(),
            line: bytecode.get_line(main_call_ip).unwrap_or(1),
            ip: main_call_ip,
            fn_start_ip: 0,
            base_ptr: 0,
            closure_env: None,
        });

        trace
    }

    /// Render a human-readable multi-frame stack trace for diagnostics.
    pub fn format_backtrace(&self, bytecode: &Bytecode) -> String {
        let frames = self.stack_trace(bytecode);
        let mut out = String::new();
        for (idx, f) in frames.iter().enumerate() {
            if idx > 0 {
                out.push('\n');
            }
            out.push_str(&format!("  at {} ({}:{})", f.name, f.source_name, f.line));
        }
        out
    }

    /// Execute a single instruction step, routing recoverable errors through `Ọ̀kànràn` (`try`/`catch`).
    pub fn step_with_recovery(&mut self, bytecode: &Bytecode) -> IfaResult<()> {
        if self.global_string_slots.len() != bytecode.strings.len() {
            self.reset_global_string_slots(bytecode.strings.len());
        }
        let prev_ip = self.ctx.ip;
        match self.step(bytecode) {
            Ok(()) => Ok(()),
            Err(IfaError::Yielded) => Ok(()),
            Err(e) => {
                if self.attempt_recovery(&e)? {
                    Ok(())
                } else {
                    self.ctx.ip = prev_ip;
                    Err(e)
                }
            }
        }
    }

    // /// Pop an integer from the stack

    // =========================================================================
    // BYTECODE EXECUTION
    // =========================================================================

    /// Execute bytecode
    pub fn execute(&mut self, bytecode: &Bytecode) -> IfaResult<IfaValue> {
        // Phase 0: Validate bytecode integrity (boundaries, jumps, frame slots, and stack depths)
        if self.ctx.stack.is_empty() {
            ifa_bytecode::validate_stack_depths(&bytecode.code, &bytecode.fn_frames)
        } else {
            ifa_bytecode::validate_bytecode_frames(&bytecode.code, &bytecode.fn_frames)
        }
        .map_err(|e| IfaError::Compile(format!("Invalid Bytecode: {:?}", e)))?;

        // Phase 0b: An effectful program needs an attached capability policy.
        // `IfaVM::new()` attaches none; the CLI always does. Failing closed
        // here stops a library embedder from silently bypassing `Ofun`.
        if self.registry.is_none() {
            let needs_authority = ifa_bytecode::any_opcode(&bytecode.code, |op| {
                ifa_types::domain::OduDomain::classify_effect(op)
                    .is_some_and(|domain| !domain.is_internal_effect())
            })
            .map_err(|e| IfaError::Compile(format!("Invalid Bytecode: {:?}", e)))?;

            if needs_authority {
                return Err(IfaError::PermissionDenied(
                    "effectful bytecode executed without an OduRegistry: no capability policy attached"
                        .into(),
                ));
            }
        }

        // Phase 0c: If an explicit Odù domain allowlist is configured, reject disallowed
        // CallOdu / CallOduFast instructions before executing any bytecode.
        if let Some(allowed_mask) = self.allowed_domain_mask {
            ifa_bytecode::validate_bytecode_capabilities(&bytecode.code, allowed_mask).map_err(
                |_| {
                    IfaError::PermissionDenied(
                        "bytecode invokes an Odù domain outside allowed_domain_mask".into(),
                    )
                },
            )?;
        }

        self.set_current_file_from_source(&bytecode.source_name);
        if let Some(ref registry) = self.registry {
            for &(src, dst) in &bytecode.taboos {
                registry.register_taboo(src, dst);
            }
        }
        self.ctx.ip = 0;
        self.ctx.halted = false;
        self.task_queue.clear();
        self.reset_global_string_slots(bytecode.strings.len());

        // Phase 1: Consult the Nuts (Load Constants)
        self.ikin.load_from_bytecode(bytecode)?;

        let (stack_cap, frame_cap) = bytecode.opon_size.limits();
        self.stack_limit = stack_cap;
        self.frame_limit = frame_cap;
        self.opon_size = bytecode.opon_size;

        if let Some(cap) = stack_cap
            && self.ctx.stack.capacity() < cap
        {
            self.ctx.stack.reserve(cap - self.ctx.stack.len());
        }

        self.resume_execution(bytecode)
    }

    /// Execute bytecode to completion, automatically resuming if execution yields (e.g. coroutines / jowo)
    /// and draining any spawned async `task_queue` tasks before returning.
    pub fn execute_to_completion(&mut self, bytecode: &Bytecode) -> IfaResult<IfaValue> {
        let val = match self.execute(bytecode) {
            Ok(val) => val,
            Err(IfaError::Yielded) => loop {
                #[cfg(feature = "std")]
                std::thread::yield_now();
                match self.resume_execution(bytecode) {
                    Ok(val) => break val,
                    Err(IfaError::Yielded) => continue,
                    Err(err) => return Err(err),
                }
            },
            Err(err) => return Err(err),
        };

        let mut stalled_polls: usize = 0;
        loop {
            let seen_gen = ifa_types::value_union::native_future_generation();
            let before_len = self.task_queue.len();
            match self.poll_one_task(bytecode) {
                Ok(true) => {
                    if self.task_queue.len() < before_len {
                        stalled_polls = 0;
                    } else {
                        stalled_polls += 1;
                        if stalled_polls >= self.task_queue.len().max(1) {
                            stalled_polls = 0;
                            #[cfg(not(target_arch = "wasm32"))]
                            ifa_types::value_union::wait_native_future_since(
                                seen_gen,
                                Some(std::time::Duration::from_millis(2)),
                            );
                        }
                    }
                    continue;
                }
                Ok(false) => break,
                Err(IfaError::Yielded) => {
                    #[cfg(feature = "std")]
                    std::thread::yield_now();
                    continue;
                }
                Err(err) => return Err(err),
            }
        }
        Ok(val)
    }

    fn set_current_file_from_source(&mut self, source_name: &str) {
        let path = std::path::Path::new(source_name);
        if path.exists() {
            if let Some(parent) = path.parent()
                && !self
                    .module
                    .resolver
                    .search_paths
                    .iter()
                    .any(|p| p == parent)
            {
                self.module
                    .resolver
                    .search_paths
                    .insert(0, parent.to_path_buf());
            }
            self.module.current_file = Some(path.to_path_buf());
        }
    }

    fn module_fn_marker(module_key: &str, name: &str) -> String {
        format!("__module_fn__:{}:{}", module_key, name)
    }

    fn export_value_for_import(module_key: &str, name: &str, value: &IfaValue) -> IfaValue {
        match value {
            IfaValue::Fn(_) | IfaValue::Closure(_) => {
                IfaValue::str(Self::module_fn_marker(module_key, name))
            }
            other => other.clone(),
        }
    }

    fn invoke_module_function(
        &mut self,
        module_key: &str,
        function_name: &str,
        args: Vec<IfaValue>,
    ) -> IfaResult<IfaValue> {
        let bytecode = self
            .module
            .module_bytecode
            .get(module_key)
            .cloned()
            .ok_or_else(|| {
                IfaError::Runtime(format!("Module bytecode missing for '{}'", module_key))
            })?;
        let module_globals = self
            .module
            .module_globals
            .get(module_key)
            .cloned()
            .ok_or_else(|| {
                IfaError::Runtime(format!("Module state missing for '{}'", module_key))
            })?;
        let func_slot = module_globals
            .names
            .iter()
            .position(|name| name == function_name)
            .ok_or_else(|| IfaError::UndefinedVariable(function_name.to_string()))?;
        let func = module_globals
            .values
            .get(func_slot)
            .and_then(Option::as_ref)
            .cloned()
            .ok_or_else(|| IfaError::UndefinedVariable(function_name.to_string()))?;

        let saved_ip = self.ctx.ip;
        let saved_halted = self.ctx.halted;
        let saved_stack_len = self.ctx.stack.len();
        let saved_frames_len = self.ctx.frames.len();
        let saved_recovery_len = self.ctx.recovery_stack.len();
        let saved_limits = (self.stack_limit, self.frame_limit, self.opon_size);
        let saved_ikin_mapping = self.ikin.take_mapping();
        let saved_globals = std::mem::replace(&mut self.globals, module_globals);
        self.reset_global_string_slots(bytecode.strings.len());

        let result = (|| {
            self.ctx.halted = false;
            self.ikin.load_from_bytecode(&bytecode)?;
            let (stack_cap, frame_cap) = bytecode.opon_size.limits();
            self.stack_limit = stack_cap;
            self.frame_limit = frame_cap;
            self.opon_size = bytecode.opon_size;
            let return_addr = bytecode.code.len();
            self.ctx.ip = return_addr;
            let arg_count = args.len();
            for arg in args {
                self.push(arg)?;
            }
            let return_sp = self.ctx.stack.len() - arg_count;
            self.call_value(func, arg_count, return_sp, false, Some(&bytecode))?;
            self.resume_execution(&bytecode)
        })();

        let updated_module_globals = self.globals.clone();
        self.globals = saved_globals;
        self.global_string_slots.clear();
        self.global_names_index.clear();
        self.module
            .module_globals
            .insert(module_key.to_string(), updated_module_globals);
        self.ctx.stack.truncate(saved_stack_len);
        self.ctx.frames.truncate(saved_frames_len);
        self.ctx.recovery_stack.truncate(saved_recovery_len);
        self.stack_limit = saved_limits.0;
        self.frame_limit = saved_limits.1;
        self.opon_size = saved_limits.2;
        self.ikin.restore_mapping(saved_ikin_mapping);
        self.ctx.ip = saved_ip;
        self.ctx.halted = saved_halted;

        result
    }

    fn import_module(&mut self, path: &str) -> IfaResult<IfaValue> {
        let module_key = path.replace('\\', "/");

        if module_key.starts_with("std.") || module_key.starts_with("std/") {
            if let Some(registry) = &self.registry {
                return registry.import(&module_key);
            }
            return Err(IfaError::RegistryNotAttached(
                "Standard library registry not attached".into(),
            ));
        }

        // Circular import detection using unified guard
        self.module.import_guard.enter(&module_key)?;

        let resolved = self.module.resolver.resolve(&module_key)?;
        let file_path = resolved.path;
        let is_ifab = resolved.is_binary;

        let cache_key = file_path.to_string_lossy().to_string();
        let mut cached_mtime_before = None;
        let mut cached_size_before = None;
        if let Some(cached) = self.module.module_cache.get(&cache_key) {
            cached_mtime_before = Some(cached.mtime);
            cached_size_before = Some(cached.size);
        }

        let (bytecode, export_names) = if is_ifab {
            let metadata = std::fs::metadata(&file_path).map_err(|e| {
                IfaError::IoError(format!(
                    "Cannot read module metadata '{}': {}",
                    module_key, e
                ))
            })?;
            let mtime = metadata
                .modified()
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            let size = metadata.len();

            if let Some(cached) = self.module.module_cache.get(&cache_key) {
                if cached.mtime == mtime && cached.size == size {
                    (cached.bytecode.clone(), cached.export_names.clone())
                } else {
                    let bytes = std::fs::read(&file_path).map_err(|e| {
                        IfaError::IoError(format!("Cannot read module '{}': {}", module_key, e))
                    })?;
                    let bc = Bytecode::from_bytes(&bytes)?;
                    let exports = bc.exports.clone();
                    self.module.module_cache.insert(
                        cache_key.clone(),
                        CachedModule {
                            mtime,
                            size,
                            bytecode: bc.clone(),
                            export_names: exports.clone(),
                        },
                    );
                    (bc, exports)
                }
            } else {
                let bytes = std::fs::read(&file_path).map_err(|e| {
                    IfaError::IoError(format!("Cannot read module '{}': {}", module_key, e))
                })?;
                let bc = Bytecode::from_bytes(&bytes)?;
                let exports = bc.exports.clone();
                self.module.module_cache.insert(
                    cache_key.clone(),
                    CachedModule {
                        mtime,
                        size,
                        bytecode: bc.clone(),
                        export_names: exports.clone(),
                    },
                );
                (bc, exports)
            }
        } else {
            #[cfg(feature = "compiler")]
            {
                let metadata = std::fs::metadata(&file_path).map_err(|e| {
                    IfaError::IoError(format!(
                        "Cannot read module metadata '{}': {}",
                        module_key, e
                    ))
                })?;
                let mtime = metadata
                    .modified()
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                let size = metadata.len();

                if let Some(cached) = self.module.module_cache.get(&cache_key) {
                    if cached.mtime == mtime && cached.size == size {
                        (cached.bytecode.clone(), cached.export_names.clone())
                    } else {
                        let source = std::fs::read_to_string(&file_path).map_err(|e| {
                            IfaError::IoError(format!("Cannot read module '{}': {}", module_key, e))
                        })?;
                        let program = ifa_parser::parse(&source).map_err(|e| {
                            IfaError::Runtime(format!(
                                "Parse error in module '{}': {}",
                                module_key, e
                            ))
                        })?;
                        let export_names = collect_exports_vm(&program);
                        let compiler =
                            ifa_compiler::Compiler::new(file_path.to_string_lossy().as_ref());
                        let bytecode = compiler.compile(&program)?;
                        self.module.module_cache.insert(
                            cache_key.clone(),
                            CachedModule {
                                mtime,
                                size,
                                bytecode: bytecode.clone(),
                                export_names: export_names.clone(),
                            },
                        );
                        (bytecode, export_names)
                    }
                } else {
                    let source = std::fs::read_to_string(&file_path).map_err(|e| {
                        IfaError::IoError(format!("Cannot read module '{}': {}", module_key, e))
                    })?;
                    let program = ifa_parser::parse(&source).map_err(|e| {
                        IfaError::Runtime(format!("Parse error in module '{}': {}", module_key, e))
                    })?;
                    let export_names = collect_exports_vm(&program);
                    let compiler =
                        ifa_compiler::Compiler::new(file_path.to_string_lossy().as_ref());
                    let bytecode = compiler.compile(&program)?;
                    self.module.module_cache.insert(
                        cache_key.clone(),
                        CachedModule {
                            mtime,
                            size,
                            bytecode: bytecode.clone(),
                            export_names: export_names.clone(),
                        },
                    );
                    (bytecode, export_names)
                }
            }
            #[cfg(not(feature = "compiler"))]
            {
                return Err(IfaError::Runtime(format!(
                    "Cannot load source module '{}': compiler feature is disabled in this build",
                    module_key
                )));
            }
        };

        let metadata_matches = if let Some(cached) = self.module.module_cache.get(&cache_key) {
            Some(cached.mtime) == cached_mtime_before && Some(cached.size) == cached_size_before
        } else {
            false
        };

        if self.module.imported.contains(&module_key)
            && metadata_matches
            && let Some(exports) = self.module.module_exports.get(&module_key)
        {
            self.module.import_guard.exit(&module_key);
            return Ok(exports.clone());
        }

        let prev_file = self.module.current_file.take();
        let prev_paths = self.module.resolver.search_paths.clone();
        if let Some(parent) = file_path.parent()
            && !self
                .module
                .resolver
                .search_paths
                .iter()
                .any(|p| p == parent)
        {
            self.module
                .resolver
                .search_paths
                .insert(0, parent.to_path_buf());
        }
        self.module.current_file = Some(file_path.clone());

        let prev_globals = std::mem::take(&mut self.globals);
        self.globals = GlobalState::default();
        self.global_string_slots.clear();
        self.global_names_index.clear();
        let result = self.execute_module(&bytecode);

        let mut exports = std::collections::HashMap::new();
        if result.is_ok() {
            for name in export_names {
                if let Some(val) = self.get_global(&name).cloned() {
                    let export_val = Self::export_value_for_import(&module_key, &name, &val);
                    exports.insert(name.to_string(), export_val);
                }
            }
        }
        let exports_val = IfaValue::map(exports);
        let module_globals = self.globals.clone();

        self.module.current_file = prev_file;
        self.module.resolver.search_paths = prev_paths;
        self.globals = prev_globals;
        self.global_string_slots.clear();
        self.global_names_index.clear();

        self.module.import_guard.exit(&module_key);
        if result.is_ok() {
            self.module.imported.insert(module_key.clone());
            self.module
                .module_exports
                .insert(module_key.clone(), exports_val.clone());
            self.module
                .module_bytecode
                .insert(module_key.clone(), bytecode.clone());
            self.module
                .module_globals
                .insert(module_key.clone(), module_globals);
            // Note: module_cache was already updated during bytecode loading above.
        }
        result.map(|_| exports_val)
    }

    fn execute_module(&mut self, bytecode: &Bytecode) -> IfaResult<()> {
        let saved_ip = self.ctx.ip;
        let saved_halted = self.ctx.halted;
        let saved_stack_len = self.ctx.stack.len();
        let saved_frames_len = self.ctx.frames.len();
        let saved_recovery_len = self.ctx.recovery_stack.len();
        let saved_limits = (self.stack_limit, self.frame_limit, self.opon_size);
        let saved_ikin_mapping = self.ikin.take_mapping();

        let result = (|| {
            self.ctx.ip = 0;
            self.ctx.halted = false;
            self.ikin.load_from_bytecode(bytecode)?;
            let (stack_cap, frame_cap) = bytecode.opon_size.limits();
            self.stack_limit = stack_cap;
            self.frame_limit = frame_cap;
            self.opon_size = bytecode.opon_size;

            Self::profile_with_ori(&bytecode.source_name, self.ori_limit, || {
                self.resume_execution(bytecode).map(|_| ())
            })
        })();

        self.ctx.stack.truncate(saved_stack_len);
        self.ctx.frames.truncate(saved_frames_len);
        self.ctx.recovery_stack.truncate(saved_recovery_len);
        self.stack_limit = saved_limits.0;
        self.frame_limit = saved_limits.1;
        self.opon_size = saved_limits.2;
        self.ikin.restore_mapping(saved_ikin_mapping);
        self.ctx.ip = saved_ip;
        self.ctx.halted = saved_halted;

        result
    }

    /// Push a resolved host value onto the operand stack before calling [`Self::resume_execution`].
    pub fn push_resume_value(&mut self, value: IfaValue) -> IfaResult<()> {
        self.push(value)
    }

    /// Record a completed async/yielded crossroads call in `WitnessLog` before resuming.
    pub fn record_yielded_witness(
        &mut self,
        domain_id: u8,
        method_name: &str,
        args: &[IfaValue],
        result: &IfaValue,
        redact: bool,
    ) -> IfaResult<()> {
        let ticks = self.ticks;
        if let Some(ref mut witness) = self.witness {
            let redacted = Self::redact_witness_args(domain_id, method_name, args.to_vec());
            witness.record_event_with_redaction(
                ticks,
                domain_id,
                method_name,
                &redacted,
                result,
                redact,
            )?;
        }
        Ok(())
    }

    /// Resume bytecode execution from current instruction pointer
    pub fn resume_execution(&mut self, bytecode: &Bytecode) -> IfaResult<IfaValue> {
        self.ctx.halted = false;
        if self.global_string_slots.len() != bytecode.strings.len() {
            self.reset_global_string_slots(bytecode.strings.len());
        }

        let mut ip = self.ctx.ip;
        let mut base_ptr = self.current_base_ptr();
        while !self.ctx.halted && ip < bytecode.code.len() {
            if let Err(e) = self.step_with_ip_base(bytecode, &mut ip, &mut base_ptr) {
                self.ctx.ip = ip;
                if matches!(e, IfaError::Yielded) {
                    return Err(e);
                }

                // The Shield of Ọ̀kànràn: Attempt recovery before crashing
                // Pass reference to avoid cloning unless we actually recover
                if self.attempt_recovery(&e)? {
                    #[cfg(debug_assertions)]
                    self.debug_assert_strict_state();
                    ip = self.ctx.ip;
                    base_ptr = self.current_base_ptr();
                    continue;
                }
                let _ = self.unwind_epochs_to(0);
                self.ctx.ip = ip;

                let enriched_error = if let Some(line) = bytecode.get_line(ip) {
                    let err_str = e.to_string();
                    if err_str.contains(" [at ") {
                        e
                    } else {
                        let loc = format!(" [at {}:{}]", bytecode.source_name, line);
                        match e {
                            IfaError::Runtime(msg) => IfaError::Runtime(format!("{}{}", msg, loc)),
                            IfaError::TypeError { expected, got } => IfaError::TypeError {
                                expected,
                                got: format!("{} {}", got, loc),
                            },
                            IfaError::ArityMismatch { expected, got } => IfaError::Custom(format!(
                                "Arity mismatch: expected {} arguments, got {}{}",
                                expected, got, loc
                            )),
                            IfaError::DivisionByZero(msg) => {
                                IfaError::DivisionByZero(format!("{}{}", msg, loc))
                            }
                            IfaError::Overflow(msg) => {
                                IfaError::Overflow(format!("{}{}", msg, loc))
                            }
                            IfaError::Underflow(msg) => {
                                IfaError::Underflow(format!("{}{}", msg, loc))
                            }
                            IfaError::FileNotFound(msg) => {
                                IfaError::FileNotFound(format!("{}{}", msg, loc))
                            }
                            IfaError::PermissionDenied(msg) => {
                                IfaError::PermissionDenied(format!("{}{}", msg, loc))
                            }
                            IfaError::IoError(msg) => IfaError::IoError(format!("{}{}", msg, loc)),
                            IfaError::ConnectionFailed(msg) => {
                                IfaError::ConnectionFailed(format!("{}{}", msg, loc))
                            }
                            IfaError::SsrfBlocked(msg) => {
                                IfaError::SsrfBlocked(format!("{}{}", msg, loc))
                            }
                            IfaError::UndefinedVariable(msg) => {
                                IfaError::UndefinedVariable(format!("{}{}", msg, loc))
                            }
                            IfaError::UndefinedFunction(msg) => {
                                IfaError::UndefinedFunction(format!("{}{}", msg, loc))
                            }
                            other => IfaError::Custom(format!("{}{}", other, loc)),
                        }
                    }
                } else {
                    e
                };
                return Err(enriched_error);
            }
            #[cfg(debug_assertions)]
            self.debug_assert_strict_state();
        }

        self.ctx.ip = ip;

        // Return top of stack or Null
        Ok(self.ctx.stack.pop().unwrap_or(IfaValue::null()))
    }

    #[cfg(debug_assertions)]
    fn debug_assert_strict_state(&self) {
        static STRICT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if !*STRICT.get_or_init(|| std::env::var_os("IFA_STRICT_STATE").is_some_and(|v| v == "1")) {
            return;
        }
        for (idx, frame) in self.ctx.recovery_stack.iter().enumerate() {
            assert!(
                frame.call_depth <= self.ctx.frames.len(),
                "IFA_STRICT_STATE violation: recovery_stack[{idx}].call_depth ({}) > frames.len() ({})",
                frame.call_depth,
                self.ctx.frames.len()
            );
            assert!(
                frame.stack_depth <= self.ctx.stack.len(),
                "IFA_STRICT_STATE violation: recovery_stack[{idx}].stack_depth ({}) > stack.len() ({})",
                frame.stack_depth,
                self.ctx.stack.len()
            );
        }
        for (idx, pf) in self.ctx.pending_finally.iter().enumerate() {
            assert!(
                pf.call_depth <= self.ctx.frames.len(),
                "IFA_STRICT_STATE violation: pending_finally[{idx}].call_depth ({}) > frames.len() ({})",
                pf.call_depth,
                self.ctx.frames.len()
            );
            assert!(
                pf.recovery_depth <= self.ctx.recovery_stack.len(),
                "IFA_STRICT_STATE violation: pending_finally[{idx}].recovery_depth ({}) > recovery_stack.len() ({})",
                pf.recovery_depth,
                self.ctx.recovery_stack.len()
            );
        }
    }

    fn swap_task_state(&mut self, task: &mut Task) {
        std::mem::swap(&mut self.ctx, &mut task.ctx);
        self.sync_active_epoch_cleanups();
    }

    fn call_value(
        &mut self,
        func: IfaValue,
        arg_count: usize,
        return_sp: usize,
        is_tail_call: bool,
        bytecode: Option<&Bytecode>,
    ) -> IfaResult<()> {
        let (fn_data, start_ip, arity, env, async_return, is_str) = match &func {
            IfaValue::Fn(data) => (
                Some(data.clone()),
                data.start_ip,
                data.arity as usize,
                None,
                data.is_async,
                false,
            ),
            IfaValue::Closure(closure) => {
                let c = closure.borrow();
                (
                    Some(c.fn_data.clone()),
                    c.fn_data.start_ip,
                    c.fn_data.arity as usize,
                    Some(c.env.clone()),
                    c.fn_data.is_async,
                    false,
                )
            }
            IfaValue::Str(_) => (None, 0, 0, None, false, true),
            _ => {
                return Err(IfaError::TypeError {
                    expected: "Function".into(),
                    got: func.type_name().into(),
                });
            }
        };

        if is_str {
            let s = match func {
                IfaValue::Str(s) => s,
                _ => unreachable!(),
            };
            if let Some((domain_id, method)) = parse_odu_fn_marker(&s) {
                if let Some(bc) = bytecode {
                    let args = self.ctx.stack.split_off(self.ctx.stack.len() - arg_count);
                    self.ctx.stack.truncate(return_sp);
                    let result = self.call_registry(domain_id, &method, args, bc)?;
                    self.push(result)?;
                    return Ok(());
                } else {
                    return Err(IfaError::Runtime(
                        "Cannot call registry without bytecode".into(),
                    ));
                }
            } else if let Some((module_key, function_name)) = parse_module_fn_marker(&s) {
                let args = self.ctx.stack.split_off(self.ctx.stack.len() - arg_count);
                self.ctx.stack.truncate(return_sp);
                let result = self.invoke_module_function(&module_key, &function_name, args)?;
                self.push(result)?;
                return Ok(());
            } else {
                return Err(IfaError::TypeError {
                    expected: "Function".into(),
                    got: "Str".into(),
                });
            }
        }

        if arg_count != arity {
            return Err(IfaError::ArityMismatch {
                expected: arity,
                got: arg_count,
            });
        }

        if async_return {
            let args = self.ctx.stack.split_off(self.ctx.stack.len() - arg_count);
            self.ctx.stack.truncate(return_sp);
            let future = self.spawn_task(func, args)?;
            if is_tail_call {
                if let Some(frame) = self.ctx.frames.pop() {
                    if self.ctx.stack.len() > frame.return_sp {
                        self.ctx.stack.truncate(frame.return_sp);
                    }
                    self.push(future)?;
                    self.ctx.ip = frame.return_addr;
                } else {
                    self.push(future)?;
                    self.ctx.halted = true;
                }
            } else {
                self.push(future)?;
            }
            return Ok(());
        }

        let memo_key = if !is_tail_call
            && !async_return
            && bytecode.is_some_and(|bc| bc.memo_fns.contains(&(start_ip as u32)))
        {
            let stack_len = self.ctx.stack.len();
            let args_slice = &self.ctx.stack[stack_len - arg_count..];
            if let Ok(key) = bincode::serialize(args_slice) {
                if let Some(cached) = self.memo_cache.get(&(start_ip, key.clone())).cloned() {
                    self.ctx.stack.truncate(return_sp);
                    self.push(cached)?;
                    return Ok(());
                }
                Some((start_ip, key))
            } else {
                None
            }
        } else {
            None
        };

        if is_tail_call {
            if let Some(frame) = self.ctx.frames.last_mut() {
                let base_ptr = frame.base_ptr;
                let stack_len = self.ctx.stack.len();

                // Shift arguments down to base_ptr
                for i in 0..arg_count {
                    self.ctx.stack[base_ptr + i] =
                        self.ctx.stack[stack_len - arg_count + i].clone();
                }
                self.ctx.stack.truncate(base_ptr + arg_count);

                frame.local_count = 0;
                frame.closure_env = env;
                frame.async_return = async_return;
                frame.fn_data = fn_data;
                frame.memo_key = None;
            } else {
                self.push_frame(CallFrame::new(
                    self.ctx.ip,
                    self.ctx.stack.len() - arg_count,
                    return_sp,
                    env,
                    async_return,
                    fn_data,
                ))?;
            }
        } else {
            let mut frame = CallFrame::new(
                self.ctx.ip,
                self.ctx.stack.len() - arg_count,
                return_sp,
                env,
                async_return,
                fn_data,
            );
            frame.memo_key = memo_key;
            self.push_frame(frame)?;
        }

        self.ctx.ip = start_ip;
        Ok(())
    }

    fn run_task_slice(
        &mut self,
        task: &mut Task,
        bytecode: &Bytecode,
    ) -> IfaResult<Option<IfaValue>> {
        self.task_depth += 1;
        let res = self.run_task_slice_inner(task, bytecode);
        self.task_depth -= 1;
        res
    }

    fn run_task_slice_inner(
        &mut self,
        task: &mut Task,
        bytecode: &Bytecode,
    ) -> IfaResult<Option<IfaValue>> {
        self.swap_task_state(task);

        if !task.started {
            task.base_depth = self.ctx.frames.len();
            // Push arguments onto the task's stack context
            let arg_count = task.args.len();
            for arg in &task.args {
                self.push(arg.clone())?;
            }
            // Call the function body directly — do NOT use call_value here.
            // call_value would see is_async=true and spawn ANOTHER task, creating
            // a recursive pending chain. The task runner is already the async context:
            // we execute the body synchronously within this task slice.
            let task_func_data = match &task.func {
                IfaValue::Fn(data) => {
                    Ok((Some(data.clone()), data.start_ip, data.arity as usize, None))
                }
                IfaValue::Closure(closure) => {
                    let c = closure.borrow();
                    Ok((
                        Some(c.fn_data.clone()),
                        c.fn_data.start_ip,
                        c.fn_data.arity as usize,
                        Some(c.env.clone()),
                    ))
                }
                other => Err(other.type_name().to_string()),
            };
            let (fn_data, start_ip, arity, env) = match task_func_data {
                Ok(data) => data,
                Err(got) => {
                    self.swap_task_state(task);
                    return Err(IfaError::TypeError {
                        expected: "Function".into(),
                        got,
                    });
                }
            };
            if arg_count != arity {
                self.swap_task_state(task);
                return Err(IfaError::ArityMismatch {
                    expected: arity,
                    got: arg_count,
                });
            }
            // async_return: false — the task runner collects the raw return value
            // and stores it in FutureState::Ready. No wrapping needed.
            let entry_sp = self.ctx.stack.len() - arg_count;
            self.push_frame(CallFrame::new(
                self.ctx.ip,
                entry_sp,
                entry_sp,
                env,
                false,
                fn_data,
            ))?;
            self.ctx.ip = start_ip;
            task.started = true;
        }

        let mut slice_steps: usize = 0;
        loop {
            if self.ctx.frames.len() == task.base_depth {
                let result = self.ctx.stack.pop().unwrap_or(IfaValue::null());
                self.swap_task_state(task);
                return Ok(Some(result));
            }
            if let Some(quantum) = self.task_quantum
                && slice_steps >= quantum
            {
                self.swap_task_state(task);
                return Ok(None);
            }

            match self.step(bytecode) {
                Ok(()) => {
                    slice_steps += 1;
                }
                Err(IfaError::Yielded) => {
                    self.swap_task_state(task);
                    return Ok(None);
                }
                Err(e) => {
                    if self.attempt_recovery(&e)? {
                        slice_steps += 1;
                        continue;
                    }
                    let _ = self.unwind_epochs_to(0);
                    self.swap_task_state(task);
                    return Err(e);
                }
            }
        }
    }

    pub(crate) fn poll_one_task(&mut self, bytecode: &Bytecode) -> IfaResult<bool> {
        let mut task = match self.task_queue.pop_front() {
            Some(t) => t,
            None => return Ok(false),
        };
        let maybe_result = self.run_task_slice(&mut task, bytecode)?;
        if let Some(result) = maybe_result {
            let mut state = task
                .future
                .write()
                .map_err(|_| IfaError::Runtime("Future lock poisoned".into()))?;
            *state = FutureState::Ready(result);
        } else {
            self.task_queue.push_back(task);
        }
        Ok(true)
    }

    pub(crate) fn await_future(
        &mut self,
        val: &IfaValue,
        bytecode: &Bytecode,
    ) -> IfaResult<IfaValue> {
        match val {
            IfaValue::Future(cell) => {
                let mut stalled_polls: usize = 0;
                loop {
                    let seen_gen = ifa_types::value_union::native_future_generation();
                    let ready = {
                        let state = cell
                            .read()
                            .map_err(|_| IfaError::Runtime("Future lock poisoned".into()))?;
                        match &*state {
                            ifa_types::value_union::FutureState::Ready(v) => Some(v.clone()),
                            ifa_types::value_union::FutureState::Pending => None,
                        }
                    };
                    if let Some(v) = ready {
                        return Ok(v);
                    }
                    if self.task_depth > 0 {
                        return Err(IfaError::Yielded);
                    }
                    let before_len = self.task_queue.len();
                    if !self.poll_one_task(bytecode)? {
                        return Err(IfaError::Runtime(
                            "Future pending with no runnable tasks".into(),
                        ));
                    }
                    if self.task_queue.len() < before_len {
                        stalled_polls = 0;
                    } else {
                        stalled_polls += 1;
                        if stalled_polls >= self.task_queue.len().max(1) {
                            stalled_polls = 0;
                            #[cfg(not(target_arch = "wasm32"))]
                            ifa_types::value_union::wait_native_future_since(
                                seen_gen,
                                Some(std::time::Duration::from_millis(2)),
                            );
                        }
                    }
                }
            }
            IfaValue::NativeFuture(cell) => {
                let mut stalled_polls: usize = 0;
                loop {
                    let seen_gen = ifa_types::value_union::native_future_generation();
                    let resolved = {
                        let state = cell
                            .read()
                            .map_err(|_| IfaError::Runtime("Native future lock poisoned".into()))?;
                        state.try_resolve()
                    };
                    if let Some(result) = resolved {
                        return result.map_err(IfaError::Runtime);
                    }
                    if self.task_depth > 0 {
                        return Err(IfaError::Yielded);
                    }
                    let before_len = self.task_queue.len();
                    if !self.poll_one_task(bytecode)? {
                        #[cfg(target_arch = "wasm32")]
                        return Err(IfaError::Yielded);
                        #[cfg(not(target_arch = "wasm32"))]
                        ifa_types::value_union::wait_native_future_since(seen_gen, None);
                    } else if self.task_queue.len() < before_len {
                        stalled_polls = 0;
                    } else {
                        stalled_polls += 1;
                        if stalled_polls >= self.task_queue.len().max(1) {
                            stalled_polls = 0;
                            #[cfg(not(target_arch = "wasm32"))]
                            ifa_types::value_union::wait_native_future_since(
                                seen_gen,
                                Some(std::time::Duration::from_millis(2)),
                            );
                        }
                    }
                }
            }
            other => Err(IfaError::TypeError {
                expected: "Future".into(),
                got: other.type_name().into(),
            }),
        }
    }

    fn charge_native_fuel(&mut self, args: &[IfaValue]) -> IfaResult<()> {
        if let Some(ref mut fuel) = self.fuel {
            let mut work: u64 = 0;
            for arg in args {
                work = work.saturating_add(match arg {
                    IfaValue::Str(s) => s.len() as u64,
                    IfaValue::List(l) => l.borrow().len() as u64,
                    IfaValue::Map(m) => m.borrow().len() as u64,
                    _ => 0,
                });
            }
            let cost = 1u64.saturating_add(work / 64);
            fuel.consume(cost)
                .map_err(|(budget, spent)| IfaError::FuelExhausted { budget, spent })?;
        }
        Ok(())
    }

    fn redact_witness_args(domain_id: u8, method: &str, mut args: Vec<IfaValue>) -> Vec<IfaValue> {
        if domain_id == 12
            && matches!(
                method,
                "request" | "ibeere" | "request_async" | "ibeere_ifarabale"
            )
            && let Some(IfaValue::Map(map_arc)) = args.get_mut(2)
        {
            let map = ifa_types::gc::IfaGc::make_mut(map_arc);
            for (k, v) in map.iter_mut() {
                if matches!(
                    k.to_ascii_lowercase().as_str(),
                    "authorization" | "cookie" | "set-cookie" | "x-api-key" | "proxy-authorization"
                ) {
                    *v = IfaValue::str("[REDACTED]");
                }
            }
        }
        args
    }

    fn call_registry(
        &mut self,
        domain_id: u8,
        method_name: &str,
        args: Vec<IfaValue>,
        bytecode: &Bytecode,
    ) -> IfaResult<IfaValue> {
        self.charge_native_fuel(&args)?;
        if let Some(ref mut witness) = self.witness
            && matches!(witness.mode, crate::witness::WitnessMode::Replay(_))
        {
            let redacted = Self::redact_witness_args(domain_id, method_name, args);
            let replayed =
                witness.next_replay_event(self.ticks, domain_id, method_name, &redacted)?;
            if let IfaValue::Str(ref msg) = replayed
                && let Some(err_msg) = msg.strip_prefix("__ERR__:")
            {
                return Err(IfaError::Runtime(err_msg.to_string()));
            }
            if let IfaValue::Result(ref payload) = replayed
                && let ResultPayload::Ibi(IfaValue::Str(msg)) = &**payload
                && let Some(err_msg) = msg.strip_prefix("__ERR__:")
            {
                return Err(IfaError::Runtime(err_msg.to_string()));
            }
            return Ok(replayed);
        }

        let Some(registry) = self.registry.clone() else {
            return Err(IfaError::RegistryNotAttached(method_name.to_string()));
        };
        let args_for_witness = if matches!(
            self.witness.as_ref().map(|w| w.mode),
            Some(crate::witness::WitnessMode::Record)
        ) {
            Some(Self::redact_witness_args(
                domain_id,
                method_name,
                args.clone(),
            ))
        } else {
            None
        };
        self.witness_redact_next = false;
        let mut ctx = VmContext { vm: self, bytecode };
        let ori_limit = ctx.vm.ori_limit;
        let result = Self::profile_with_ori(method_name, ori_limit, || {
            registry.call(domain_id, method_name, args, &mut ctx)
        });
        let redact = std::mem::take(&mut self.witness_redact_next);
        if let (Some(recorded_args), Some(witness)) = (args_for_witness, self.witness.as_mut()) {
            match &result {
                Ok(val) => {
                    witness.record_event_with_redaction(
                        self.ticks,
                        domain_id,
                        method_name,
                        &recorded_args,
                        val,
                        redact,
                    )?;
                }
                Err(ifa_types::IfaError::Yielded) => {}
                Err(err) => {
                    let err_val = IfaValue::str(format!("__ERR__:{err}"));
                    witness.record_event_with_redaction(
                        self.ticks,
                        domain_id,
                        method_name,
                        &recorded_args,
                        &err_val,
                        false,
                    )?;
                }
            }
        }
        result
    }

    /// E6: Fast path — no string pool; delegates to OduRegistry::call_fast.
    fn call_registry_fast(
        &mut self,
        domain_id: u8,
        method_id: u16,
        args: Vec<IfaValue>,
        bytecode: &Bytecode,
    ) -> IfaResult<IfaValue> {
        self.charge_native_fuel(&args)?;
        let method_label = if self.witness.is_some() {
            Some(
                ifa_types::methods::method_name_from_id(domain_id, method_id)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("#{method_id}")),
            )
        } else {
            None
        };

        if let (Some(witness), Some(label)) = (self.witness.as_mut(), method_label.as_deref())
            && matches!(witness.mode, crate::witness::WitnessMode::Replay(_))
        {
            let redacted = Self::redact_witness_args(domain_id, label, args);
            let replayed = witness.next_replay_event(self.ticks, domain_id, label, &redacted)?;
            if let IfaValue::Str(ref msg) = replayed
                && let Some(err_msg) = msg.strip_prefix("__ERR__:")
            {
                return Err(IfaError::Runtime(err_msg.to_string()));
            }
            if let IfaValue::Result(ref payload) = replayed
                && let ResultPayload::Ibi(IfaValue::Str(msg)) = &**payload
                && let Some(err_msg) = msg.strip_prefix("__ERR__:")
            {
                return Err(IfaError::Runtime(err_msg.to_string()));
            }
            return Ok(replayed);
        }

        let Some(registry) = self.registry.clone() else {
            return Err(IfaError::Custom(format!(
                "CallOduFast: no registry attached for domain_id={} method_id={:#06x}",
                domain_id, method_id
            )));
        };
        let args_for_witness = if matches!(
            self.witness.as_ref().map(|w| w.mode),
            Some(crate::witness::WitnessMode::Record)
        ) {
            Some(Self::redact_witness_args(
                domain_id,
                method_label.as_deref().unwrap_or(""),
                args.clone(),
            ))
        } else {
            None
        };
        self.witness_redact_next = false;
        let mut ctx = VmContext { vm: self, bytecode };
        let ori_limit = ctx.vm.ori_limit;
        let result = Self::profile_with_ori("fast_dispatch", ori_limit, || {
            registry.call_fast(domain_id, method_id, args, &mut ctx)
        });
        let redact = std::mem::take(&mut self.witness_redact_next);
        if let (Some(recorded_args), Some(label), Some(witness)) = (
            args_for_witness,
            method_label.as_deref(),
            self.witness.as_mut(),
        ) {
            match &result {
                Ok(val) => {
                    witness.record_event_with_redaction(
                        self.ticks,
                        domain_id,
                        label,
                        &recorded_args,
                        val,
                        redact,
                    )?;
                }
                Err(ifa_types::IfaError::Yielded) => {}
                Err(err) => {
                    let err_val = IfaValue::str(format!("__ERR__:{err}"));
                    witness.record_event_with_redaction(
                        self.ticks,
                        domain_id,
                        label,
                        &recorded_args,
                        &err_val,
                        false,
                    )?;
                }
            }
        }
        result
    }

    pub fn spawn_task(&mut self, func: IfaValue, args: Vec<IfaValue>) -> IfaResult<IfaValue> {
        if self.task_queue.len() >= 10_000 {
            return Err(IfaError::Runtime(
                "Task queue overflow (limit 10,000)".into(),
            ));
        }

        let cell = match IfaValue::future_pending() {
            IfaValue::Future(cell) => cell,
            _ => {
                return Err(IfaError::Runtime(
                    "Internal error: future_pending did not return a Future".into(),
                ));
            }
        };
        let task = Task {
            func,
            args,
            future: cell.clone(),
            ctx: ExecutionContext::default(),
            started: false,
            base_depth: 0,
        };
        self.task_queue.push_back(task);
        Ok(IfaValue::Future(cell))
    }

    /// Attempt to recover from a runtime error using the Shield of Ọ̀kànràn
    fn attempt_recovery(&mut self, error: &IfaError) -> IfaResult<bool> {
        while let Some(frame) = self.ctx.recovery_stack.pop() {
            if frame.call_depth > self.ctx.frames.len() {
                // Defensive discard of any stale RecoveryFrame deeper than active frames.
                continue;
            }

            let new_rec_len = self.ctx.recovery_stack.len();
            // Discard any pending finally continuations superseded by an error thrown
            // inside an inner `nipari` block.
            self.ctx
                .pending_finally
                .retain(|pf| (pf.call_depth, pf.recovery_depth) <= (frame.call_depth, new_rec_len));

            // If this frame already consumed its catch arm, the only remaining
            // obligation is to run its finally block before propagating outward.
            if !frame.can_catch {
                if let Some(finally_ip) = frame.finally_ip {
                    self.unwind_epochs_to(frame.epoch_depth)?;
                    if self.ctx.stack.len() > frame.stack_depth {
                        self.ctx.stack.truncate(frame.stack_depth);
                    }
                    if self.ctx.frames.len() > frame.call_depth {
                        self.ctx.frames.truncate(frame.call_depth);
                    }
                    self.ctx.pending_finally.push(PendingFinally {
                        call_depth: frame.call_depth,
                        recovery_depth: new_rec_len,
                        resumption: FinallyResumption::Propagate {
                            error: error.clone(),
                        },
                    });
                    self.ctx.ip = finally_ip;
                    return Ok(true);
                }
                continue;
            }

            // 1. Restore stacks & unwind inner epochs before entering catch
            self.unwind_epochs_to(frame.epoch_depth)?;
            if self.ctx.stack.len() > frame.stack_depth {
                self.ctx.stack.truncate(frame.stack_depth); // Drop triggers Ebo cleanup
            }
            if self.ctx.frames.len() > frame.call_depth {
                self.ctx.frames.truncate(frame.call_depth);
            }

            // 2. Convert the trapped control-flow error into the catch binding value.
            // User-thrown values must arrive unchanged; VM/runtime errors still degrade
            // to their display string until structured VM errors are introduced.
            self.push(Self::error_to_catch_value(error))?;

            // Catch has consumed the exception arm. If a finally exists, keep a
            // sentinel frame so return/throw/error from the catch still runs it.
            if frame.finally_ip.is_some() {
                self.ctx.recovery_stack.push(RecoveryFrame {
                    stack_depth: frame.stack_depth,
                    call_depth: frame.call_depth,
                    catch_ip: frame.catch_ip,
                    finally_ip: frame.finally_ip,
                    can_catch: false,
                    epoch_depth: frame.epoch_depth,
                });
            }
            self.ctx.ip = frame.catch_ip;

            return Ok(true); // Recovered
        }

        self.ctx.pending_finally.clear();
        Ok(false) // No shield found, crash
    }

    fn boxed_i64(value: &IfaValue) -> Option<i64> {
        match value {
            IfaValue::Int(i) => Some(*i),
            _ => None,
        }
    }

    /// Execute single instruction (The Step of Iroke)
    /// Attach an Ẹbọ conserved fuel budget to this VM.
    pub fn with_fuel(mut self, amount: u64) -> Self {
        self.fuel = Some(crate::ebo::FuelBudget::new(amount));
        self
    }

    /// Enable or disable periodic cycle collection for this VM and thread.
    pub fn set_gc_enabled(&mut self, enabled: bool) {
        self.gc_enabled = enabled;
        ifa_types::gc::set_gc_enabled(enabled);
    }

    /// Set or replace the Ẹbọ fuel budget on this VM.
    pub fn set_fuel(&mut self, amount: u64) {
        self.fuel = Some(crate::ebo::FuelBudget::new(amount));
    }

    /// Remaining fuel units, if a fuel budget is attached.
    pub fn remaining_fuel(&self) -> Option<u64> {
        self.fuel.as_ref().map(|f| f.remaining())
    }

    /// Set the deterministic cooperative scheduler tick quantum per task slice.
    pub fn with_task_quantum(mut self, ticks: usize) -> Self {
        self.task_quantum = Some(ticks);
        self
    }

    /// Enable witnessed recording for all `OduRegistry` (`crossroads`) calls.
    pub fn with_witness_record(mut self, bytecode: &Bytecode) -> Self {
        self.witness = Some(crate::witness::WitnessLog::record(bytecode.hash()));
        self
    }

    /// Enable witnessed recording bound to an Àṣẹ `cert_chain` SHA-256 digest.
    pub fn with_witness_record_with_authority(
        mut self,
        bytecode: &Bytecode,
        cert_chain_hash: Option<[u8; 32]>,
    ) -> Self {
        self.witness = Some(crate::witness::WitnessLog::record_with_authority(
            bytecode.hash(),
            cert_chain_hash,
        ));
        self
    }

    /// Enable deterministic witnessed replay (bypasses host `OduRegistry` calls).
    pub fn with_witness_replay(mut self, log: crate::witness::WitnessLog) -> Self {
        self.witness = Some(log);
        self
    }

    /// Borrow the witnessed execution log, if attached.
    pub fn witness_log(&self) -> Option<&crate::witness::WitnessLog> {
        self.witness.as_ref()
    }

    fn profile_with_ori<F, R>(name: &str, ori_limit_ms: Option<u64>, f: F) -> R
    where
        F: FnOnce() -> R,
    {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let start = std::time::Instant::now();
            let result = f();
            let elapsed_ms = start.elapsed().as_millis() as u64;
            if let Some(limit_ms) = ori_limit_ms
                && elapsed_ms > limit_ms
            {
                eprintln!(
                    "\n[EWO] Spiritual Exhaustion: '{}' exceeded its Orí limit (took {}ms, limit {}ms)",
                    name, elapsed_ms, limit_ms
                );
            }
            result
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (name, ori_limit_ms);
            f()
        }
    }

    /// Serialize serializable VM data globals + tick counter into a portable state blob.
    /// Top-level function bindings (`Fn`/`AstFn`/`Closure`) are skipped; non-serializable
    /// runtime handles fail loudly instead of being silently dropped.
    /// Note: this is globals/state persistence, not full `Opon` stack/frame/heap migration.
    pub fn snapshot_state(&self) -> IfaResult<Vec<u8>> {
        #[derive(serde::Serialize)]
        struct VmCheckpoint {
            ticks: u64,
            globals: Vec<(String, IfaValue)>,
        }
        let mut globals = Vec::new();
        for (k, &slot) in &self.global_names_index {
            if let Some(Some(v)) = self.globals.values.get(slot) {
                if matches!(
                    v,
                    IfaValue::Fn(_) | IfaValue::AstFn(_) | IfaValue::Closure(_)
                ) {
                    continue;
                }
                bincode::serialize(v).map_err(|e| {
                    IfaError::Runtime(format!(
                        "Oyeku checkpoint cannot serialize global '{}' ({}): {e}",
                        k,
                        v.type_name()
                    ))
                })?;
                globals.push((k.clone(), v.clone()));
            }
        }
        globals.sort_by(|a, b| a.0.cmp(&b.0));
        bincode::serialize(&VmCheckpoint {
            ticks: self.ticks as u64,
            globals,
        })
        .map_err(|e| IfaError::Runtime(format!("Checkpoint serialization failed: {e}")))
    }

    /// Restore VM data globals + tick counter from a serialized state blob.
    /// Clears post-checkpoint data globals while preserving top-level function bindings.
    pub fn restore_state(&mut self, bytes: &[u8]) -> IfaResult<()> {
        #[derive(serde::Deserialize)]
        struct VmCheckpoint {
            ticks: u64,
            globals: Vec<(String, IfaValue)>,
        }
        let cp: VmCheckpoint = bincode::deserialize(bytes)
            .map_err(|e| IfaError::Runtime(format!("Checkpoint deserialization failed: {e}")))?;
        self.ticks = cp.ticks as usize;
        let restored_keys: std::collections::HashSet<&str> =
            cp.globals.iter().map(|(k, _)| k.as_str()).collect();
        for (k, &slot) in &self.global_names_index {
            if !restored_keys.contains(k.as_str())
                && let Some(Some(v)) = self.globals.values.get(slot)
                && !matches!(
                    v,
                    IfaValue::Fn(_) | IfaValue::AstFn(_) | IfaValue::Closure(_)
                )
            {
                self.globals.values[slot] = None;
            }
        }
        for (k, v) in cp.globals {
            self.set_global(k, v);
        }
        Ok(())
    }

    pub fn enable_coverage(&mut self) {
        self.executed_lines = Some(std::collections::HashSet::new());
    }

    pub fn coverage_lines(&self) -> Option<&std::collections::HashSet<usize>> {
        self.executed_lines.as_ref()
    }

    #[inline(always)]
    fn current_base_ptr(&self) -> usize {
        self.ctx.frames.last().map(|f| f.base_ptr).unwrap_or(0)
    }

    pub fn step(&mut self, bytecode: &Bytecode) -> IfaResult<()> {
        let mut ip = self.ctx.ip;
        let mut base_ptr = self.current_base_ptr();
        let res = self.step_with_ip_base(bytecode, &mut ip, &mut base_ptr);
        self.ctx.ip = ip;
        res
    }

    #[inline(always)]
    fn step_with_ip_base(
        &mut self,
        bytecode: &Bytecode,
        ip: &mut usize,
        base_ptr: &mut usize,
    ) -> IfaResult<()> {
        if let Some(ref mut lines) = self.executed_lines
            && let Some(line) = bytecode.get_line(*ip)
        {
            lines.insert(line as usize);
        }
        let opcode = vm_iroke::tap_at(self, bytecode, ip)?;

        // OduDomain Capability Enforcement for effectful opcodes bypassing CallOdu
        if let Some(id) = ifa_types::domain::EFFECT_DISPATCH_TABLE[opcode as usize]
            && let Some(registry) = &self.registry
        {
            registry.check_effect(id)?;
        }

        match opcode {
            OpCode::PushNull => self.push(IfaValue::null())?,
            OpCode::PushTrue => self.push(IfaValue::bool(true))?,
            OpCode::PushFalse => self.push(IfaValue::bool(false))?,
            OpCode::PushList => self.push(IfaValue::list(Vec::new()))?,
            OpCode::PushMap => self.push(IfaValue::map(HashMap::new()))?,
            OpCode::PushInt => {
                let value = Self::read_i64_at(bytecode, ip)?;
                self.push(IfaValue::int(value))?;
            }
            OpCode::PushFloat => {
                let value = Self::read_f64_at(bytecode, ip)?;
                self.push(IfaValue::float(value))?;
            }
            OpCode::PushStr => {
                let idx = Self::read_u16_at(bytecode, ip)? as usize;
                let arc = self.ikin.consult_string(idx).ok_or_else(|| {
                    IfaError::Custom("Invalid string constant index in Ikin".into())
                })?;
                self.push(IfaValue::Str(Box::new(arc.to_string())))?;
            }
            OpCode::Pop => {
                self.pop()?;
            }
            OpCode::Dup => {
                let value = self.peek()?.clone();
                self.push(value)?;
            }
            OpCode::Swap => {
                let len = self.ctx.stack.len();
                if len < 2 {
                    return Err(IfaError::StackUnderflow);
                }
                self.ctx.stack.swap(len - 1, len - 2);
            }
            OpCode::Push => {
                let idx = Self::read_u32_at(bytecode, ip)? as usize;
                let value = bytecode.constants().get(idx).cloned().ok_or_else(|| {
                    IfaError::Custom(format!("Invalid constant pool index {}", idx))
                })?;
                self.push(value)?;
            }
            OpCode::LoadUpvalue => {
                let slot = Self::read_u16_at(bytecode, ip)? as usize;
                let env = self
                    .ctx
                    .frames
                    .last()
                    .and_then(|f| f.closure_env.clone())
                    .ok_or_else(|| {
                        IfaError::Runtime("No closure environment in current frame".into())
                    })?;

                let cell = env
                    .get(slot)
                    .cloned()
                    .ok_or_else(|| IfaError::UndefinedVariable(format!("<upvalue:{}>", slot)))?;

                let value = cell
                    .borrow()
                    .try_lock()
                    .map_err(|_| IfaError::Runtime("Upvalue lock failed".into()))?
                    .clone();
                self.push(value)?;
            }
            OpCode::StoreUpvalue => {
                let slot = Self::read_u16_at(bytecode, ip)? as usize;
                let value = self.pop()?;
                let env = self
                    .ctx
                    .frames
                    .last()
                    .and_then(|f| f.closure_env.clone())
                    .ok_or_else(|| {
                        IfaError::Runtime("No closure environment in current frame".into())
                    })?;

                let cell = env
                    .get(slot)
                    .cloned()
                    .ok_or_else(|| IfaError::UndefinedVariable(format!("<upvalue:{}>", slot)))?;

                *cell
                    .borrow()
                    .try_lock()
                    .map_err(|_| IfaError::Runtime("Upvalue lock failed".into()))? = value;
            }
            OpCode::MoveUpvalue => {
                let slot = Self::read_u16_at(bytecode, ip)? as usize;
                let env = self
                    .ctx
                    .frames
                    .last()
                    .and_then(|f| f.closure_env.clone())
                    .ok_or_else(|| {
                        IfaError::Runtime("No closure environment in current frame".into())
                    })?;

                let cell = env
                    .get(slot)
                    .cloned()
                    .ok_or_else(|| IfaError::UndefinedVariable(format!("<upvalue:{}>", slot)))?;

                let value = {
                    let cell_ref = cell.borrow();
                    let mut lock = cell_ref
                        .try_lock()
                        .map_err(|_| IfaError::Runtime("Upvalue lock failed".into()))?;
                    std::mem::replace(&mut *lock, IfaValue::Moved)
                };
                if matches!(value, IfaValue::Moved) {
                    return Err(IfaError::UndefinedVariable("Use of moved variable".into()));
                }
                self.push(value)?;
            }
            OpCode::LoadLocal => {
                let idx = Self::read_u16_at(bytecode, ip)? as usize;
                let base = *base_ptr;

                if let Some(IfaValue::Int(n)) = self.ctx.stack.get(base + idx) {
                    let n = *n;
                    self.push(IfaValue::Int(n))?;
                } else {
                    let slot =
                        self.ctx.stack.get(base + idx).cloned().ok_or_else(|| {
                            IfaError::UndefinedVariable(format!("<local:{}>", idx))
                        })?;

                    match slot {
                        IfaValue::Moved => {
                            return Err(IfaError::UndefinedVariable(
                                "Use of moved variable".into(),
                            ));
                        }
                        IfaValue::Upvalue(cell) => {
                            let value = cell
                                .borrow()
                                .try_lock()
                                .map_err(|_| IfaError::Runtime("Upvalue lock failed".into()))?
                                .clone();
                            if matches!(value, IfaValue::Moved) {
                                return Err(IfaError::UndefinedVariable(
                                    "Use of moved variable".into(),
                                ));
                            }
                            self.push(value)?;
                        }
                        value => self.push(value)?,
                    }
                }
            }
            OpCode::StoreLocal => {
                let idx = Self::read_u16_at(bytecode, ip)? as usize;
                let value = self.pop()?;
                let base = *base_ptr;
                if base + idx >= self.ctx.stack.len() {
                    return Err(IfaError::UndefinedVariable(format!("<local:{}>", idx)));
                }
                if let IfaValue::Upvalue(cell) = &self.ctx.stack[base + idx] {
                    *cell
                        .borrow()
                        .try_lock()
                        .map_err(|_| IfaError::Runtime("Upvalue lock failed".into()))? = value;
                } else {
                    self.ctx.stack[base + idx] = value;
                }
            }
            OpCode::MoveLocal => {
                let idx = Self::read_u16_at(bytecode, ip)? as usize;
                let base = *base_ptr;
                if base + idx >= self.ctx.stack.len() {
                    return Err(IfaError::UndefinedVariable(format!("<local:{}>", idx)));
                }

                let slot = std::mem::replace(&mut self.ctx.stack[base + idx], IfaValue::Moved);

                match slot {
                    IfaValue::Moved => {
                        return Err(IfaError::UndefinedVariable("Use of moved variable".into()));
                    }
                    IfaValue::Upvalue(cell) => {
                        let value = {
                            let cell_ref = cell.borrow();
                            let mut lock = cell_ref
                                .try_lock()
                                .map_err(|_| IfaError::Runtime("Upvalue lock failed".into()))?;
                            std::mem::replace(&mut *lock, IfaValue::Moved)
                        };
                        if matches!(value, IfaValue::Moved) {
                            return Err(IfaError::UndefinedVariable(
                                "Use of moved variable".into(),
                            ));
                        }
                        self.push(value)?;
                    }
                    value => self.push(value)?,
                }
            }
            OpCode::LoadGlobal => {
                let idx = Self::read_u16_at(bytecode, ip)? as usize;
                self.load_global_slot(bytecode, idx)?;
            }
            OpCode::StoreGlobal => {
                let idx = Self::read_u16_at(bytecode, ip)? as usize;
                self.store_global_slot(bytecode, idx)?;
            }
            OpCode::MoveGlobal => {
                let idx = Self::read_u16_at(bytecode, ip)? as usize;
                self.move_global_slot(bytecode, idx)?;
            }
            OpCode::Jump => {
                *ip = Self::read_u32_at(bytecode, ip)? as usize;
            }
            OpCode::JumpIfFalse => {
                let offset = Self::read_u32_at(bytecode, ip)? as usize;
                let cond = self.pop()?;
                if !cond.is_truthy() {
                    *ip = offset;
                    // Leaving a loop naturally — pop its frame
                    self.ctx.loop_stack.pop();
                } else {
                    let continue_ip = (*ip).saturating_sub(5); // re-eval condition
                    if self.ctx.loop_stack.last() != Some(&(continue_ip, offset)) {
                        self.ctx.loop_stack.push((continue_ip, offset));
                    }
                }
            }
            OpCode::JumpIfTrue => {
                let offset = Self::read_u32_at(bytecode, ip)? as usize;
                let cond = self.pop()?;
                if cond.is_truthy() {
                    *ip = offset;
                }
            }

            OpCode::PushFn => {
                // Read function metadata from bytecode
                let name_idx = Self::read_u16_at(bytecode, ip)? as usize;
                let name = bytecode
                    .strings
                    .get(name_idx)
                    .cloned()
                    .unwrap_or_else(|| format!("<fn#{}>", name_idx));

                // Read start_ip as u32 little-endian (4 bytes)
                let b0 = Self::read_u8_at(bytecode, ip)? as u32;
                let b1 = Self::read_u8_at(bytecode, ip)? as u32;
                let b2 = Self::read_u8_at(bytecode, ip)? as u32;
                let b3 = Self::read_u8_at(bytecode, ip)? as u32;
                let start_ip = (b0 | (b1 << 8) | (b2 << 16) | (b3 << 24)) as usize;

                let arity = Self::read_u8_at(bytecode, ip)?;
                let is_async = if bytecode.version >= 3 {
                    Self::read_u8_at(bytecode, ip)? != 0
                } else {
                    false
                };

                self.push(IfaValue::bytecode_fn(name, start_ip, arity, is_async))?;
            }

            OpCode::MakeClosure => {
                let capture_count = Self::read_u8_at(bytecode, ip)? as usize;

                let fn_template = self.pop()?;
                let fn_data = match fn_template {
                    IfaValue::Fn(data) => data,
                    _ => {
                        return Err(IfaError::TypeError {
                            expected: "Function template".into(),
                            got: fn_template.type_name().into(),
                        });
                    }
                };

                let base = *base_ptr;
                let parent_env = self.ctx.frames.last().and_then(|f| f.closure_env.clone());
                let mut env: Vec<UpvalueCell> = Vec::with_capacity(capture_count);

                for _ in 0..capture_count {
                    let kind = Self::read_u8_at(bytecode, ip)?;
                    let idx = Self::read_u16_at(bytecode, ip)? as usize;

                    match kind {
                        0 => {
                            let slot_index = base + idx;
                            let slot =
                                self.ctx.stack.get(slot_index).cloned().ok_or_else(|| {
                                    IfaError::UndefinedVariable(format!("<local:{}>", idx))
                                })?;

                            let cell = match slot {
                                IfaValue::Upvalue(cell) => cell,
                                value => {
                                    let cell: UpvalueCell =
                                        ifa_types::gc::IfaGc::new(Mutex::new(value));
                                    if slot_index < self.ctx.stack.len() {
                                        self.ctx.stack[slot_index] =
                                            IfaValue::Upvalue(cell.clone());
                                    }
                                    cell
                                }
                            };

                            env.push(cell);
                        }
                        1 => {
                            let parent_env = parent_env.clone().ok_or_else(|| {
                                IfaError::Runtime(
                                    "Attempted to capture upvalue without an enclosing closure"
                                        .into(),
                                )
                            })?;
                            let cell = parent_env.get(idx).cloned().ok_or_else(|| {
                                IfaError::UndefinedVariable(format!("<upvalue:{}>", idx))
                            })?;
                            env.push(cell);
                        }
                        _ => {
                            return Err(IfaError::Runtime(format!(
                                "MakeClosure: invalid capture kind {}",
                                kind
                            )));
                        }
                    }
                }

                #[allow(clippy::arc_with_non_send_sync)]
                self.push(IfaValue::Closure(ifa_types::gc::IfaGc::new(ClosureData {
                    fn_data,
                    env: Arc::new(env),
                })))?;
            }

            OpCode::Call => {
                self.ctx.ip = *ip;
                self.dispatch_call(bytecode)?;
                *ip = self.ctx.ip;
                *base_ptr = self.current_base_ptr();
            }

            OpCode::TailCall => {
                self.ctx.ip = *ip;
                self.dispatch_tail_call(bytecode)?;
                *ip = self.ctx.ip;
                *base_ptr = self.current_base_ptr();
            }

            OpCode::Return => {
                self.ctx.ip = *ip;
                self.dispatch_return()?;
                *ip = self.ctx.ip;
                *base_ptr = self.current_base_ptr();
            }

            OpCode::Await => {
                let instr_ip = *ip - 1;
                let value = self.pop()?;
                match value {
                    IfaValue::Future(_) | IfaValue::NativeFuture(_) => {
                        self.ctx.ip = *ip;
                        match self.await_future(&value, bytecode) {
                            Ok(v) => {
                                *ip = self.ctx.ip;
                                *base_ptr = self.current_base_ptr();
                                self.push(v)?;
                            }
                            Err(IfaError::Yielded) if self.task_depth > 0 => {
                                self.push(value)?;
                                self.ctx.ip = instr_ip;
                                *ip = instr_ip;
                                return Err(IfaError::Yielded);
                            }
                            Err(e) => return Err(e),
                        }
                    }
                    other => {
                        return Err(IfaError::TypeError {
                            expected: "Future".into(),
                            got: other.type_name().into(),
                        });
                    }
                }
            }

            OpCode::CallOdu => {
                let instr_ip = *ip - 1;
                let domain_id = Self::read_u8_at(bytecode, ip)?;
                let idx = Self::read_u16_at(bytecode, ip)? as usize;
                let method_name = bytecode.strings.get(idx).cloned().ok_or_else(|| {
                    IfaError::Custom(format!("CallOdu: invalid string pool index {}", idx))
                })?;

                let arity = Self::read_u8_at(bytecode, ip)?;

                let mut args = Vec::with_capacity(arity as usize);
                for _ in 0..arity {
                    args.push(self.pop()?);
                }
                args.reverse();
                let saved_args = (self.task_depth > 0).then(|| args.clone());

                self.ctx.ip = *ip;
                match self.call_registry(domain_id, &method_name, args, bytecode) {
                    Ok(result) => {
                        *ip = self.ctx.ip;
                        *base_ptr = self.current_base_ptr();
                        self.push(result)?;
                    }
                    Err(IfaError::Yielded) if self.task_depth > 0 => {
                        if let Some(restored) = saved_args {
                            for a in restored {
                                self.push(a)?;
                            }
                        }
                        self.ctx.ip = instr_ip;
                        *ip = instr_ip;
                        return Err(IfaError::Yielded);
                    }
                    Err(e) => return Err(e),
                }
            }

            // E6: CallOduFast — statically resolved dispatch; no string pool access.
            // Encoding: [domain_id: u8 | method_id_hi: u8 | method_id_lo: u8 | arity: u8]
            OpCode::CallOduFast => {
                let instr_ip = *ip - 1;
                let domain_id = Self::read_u8_at(bytecode, ip)?;
                let method_id_hi = Self::read_u8_at(bytecode, ip)?;
                let method_id_lo = Self::read_u8_at(bytecode, ip)?;
                let method_id = ((method_id_hi as u16) << 8) | (method_id_lo as u16);
                let arity = Self::read_u8_at(bytecode, ip)?;

                let mut args = Vec::with_capacity(arity as usize);
                for _ in 0..arity {
                    args.push(self.pop()?);
                }
                args.reverse();
                let saved_args = (self.task_depth > 0).then(|| args.clone());

                self.ctx.ip = *ip;
                match self.call_registry_fast(domain_id, method_id, args, bytecode) {
                    Ok(result) => {
                        *ip = self.ctx.ip;
                        *base_ptr = self.current_base_ptr();
                        self.push(result)?;
                    }
                    Err(IfaError::Yielded) if self.task_depth > 0 => {
                        if let Some(restored) = saved_args {
                            for a in restored {
                                self.push(a)?;
                            }
                        }
                        self.ctx.ip = instr_ip;
                        *ip = instr_ip;
                        return Err(IfaError::Yielded);
                    }
                    Err(e) => return Err(e),
                }
            }

            OpCode::ParallelFor => {
                self.ctx.ip = *ip;
                self.dispatch_parallel_for(bytecode)?;
                *ip = self.ctx.ip;
                *base_ptr = self.current_base_ptr();
            }

            OpCode::EpochBegin => {
                let name_val = self.pop()?;
                if let Some(ref mut fuel) = self.fuel {
                    fuel.consume(1)
                        .map_err(|(budget, spent)| IfaError::FuelExhausted { budget, spent })?;
                }
                let name = name_val.to_string();
                let epoch_id = self
                    .opon
                    .begin_epoch_id(&name)
                    .map_err(|e| IfaError::Runtime(format!("Ẹbọ epoch error: {}", e)))?;
                self.ctx.epoch_stack.push(epoch_id);
                self.sync_active_epoch_cleanups();
            }

            OpCode::EpochEnd => {
                let epoch_id =
                    self.ctx.epoch_stack.pop().ok_or_else(|| {
                        IfaError::Runtime("Ẹbọ epoch error: no active epoch".into())
                    })?;
                let _ = self.resource_registry.close_scope(epoch_id as u64);
                self.opon
                    .end_epoch_id(epoch_id)
                    .map_err(|e| IfaError::Runtime(format!("Ẹbọ epoch error: {}", e)))?;
                self.sync_active_epoch_cleanups();
            }

            OpCode::Alloc => {
                let val = self.pop()?;
                let ptr = self.opon_alloc_ptr(val)?;
                self.push(ptr)?;
            }

            OpCode::CallMethod => {
                self.ctx.ip = *ip;
                self.dispatch_call_method(bytecode)?;
                *ip = self.ctx.ip;
                *base_ptr = self.current_base_ptr();
            }
            OpCode::GetIndex => {
                let index = self.pop()?;
                let collection = self.pop()?;

                match collection {
                    IfaValue::Map(m) => {
                        let key = match index {
                            IfaValue::Str(s) => ifa_types::CompactString::new(&s),
                            _ => {
                                return Err(IfaError::TypeError {
                                    expected: "Str".into(),
                                    got: index.type_name().into(),
                                });
                            }
                        };
                        let val_opt = m.borrow().get(&key).cloned();
                        match val_opt {
                            Some(v) => self.push(v)?,
                            None => self.push(IfaValue::null())?,
                        }
                    }
                    IfaValue::List(l) => {
                        let raw = match index {
                            IfaValue::Int(i) => i,
                            _ => {
                                return Err(IfaError::TypeError {
                                    expected: "Int".into(),
                                    got: index.type_name().into(),
                                });
                            }
                        };
                        let elem = {
                            let l_ref = l.borrow();
                            let len = l_ref.len() as i64;
                            // Negative index: -1 = last, -2 = second-to-last, etc.
                            let idx = if raw < 0 { len + raw } else { raw };
                            if idx < 0 || idx >= len {
                                None
                            } else {
                                Some(l_ref[idx as usize].clone())
                            }
                        };
                        match elem {
                            Some(v) => self.push(v)?,
                            None => self.push(IfaValue::null())?,
                        }
                    }
                    IfaValue::Str(s) => {
                        let raw = match index {
                            IfaValue::Int(i) => i,
                            _ => {
                                return Err(IfaError::TypeError {
                                    expected: "Int".into(),
                                    got: index.type_name().into(),
                                });
                            }
                        };
                        let ch = if raw >= 0 {
                            s.chars().nth(raw as usize)
                        } else {
                            let len = s.chars().count() as i64;
                            let idx = len + raw;
                            if idx < 0 {
                                None
                            } else {
                                s.chars().nth(idx as usize)
                            }
                        };
                        let Some(ch) = ch else {
                            let len = s.chars().count();
                            return Err(IfaError::Runtime(format!(
                                "String index {} out of bounds (len {})",
                                raw, len
                            )));
                        };
                        let mut buf = [0u8; 4];
                        self.push(IfaValue::str(ch.encode_utf8(&mut buf)))?;
                    }
                    _ => {
                        return Err(IfaError::TypeError {
                            expected: "Collection".into(),
                            got: collection.type_name().into(),
                        });
                    }
                }
            }

            OpCode::SetIndex => {
                let val = self.pop()?;
                let index = self.pop()?;
                let collection = self.pop()?;

                match collection {
                    IfaValue::List(ref vec_gc) => {
                        let i = match index {
                            IfaValue::Int(n) if n >= 0 => n as usize,
                            IfaValue::Int(_) => {
                                return Err(IfaError::Runtime("Index out of bounds".into()));
                            }
                            _ => {
                                return Err(IfaError::TypeError {
                                    expected: "Int".into(),
                                    got: index.type_name().into(),
                                });
                            }
                        };
                        let mut vec = vec_gc
                            .try_borrow_mut()
                            .map_err(|e| IfaError::Runtime(e.to_string()))?;
                        if i >= vec.len() {
                            return Err(IfaError::Runtime("Index out of bounds".into()));
                        }
                        vec[i] = val;
                    }
                    IfaValue::Map(ref map_gc) => {
                        let k = match index {
                            IfaValue::Str(s) => ifa_types::CompactString::new(&s),
                            _ => {
                                return Err(IfaError::TypeError {
                                    expected: "Str".into(),
                                    got: index.type_name().into(),
                                });
                            }
                        };
                        map_gc
                            .try_borrow_mut()
                            .map_err(|e| IfaError::Runtime(e.to_string()))?
                            .insert(k, val);
                    }
                    _ => {
                        return Err(IfaError::TypeError {
                            expected: "List/Map".into(),
                            got: collection.type_name().into(),
                        });
                    }
                }
            }

            OpCode::BuildList => {
                let count = Self::read_u8_at(bytecode, ip)? as usize;
                let mut items = Vec::with_capacity(count);
                for _ in 0..count {
                    items.push(self.pop()?);
                }
                items.reverse();
                self.push(IfaValue::list(items))?;
            }

            OpCode::BuildMap => {
                let count = Self::read_u8_at(bytecode, ip)? as usize;
                let mut pairs = Vec::with_capacity(count);
                for _ in 0..count {
                    let value = self.pop()?;
                    let key = self.pop()?;
                    pairs.push((key, value));
                }
                pairs.reverse();
                let mut map = ifa_types::value_union::IndexMap::with_capacity(count);
                for (key, value) in pairs {
                    if let IfaValue::Str(k) = key {
                        map.insert(ifa_types::CompactString::new(&k), value);
                    }
                }
                self.push(IfaValue::ordered_map(map))?;
            }

            OpCode::BuildSet => {
                let count = Self::read_u8_at(bytecode, ip)? as usize;
                #[allow(clippy::mutable_key_type)]
                let mut set = std::collections::HashSet::with_capacity(count);
                for _ in 0..count {
                    set.insert(self.pop()?);
                }
                self.push(IfaValue::set(set))?;
            }

            OpCode::SetAdd => {
                let value = self.pop()?;
                let set_val = self.pop()?;
                if let IfaValue::Set(mut set_arc) = set_val {
                    #[allow(clippy::mutable_key_type)]
                    let set = Arc::make_mut(&mut set_arc);
                    set.insert(value);
                    self.push(IfaValue::Set(set_arc))?;
                } else {
                    return Err(IfaError::TypeError {
                        expected: "Set".into(),
                        got: set_val.type_name().into(),
                    });
                }
            }

            OpCode::SetHas => {
                let value = self.pop()?;
                let set_val = self.pop()?;
                if let IfaValue::Set(set_arc) = &set_val {
                    self.push(IfaValue::Bool(set_arc.contains(&value)))?;
                } else {
                    return Err(IfaError::TypeError {
                        expected: "Set".into(),
                        got: set_val.type_name().into(),
                    });
                }
            }

            OpCode::SetRemove => {
                let value = self.pop()?;
                let set_val = self.pop()?;
                if let IfaValue::Set(mut set_arc) = set_val {
                    #[allow(clippy::mutable_key_type)]
                    let set = Arc::make_mut(&mut set_arc);
                    set.remove(&value);
                    self.push(IfaValue::Set(set_arc))?;
                } else {
                    return Err(IfaError::TypeError {
                        expected: "Set".into(),
                        got: set_val.type_name().into(),
                    });
                }
            }
            OpCode::Print => {
                let value = self.pop()?;
                if let Some(ref mut witness) = self.witness {
                    match witness.mode {
                        crate::witness::WitnessMode::Replay(_) => {
                            witness.next_replay_event(
                                self.ticks,
                                ifa_types::domain::OduDomain::Irosu
                                    .dispatch_id()
                                    .unwrap_or(4),
                                "fo",
                                std::slice::from_ref(&value),
                            )?;
                        }
                        crate::witness::WitnessMode::Record => {
                            witness.record_event(
                                self.ticks,
                                ifa_types::domain::OduDomain::Irosu
                                    .dispatch_id()
                                    .unwrap_or(4),
                                "fo",
                                std::slice::from_ref(&value),
                                &IfaValue::Null,
                            )?;
                        }
                    }
                }
                self.opon.record("Ìrosù", "fọ̀ (spoke)", &value);
            }

            OpCode::PrintRaw => {
                let value = self.pop()?;
                if let Some(ref mut witness) = self.witness {
                    match witness.mode {
                        crate::witness::WitnessMode::Replay(_) => {
                            witness.next_replay_event(
                                self.ticks,
                                ifa_types::domain::OduDomain::Irosu
                                    .dispatch_id()
                                    .unwrap_or(4),
                                "fo_raw",
                                std::slice::from_ref(&value),
                            )?;
                        }
                        crate::witness::WitnessMode::Record => {
                            witness.record_event(
                                self.ticks,
                                ifa_types::domain::OduDomain::Irosu
                                    .dispatch_id()
                                    .unwrap_or(4),
                                "fo_raw",
                                std::slice::from_ref(&value),
                                &IfaValue::Null,
                            )?;
                        }
                    }
                }
                self.opon.record("Ìrosù", "fọ̀ (spoke_raw)", &value);
            }

            OpCode::Input => {
                let result = if let Some(ref mut witness) = self.witness
                    && matches!(witness.mode, crate::witness::WitnessMode::Replay(_))
                {
                    witness.next_replay_event(
                        self.ticks,
                        ifa_types::domain::OduDomain::Irosu
                            .dispatch_id()
                            .unwrap_or(4),
                        "gba",
                        &[],
                    )?
                } else {
                    use std::io::{self, BufRead, Write};
                    print!("> ");
                    io::stdout().flush().ok();
                    let mut input = String::new();
                    io::stdin().lock().read_line(&mut input).ok();
                    let res = IfaValue::str(input.trim());
                    if let Some(ref mut witness) = self.witness
                        && matches!(witness.mode, crate::witness::WitnessMode::Record)
                    {
                        witness.record_event(
                            self.ticks,
                            ifa_types::domain::OduDomain::Irosu
                                .dispatch_id()
                                .unwrap_or(4),
                            "gba",
                            &[],
                            &res,
                        )?;
                    }
                    res
                };
                self.opon.record("Ogbè", "gbà (received)", &result);
                self.push(result)?;
            }

            OpCode::Import => {
                let path_idx = Self::read_u16_at(bytecode, ip)? as usize;
                let path = bytecode
                    .strings
                    .get(path_idx)
                    .cloned()
                    .ok_or(IfaError::Custom("Invalid import path index".into()))?;
                let exports = if let Some(ref mut witness) = self.witness
                    && matches!(witness.mode, crate::witness::WitnessMode::Replay(_))
                {
                    let replayed = witness.next_replay_event(
                        self.ticks,
                        ifa_types::domain::OduDomain::Odi.dispatch_id().unwrap_or(3),
                        "import",
                        &[IfaValue::str(&path)],
                    )?;
                    if let IfaValue::Result(ref payload) = replayed
                        && let ResultPayload::Ibi(IfaValue::Str(msg)) = &**payload
                        && let Some(err_msg) = msg.strip_prefix("__ERR__:")
                    {
                        return Err(IfaError::Runtime(err_msg.to_string()));
                    }
                    replayed
                } else {
                    let res = self.import_module(&path);
                    if let Some(ref mut witness) = self.witness
                        && matches!(witness.mode, crate::witness::WitnessMode::Record)
                    {
                        match &res {
                            Ok(val) => {
                                witness.record_event(
                                    self.ticks,
                                    ifa_types::domain::OduDomain::Odi.dispatch_id().unwrap_or(3),
                                    "import",
                                    &[IfaValue::str(&path)],
                                    val,
                                )?;
                            }
                            Err(err) => {
                                let err_val =
                                    IfaValue::ibi(IfaValue::str(format!("__ERR__:{err}")));
                                witness.record_event(
                                    self.ticks,
                                    ifa_types::domain::OduDomain::Odi.dispatch_id().unwrap_or(3),
                                    "import",
                                    &[IfaValue::str(&path)],
                                    &err_val,
                                )?;
                            }
                        }
                    }
                    res?
                };
                self.push(exports)?;
            }

            OpCode::DefineClass => {
                return Err(IfaError::Custom(
                    "DefineClass opcode reached at runtime. \
                     Class-based OOP has been formally removed from Ifá-Lang. \
                     Recompile your source with `ifa build` — the compiler will \
                     guide you toward Map + Domain Protocol design instead."
                        .into(),
                ));
            }

            OpCode::Halt => {
                self.ctx.halted = true;
            }
            OpCode::Yield => {
                return Err(IfaError::Yielded);
            }

            OpCode::Ref => {
                let addr = Self::read_u32_at(bytecode, ip)?;
                self.push(IfaValue::ptr(0, addr))?;
            }

            OpCode::Load8 | OpCode::Load16 | OpCode::Load32 | OpCode::Load64 => {
                let ptr = self.pop()?;
                let val = self.load_ptr(ptr)?;
                self.push(val)?;
            }

            OpCode::Store8 | OpCode::Store16 | OpCode::Store32 | OpCode::Store64 => {
                let ptr = self.pop()?;
                let val = self.pop()?;
                self.store_ptr(ptr, val)?;
            }
            OpCode::And => {
                let b = self.pop()?;
                let a = self.pop()?;
                match (a, b) {
                    (IfaValue::Int(i1), IfaValue::Int(i2)) => {
                        self.push(IfaValue::int(i1 & i2))?;
                    }
                    (IfaValue::Bool(b1), IfaValue::Bool(b2)) => {
                        self.push(IfaValue::bool(b1 && b2))?;
                    }
                    (a, _) => {
                        return Err(IfaError::TypeError {
                            expected: "Int or Bool".into(),
                            got: a.type_name().into(),
                        });
                    }
                }
            }
            OpCode::Or => {
                let b = self.pop()?;
                let a = self.pop()?;
                match (a, b) {
                    (IfaValue::Int(i1), IfaValue::Int(i2)) => {
                        self.push(IfaValue::int(i1 | i2))?;
                    }
                    (IfaValue::Bool(b1), IfaValue::Bool(b2)) => {
                        self.push(IfaValue::bool(b1 || b2))?;
                    }
                    (a, _) => {
                        return Err(IfaError::TypeError {
                            expected: "Int or Bool".into(),
                            got: a.type_name().into(),
                        });
                    }
                }
            }
            OpCode::Xor => {
                let b = self.pop()?;
                let a = self.pop()?;
                match (a, b) {
                    (IfaValue::Int(i1), IfaValue::Int(i2)) => {
                        self.push(IfaValue::int(i1 ^ i2))?;
                    }
                    (IfaValue::Bool(b1), IfaValue::Bool(b2)) => {
                        self.push(IfaValue::bool(b1 ^ b2))?;
                    }
                    (a, _) => {
                        return Err(IfaError::TypeError {
                            expected: "Int/Bool".into(),
                            got: a.type_name().into(),
                        });
                    }
                }
            }
            OpCode::Len => {
                let val = self.pop()?;
                match val {
                    IfaValue::Str(s) => {
                        let len = self.ikin.string_len(&s) as i64;
                        self.push(IfaValue::int(len))?
                    }
                    IfaValue::List(l) => {
                        let len = l.borrow().len() as i64;
                        self.push(IfaValue::int(len))?
                    }
                    IfaValue::Map(m) => {
                        let len = m.borrow().len() as i64;
                        self.push(IfaValue::int(len))?
                    }
                    _ => {
                        return Err(IfaError::TypeError {
                            expected: "Collection".into(),
                            got: val.type_name().into(),
                        });
                    }
                }
            }
            OpCode::Not => {
                let a = self.pop()?;
                match a {
                    IfaValue::Int(i) => {
                        self.push(IfaValue::int(!i))?;
                    }
                    IfaValue::Bool(b) => {
                        self.push(IfaValue::bool(!b))?;
                    }
                    _ => {
                        return Err(IfaError::TypeError {
                            expected: "Int/Bool".into(),
                            got: a.type_name().into(),
                        });
                    }
                }
            }
            OpCode::Shl => {
                let b = self.pop()?;
                let a = self.pop()?;
                if let (Some(val), Some(shift)) = (Self::boxed_i64(&a), Self::boxed_i64(&b)) {
                    self.push(IfaValue::int(val << shift))?;
                } else {
                    return Err(IfaError::TypeError {
                        expected: "Int".into(),
                        got: a.type_name().into(),
                    });
                }
            }
            OpCode::Shr => {
                let b = self.pop()?;
                let a = self.pop()?;
                if let (Some(val), Some(shift)) = (Self::boxed_i64(&a), Self::boxed_i64(&b)) {
                    self.push(IfaValue::int(val >> shift))?;
                } else {
                    return Err(IfaError::TypeError {
                        expected: "Int".into(),
                        got: a.type_name().into(),
                    });
                }
            }
            // Arithmetic (signed) right shift: preserves sign bit, unlike logical Shr.
            // Stack: [a: Int, b: Int] -> [a >> b: Int]
            OpCode::Sar => {
                let b = self.pop()?;
                let a = self.pop()?;
                if let (Some(val), Some(shift)) = (Self::boxed_i64(&a), Self::boxed_i64(&b)) {
                    // Rust's >> on i64 is already arithmetic (sign-extending), so this is correct.
                    let shift = shift.clamp(0, 63) as u32;
                    self.push(IfaValue::int(val >> shift))?;
                } else {
                    return Err(IfaError::TypeError {
                        expected: "Int".into(),
                        got: a.type_name().into(),
                    });
                }
            }
            // Append: in-place push onto a List.
            // Stack: [list, val] -> [list]
            OpCode::Append => {
                let val = self.pop()?;
                let list = self.pop()?;
                match list {
                    IfaValue::List(ref gc) => {
                        gc.try_borrow_mut()
                            .map_err(|e| IfaError::Runtime(e.to_string()))?
                            .push(val);
                        self.push(list)?;
                    }
                    _ => {
                        return Err(IfaError::TypeError {
                            expected: "List".into(),
                            got: list.type_name().into(),
                        });
                    }
                }
            }
            // GetField: load a named field from a Map-as-object.
            // Encoding: [2-byte string-pool index]
            // Stack: [obj: Map] -> [val]
            OpCode::GetField => {
                let name_idx = Self::read_u16_at(bytecode, ip)? as usize;
                let field_name = bytecode.strings.get(name_idx).cloned().ok_or_else(|| {
                    IfaError::Custom(format!("GetField: invalid string pool index {}", name_idx))
                })?;
                let obj = self.pop()?;
                match obj {
                    IfaValue::Map(ref m) => {
                        let key = ifa_types::CompactString::new(&field_name);
                        let v = m.borrow().get(&key).cloned().unwrap_or(IfaValue::null());
                        self.push(v)?;
                    }
                    _ => {
                        return Err(IfaError::TypeError {
                            expected: "Map (object)".into(),
                            got: obj.type_name().into(),
                        });
                    }
                }
            }
            // SetField: store a named field on a Map-as-object (CoW).
            // Encoding: [2-byte string-pool index]
            // Stack: [obj: Map, val] -> [obj]  (obj re-pushed for chaining)
            OpCode::SetField => {
                let name_idx = Self::read_u16_at(bytecode, ip)? as usize;
                let field_name = bytecode.strings.get(name_idx).cloned().ok_or_else(|| {
                    IfaError::Custom(format!("SetField: invalid string pool index {}", name_idx))
                })?;
                let val = self.pop()?;
                let obj = self.pop()?;
                match obj {
                    IfaValue::Map(ref gc) => {
                        let key = ifa_types::CompactString::new(&field_name);
                        gc.try_borrow_mut()
                            .map_err(|e| IfaError::Runtime(e.to_string()))?
                            .insert(key, val);
                        self.push(obj)?;
                    }
                    _ => {
                        return Err(IfaError::TypeError {
                            expected: "Map (object)".into(),
                            got: obj.type_name().into(),
                        });
                    }
                }
            }
            OpCode::SetOriLimit => {
                let limit = Self::read_u64_at(bytecode, ip)?;
                self.ori_limit = Some(limit);
            }
            OpCode::ToInt => {
                let val = self.pop()?;
                match val {
                    IfaValue::Int(i) => self.push(IfaValue::int(i))?,
                    IfaValue::Float(f) => self.push(IfaValue::int(f as i64))?,
                    IfaValue::Bool(b) => self.push(IfaValue::int(if b { 1 } else { 0 }))?,
                    IfaValue::Str(s) => {
                        let n = s.trim().parse::<i64>().map_err(|_| IfaError::TypeError {
                            expected: "numeric String".into(),
                            got: format!("\"{}\"", s),
                        })?;
                        self.push(IfaValue::int(n))?;
                    }
                    other => {
                        return Err(IfaError::TypeError {
                            expected: "Int, Float, Bool, or numeric String".into(),
                            got: other.type_name().into(),
                        });
                    }
                }
            }
            OpCode::ToFloat => {
                let val = self.pop()?;
                match val {
                    IfaValue::Int(i) => self.push(IfaValue::float(i as f64))?,
                    IfaValue::Float(f) => self.push(IfaValue::float(f))?,
                    other => {
                        return Err(IfaError::TypeError {
                            expected: "Int or Float".into(),
                            got: other.type_name().into(),
                        });
                    }
                }
            }
            OpCode::ToString => {
                let val = self.pop()?;
                self.push(IfaValue::str(val.to_string()))?;
            }
            OpCode::Add => {
                let len = self.ctx.stack.len();
                if len >= 2
                    && let (IfaValue::Int(ia), IfaValue::Int(ib)) =
                        (&self.ctx.stack[len - 2], &self.ctx.stack[len - 1])
                {
                    let (ia, ib) = (*ia, *ib);
                    match ia.checked_add(ib) {
                        Some(r) => {
                            self.ctx.stack[len - 2] = IfaValue::Int(r);
                            self.ctx.stack.pop();
                            return Ok(());
                        }
                        None => {
                            return Err(IfaError::Overflow(format!(
                                "{} + {} (use explicit Float conversion for large numbers)",
                                ia, ib
                            )));
                        }
                    }
                }
                let b = self.pop()?;
                let a = self.pop()?;
                match (a, b) {
                    (IfaValue::Int(ia), IfaValue::Int(ib)) => match ia.checked_add(ib) {
                        Some(r) => self.push(IfaValue::int(r))?,
                        None => {
                            return Err(IfaError::Overflow(format!(
                                "{} + {} (use explicit Float conversion for large numbers)",
                                ia, ib
                            )));
                        }
                    },
                    (IfaValue::Float(fa), IfaValue::Float(fb)) => {
                        self.push(IfaValue::float(fa + fb))?
                    }
                    (IfaValue::Int(ia), IfaValue::Float(fb)) => {
                        self.push(IfaValue::float(ia as f64 + fb))?
                    }
                    (IfaValue::Float(fa), IfaValue::Int(ib)) => {
                        self.push(IfaValue::float(fa + ib as f64))?
                    }
                    (IfaValue::Str(sa), IfaValue::Str(sb)) => {
                        let mut s = String::with_capacity(sa.len() + sb.len());
                        s.push_str(&sa);
                        s.push_str(&sb);
                        self.push(IfaValue::str(s))?
                    }
                    (IfaValue::Str(sa), other) => {
                        let sb = other.to_string();
                        let mut s = String::with_capacity(sa.len() + sb.len());
                        s.push_str(&sa);
                        s.push_str(&sb);
                        self.push(IfaValue::str(s))?
                    }
                    (other, IfaValue::Str(sb)) => {
                        let sa = other.to_string();
                        let mut s = String::with_capacity(sa.len() + sb.len());
                        s.push_str(&sa);
                        s.push_str(&sb);
                        self.push(IfaValue::str(s))?
                    }
                    (IfaValue::Ptr(p), IfaValue::Int(offset))
                    | (IfaValue::Int(offset), IfaValue::Ptr(p)) => {
                        let delta = i32::try_from(offset).map_err(|_| {
                            IfaError::Overflow(format!("Pointer offset {} out of range", offset))
                        })?;
                        let new_off = p.offset.checked_add_signed(delta).ok_or_else(|| {
                            IfaError::Overflow(format!(
                                "Pointer offset overflow: {} + {}",
                                p.offset, offset
                            ))
                        })?;
                        self.push(IfaValue::ptr(p.epoch_id, new_off))?;
                    }
                    (a, b) => {
                        return Err(IfaError::TypeError {
                            expected: "Int, Float, or String".into(),
                            got: format!("{} + {}", a.type_name(), b.type_name()),
                        });
                    }
                }
            }
            OpCode::Concat => {
                let rhs = self.pop()?;
                let lhs = self.pop()?;
                match (lhs, rhs) {
                    (IfaValue::Str(l), IfaValue::Str(r)) => {
                        let mut s = String::with_capacity(l.len() + r.len());
                        s.push_str(&l);
                        s.push_str(&r);
                        self.push(IfaValue::str(s))?;
                    }
                    (l, r) => {
                        return Err(IfaError::TypeError {
                            expected: "Str ++ Str".into(),
                            got: format!("{} ++ {}", l.type_name(), r.type_name()),
                        });
                    }
                }
            }
            OpCode::Sub => {
                let b = self.pop()?;
                let a = self.pop()?;
                match (a, b) {
                    (IfaValue::Int(ia), IfaValue::Int(ib)) => match ia.checked_sub(ib) {
                        Some(r) => self.push(IfaValue::int(r))?,
                        None => {
                            return Err(IfaError::Overflow(format!(
                                "{} - {} (use explicit Float conversion for large numbers)",
                                ia, ib
                            )));
                        }
                    },
                    (IfaValue::Float(fa), IfaValue::Float(fb)) => {
                        self.push(IfaValue::float(fa - fb))?
                    }
                    (IfaValue::Int(ia), IfaValue::Float(fb)) => {
                        self.push(IfaValue::float(ia as f64 - fb))?
                    }
                    (IfaValue::Float(fa), IfaValue::Int(ib)) => {
                        self.push(IfaValue::float(fa - ib as f64))?
                    }
                    (IfaValue::Ptr(p), IfaValue::Int(offset)) => {
                        let delta = i32::try_from(offset)
                            .ok()
                            .and_then(|d| d.checked_neg())
                            .ok_or_else(|| {
                                IfaError::Overflow(format!(
                                    "Pointer offset {} out of range",
                                    offset
                                ))
                            })?;
                        let new_off = p.offset.checked_add_signed(delta).ok_or_else(|| {
                            IfaError::Overflow(format!(
                                "Pointer offset underflow: {} - {}",
                                p.offset, offset
                            ))
                        })?;
                        self.push(IfaValue::ptr(p.epoch_id, new_off))?;
                    }
                    (a, b) => {
                        return Err(IfaError::TypeError {
                            expected: "Int/Float".into(),
                            got: format!("{} - {}", a.type_name(), b.type_name()),
                        });
                    }
                }
            }
            OpCode::Mul => {
                let b = self.pop()?;
                let a = self.pop()?;
                match (a, b) {
                    (IfaValue::Int(ia), IfaValue::Int(ib)) => match ia.checked_mul(ib) {
                        Some(r) => self.push(IfaValue::int(r))?,
                        None => {
                            return Err(IfaError::Overflow(format!(
                                "{} * {} (use explicit Float conversion for large numbers)",
                                ia, ib
                            )));
                        }
                    },
                    (IfaValue::Float(fa), IfaValue::Float(fb)) => {
                        self.push(IfaValue::float(fa * fb))?
                    }
                    (IfaValue::Int(ia), IfaValue::Float(fb)) => {
                        self.push(IfaValue::float(ia as f64 * fb))?
                    }
                    (IfaValue::Float(fa), IfaValue::Int(ib)) => {
                        self.push(IfaValue::float(fa * ib as f64))?
                    }
                    (IfaValue::Ptr(p), IfaValue::Int(offset)) => {
                        let delta = i32::try_from(offset)
                            .ok()
                            .and_then(|d| d.checked_neg())
                            .ok_or_else(|| {
                                IfaError::Overflow(format!(
                                    "Pointer offset {} out of range",
                                    offset
                                ))
                            })?;
                        let new_off = p.offset.checked_add_signed(delta).ok_or_else(|| {
                            IfaError::Overflow(format!(
                                "Pointer offset underflow: {} - {}",
                                p.offset, offset
                            ))
                        })?;
                        self.push(IfaValue::ptr(p.epoch_id, new_off))?;
                    }
                    (a, b) => {
                        return Err(IfaError::TypeError {
                            expected: "Int/Float".into(),
                            got: format!("{} * {}", a.type_name(), b.type_name()),
                        });
                    }
                }
            }
            OpCode::Div => {
                let b = self.pop()?;
                let a = self.pop()?;
                match (a, b) {
                    (IfaValue::Int(ia), IfaValue::Int(ib)) => {
                        if ib == 0 {
                            return Err(IfaError::DivisionByZero("Cannot divide by zero".into()));
                        }
                        match ia.checked_div(ib) {
                            Some(r) => self.push(IfaValue::int(r))?,
                            None => {
                                return Err(IfaError::Overflow(format!(
                                    "{} / {} (use explicit Float conversion for large numbers)",
                                    ia, ib
                                )));
                            }
                        }
                    }
                    (IfaValue::Float(fa), IfaValue::Float(fb)) => {
                        if fb == 0.0 {
                            return Err(IfaError::DivisionByZero("Cannot divide by zero".into()));
                        }
                        self.push(IfaValue::float(fa / fb))?
                    }
                    (IfaValue::Int(ia), IfaValue::Float(fb)) => {
                        if fb == 0.0 {
                            return Err(IfaError::DivisionByZero("Cannot divide by zero".into()));
                        }
                        self.push(IfaValue::float(ia as f64 / fb))?
                    }
                    (IfaValue::Float(fa), IfaValue::Int(ib)) => {
                        if ib == 0 {
                            return Err(IfaError::DivisionByZero("Cannot divide by zero".into()));
                        }
                        self.push(IfaValue::float(fa / ib as f64))?
                    }
                    (IfaValue::Ptr(p), IfaValue::Int(offset)) => {
                        let delta = i32::try_from(offset)
                            .ok()
                            .and_then(|d| d.checked_neg())
                            .ok_or_else(|| {
                                IfaError::Overflow(format!(
                                    "Pointer offset {} out of range",
                                    offset
                                ))
                            })?;
                        let new_off = p.offset.checked_add_signed(delta).ok_or_else(|| {
                            IfaError::Overflow(format!(
                                "Pointer offset underflow: {} - {}",
                                p.offset, offset
                            ))
                        })?;
                        self.push(IfaValue::ptr(p.epoch_id, new_off))?;
                    }
                    (a, b) => {
                        return Err(IfaError::TypeError {
                            expected: "Int/Float".into(),
                            got: format!("{} / {}", a.type_name(), b.type_name()),
                        });
                    }
                }
            }
            OpCode::ToBool => {
                let val = self.pop()?;
                self.push(IfaValue::bool(val.is_truthy()))?;
            }
            OpCode::Neg => {
                let val = self.pop()?;
                match val {
                    IfaValue::Int(i) => self.push(IfaValue::int(-i))?,
                    IfaValue::Float(f) => self.push(IfaValue::float(-f))?,
                    _ => return Err(IfaError::Runtime("Invalid type for negation".into())),
                }
            }
            OpCode::Pow => {
                let exp = self.pop()?;
                let base = self.pop()?;
                match (base, exp) {
                    (IfaValue::Int(b), IfaValue::Int(e)) => {
                        let e_u32 = u32::try_from(e).map_err(|_| {
                            IfaError::Runtime("Pow: negative exponent with integer base".into())
                        })?;
                        self.push(IfaValue::int(b.checked_pow(e_u32).ok_or_else(|| {
                            IfaError::Runtime("Pow: Integer overflow".into())
                        })?))?;
                    }
                    (IfaValue::Float(b), IfaValue::Float(e)) => {
                        self.push(IfaValue::float(b.powf(e)))?;
                    }
                    (IfaValue::Int(b), IfaValue::Float(e)) => {
                        self.push(IfaValue::float((b as f64).powf(e)))?;
                    }
                    (IfaValue::Float(b), IfaValue::Int(e)) => {
                        let e_i32 = i32::try_from(e).map_err(|_| {
                            IfaError::Runtime("Pow: exponent out of bounds for float".into())
                        })?;
                        self.push(IfaValue::float(b.powi(e_i32)))?;
                    }
                    _ => return Err(IfaError::Runtime("Invalid types for power".into())),
                }
            }
            OpCode::Mod => {
                let len = self.ctx.stack.len();
                if len >= 2
                    && let (IfaValue::Int(ia), IfaValue::Int(ib)) =
                        (&self.ctx.stack[len - 2], &self.ctx.stack[len - 1])
                {
                    let (ia, ib) = (*ia, *ib);
                    if ib == 0 {
                        return Err(IfaError::DivisionByZero("Modulus by zero".into()));
                    }
                    self.ctx.stack[len - 2] = IfaValue::Int(ia % ib);
                    self.ctx.stack.pop();
                    return Ok(());
                }
                let b = self.pop()?;
                let a = self.pop()?;
                match (a, b) {
                    (IfaValue::Int(ia), IfaValue::Int(ib)) => {
                        if ib == 0 {
                            return Err(IfaError::DivisionByZero("Modulus by zero".into()));
                        }
                        self.push(IfaValue::int(ia % ib))?;
                    }
                    (a, b) => {
                        return Err(IfaError::TypeError {
                            expected: "Int % Int".into(),
                            got: format!("{} % {}", a.type_name(), b.type_name()),
                        });
                    }
                }
            }
            OpCode::Lt | OpCode::Le | OpCode::Gt | OpCode::Ge => {
                let len = self.ctx.stack.len();
                if len >= 2
                    && let (IfaValue::Int(ia), IfaValue::Int(ib)) =
                        (&self.ctx.stack[len - 2], &self.ctx.stack[len - 1])
                {
                    let (ia, ib) = (*ia, *ib);
                    let res = match opcode {
                        OpCode::Lt => ia < ib,
                        OpCode::Le => ia <= ib,
                        OpCode::Gt => ia > ib,
                        OpCode::Ge => ia >= ib,
                        _ => unreachable!(),
                    };
                    self.ctx.stack[len - 2] = IfaValue::Bool(res);
                    self.ctx.stack.pop();
                    return Ok(());
                }
                let b = self.pop()?;
                let a = self.pop()?;
                let result = match opcode {
                    OpCode::Lt => match (&a, &b) {
                        (IfaValue::Int(ia), IfaValue::Int(ib)) => ia < ib,
                        (IfaValue::Float(fa), IfaValue::Float(fb)) => fa < fb,
                        (IfaValue::Int(ia), IfaValue::Float(fb)) => (*ia as f64) < *fb,
                        (IfaValue::Float(fa), IfaValue::Int(ib)) => *fa < (*ib as f64),
                        (IfaValue::Str(sa), IfaValue::Str(sb)) => sa < sb,
                        _ => {
                            return Err(IfaError::TypeError {
                                expected: "Int/Float/String".into(),
                                got: format!("{} and {}", a.type_name(), b.type_name()),
                            });
                        }
                    },
                    OpCode::Le => match (&a, &b) {
                        (IfaValue::Int(ia), IfaValue::Int(ib)) => ia <= ib,
                        (IfaValue::Float(fa), IfaValue::Float(fb)) => fa <= fb,
                        (IfaValue::Int(ia), IfaValue::Float(fb)) => (*ia as f64) <= *fb,
                        (IfaValue::Float(fa), IfaValue::Int(ib)) => *fa <= (*ib as f64),
                        (IfaValue::Str(sa), IfaValue::Str(sb)) => sa <= sb,
                        _ => {
                            return Err(IfaError::TypeError {
                                expected: "Int/Float/String".into(),
                                got: format!("{} and {}", a.type_name(), b.type_name()),
                            });
                        }
                    },
                    OpCode::Gt => match (&a, &b) {
                        (IfaValue::Int(ia), IfaValue::Int(ib)) => ia > ib,
                        (IfaValue::Float(fa), IfaValue::Float(fb)) => fa > fb,
                        (IfaValue::Int(ia), IfaValue::Float(fb)) => (*ia as f64) > *fb,
                        (IfaValue::Float(fa), IfaValue::Int(ib)) => *fa > (*ib as f64),
                        (IfaValue::Str(sa), IfaValue::Str(sb)) => sa > sb,
                        _ => {
                            return Err(IfaError::TypeError {
                                expected: "Int/Float/String".into(),
                                got: format!("{} and {}", a.type_name(), b.type_name()),
                            });
                        }
                    },
                    OpCode::Ge => match (&a, &b) {
                        (IfaValue::Int(ia), IfaValue::Int(ib)) => ia >= ib,
                        (IfaValue::Float(fa), IfaValue::Float(fb)) => fa >= fb,
                        (IfaValue::Int(ia), IfaValue::Float(fb)) => (*ia as f64) >= *fb,
                        (IfaValue::Float(fa), IfaValue::Int(ib)) => *fa >= (*ib as f64),
                        (IfaValue::Str(sa), IfaValue::Str(sb)) => sa >= sb,
                        _ => {
                            return Err(IfaError::TypeError {
                                expected: "Int/Float/String".into(),
                                got: format!("{} and {}", a.type_name(), b.type_name()),
                            });
                        }
                    },
                    _ => return Err(IfaError::Runtime("Invalid comparison opcode".into())),
                };
                self.push(IfaValue::bool(result))?;
            }
            OpCode::Eq => {
                let b = self.pop()?;
                let a = self.pop()?;
                let result = match (&a, &b) {
                    (IfaValue::Int(ia), IfaValue::Float(fb)) => (*ia as f64) == *fb,
                    (IfaValue::Float(fa), IfaValue::Int(ib)) => *fa == (*ib as f64),
                    _ => a == b,
                };
                self.push(IfaValue::bool(result))?;
            }
            OpCode::Ne => {
                let b = self.pop()?;
                let a = self.pop()?;
                let result = match (&a, &b) {
                    (IfaValue::Int(ia), IfaValue::Float(fb)) => (*ia as f64) != *fb,
                    (IfaValue::Float(fa), IfaValue::Int(ib)) => *fa != (*ib as f64),
                    _ => a != b,
                };
                self.push(IfaValue::bool(result))?;
            }
            OpCode::TryBegin => {
                let catch_ip = Self::read_u32_at(bytecode, ip)? as usize;
                self.ctx.recovery_stack.push(RecoveryFrame {
                    stack_depth: self.ctx.stack.len(),
                    call_depth: self.ctx.frames.len(),
                    catch_ip,
                    finally_ip: None,
                    can_catch: true,
                    epoch_depth: self.ctx.epoch_stack.len(),
                });
            }
            OpCode::TryEnd => {
                self.ctx.recovery_stack.pop();
            }
            OpCode::Throw => {
                let err_val = self.pop()?;
                return Err(IfaError::UserError(err_val.freeze()?));
            }
            OpCode::FinallyBegin => {
                let finally_ip = Self::read_u32_at(bytecode, ip)? as usize;
                if let Some(frame) = self.ctx.recovery_stack.last_mut() {
                    frame.finally_ip = Some(finally_ip);
                }
            }
            OpCode::FinallyEnd => match self.ctx.pending_finally.pop() {
                Some(PendingFinally {
                    resumption: FinallyResumption::Return { return_value },
                    ..
                }) => {
                    self.ctx.ip = *ip;
                    self.unwind_return(return_value)?;
                    *ip = self.ctx.ip;
                    *base_ptr = self.current_base_ptr();
                }
                Some(PendingFinally {
                    resumption: FinallyResumption::Propagate { error },
                    ..
                }) => {
                    return Err(error);
                }
                None => {}
            },
            OpCode::PropagateError => {
                let value = self.pop()?;
                match value {
                    IfaValue::Result(payload) => match *payload {
                        ResultPayload::Ire(ok) => self.push(ok)?,
                        ResultPayload::Ibi(err) => return Err(IfaError::UserError(err.freeze()?)),
                    },
                    other => self.push(other)?,
                }
            }
            OpCode::MakeIre => {
                let value = self.pop()?;
                self.push(IfaValue::ire(value))?;
            }
            OpCode::MakeIbi => {
                let value = self.pop()?;
                self.push(IfaValue::ibi(value))?;
            }
            OpCode::AddLocalInt => {
                let idx = Self::read_u16_at(bytecode, ip)? as usize;
                let imm = Self::read_i64_at(bytecode, ip)?;
                let slot_idx = *base_ptr + idx;
                if let Some(IfaValue::Int(a)) = self.ctx.stack.get(slot_idx) {
                    let a = *a;
                    match a.checked_add(imm) {
                        Some(r) => self.ctx.stack[slot_idx] = IfaValue::Int(r),
                        None => {
                            return Err(IfaError::Overflow(format!(
                                "{} + {} (use explicit Float conversion for large numbers)",
                                a, imm
                            )));
                        }
                    }
                } else {
                    let cur =
                        self.ctx.stack.get(slot_idx).cloned().ok_or_else(|| {
                            IfaError::UndefinedVariable(format!("<local:{}>", idx))
                        })?;
                    let updated = match cur {
                        IfaValue::Moved => {
                            return Err(IfaError::UndefinedVariable(
                                "Use of moved variable".into(),
                            ));
                        }
                        IfaValue::Float(f) => IfaValue::float(f + imm as f64),
                        IfaValue::Str(s) => IfaValue::str(format!("{}{}", s, imm)),
                        IfaValue::Upvalue(cell) => {
                            let cell_ref = cell.borrow();
                            let mut guard = cell_ref
                                .try_lock()
                                .map_err(|_| IfaError::Runtime("Upvalue lock failed".into()))?;
                            let updated_up = match &*guard {
                                IfaValue::Moved => {
                                    return Err(IfaError::UndefinedVariable(
                                        "Use of moved variable".into(),
                                    ));
                                }
                                IfaValue::Int(a) => IfaValue::Int(a.checked_add(imm).ok_or_else(
                                    || {
                                        IfaError::Overflow(format!(
                                            "{} + {} (use explicit Float conversion for large numbers)",
                                            a, imm
                                        ))
                                    },
                                )?),
                                IfaValue::Float(f) => IfaValue::float(*f + imm as f64),
                                IfaValue::Str(s) => IfaValue::str(format!("{}{}", s, imm)),
                                other => {
                                    return Err(IfaError::TypeError {
                                        expected: "Int/Float/String".into(),
                                        got: other.type_name().into(),
                                    });
                                }
                            };
                            *guard = updated_up;
                            drop(guard);
                            drop(cell_ref);
                            IfaValue::Upvalue(cell)
                        }
                        other => {
                            return Err(IfaError::TypeError {
                                expected: "Int/Float/String".into(),
                                got: other.type_name().into(),
                            });
                        }
                    };
                    self.ctx.stack[slot_idx] = updated;
                }
            }
            OpCode::SubLocalInt => {
                let idx = Self::read_u16_at(bytecode, ip)? as usize;
                let imm = Self::read_i64_at(bytecode, ip)?;
                let slot_idx = *base_ptr + idx;
                if let Some(IfaValue::Int(a)) = self.ctx.stack.get(slot_idx) {
                    let a = *a;
                    match a.checked_sub(imm) {
                        Some(r) => self.push(IfaValue::Int(r))?,
                        None => {
                            return Err(IfaError::Overflow(format!(
                                "{} - {} (use explicit Float conversion for large numbers)",
                                a, imm
                            )));
                        }
                    }
                } else {
                    let cur =
                        self.ctx.stack.get(slot_idx).cloned().ok_or_else(|| {
                            IfaError::UndefinedVariable(format!("<local:{}>", idx))
                        })?;
                    let res = match cur {
                        IfaValue::Moved => {
                            return Err(IfaError::UndefinedVariable(
                                "Use of moved variable".into(),
                            ));
                        }
                        IfaValue::Float(f) => IfaValue::float(f - imm as f64),
                        IfaValue::Upvalue(cell) => {
                            let cell_ref = cell.borrow();
                            let guard = cell_ref
                                .try_lock()
                                .map_err(|_| IfaError::Runtime("Upvalue lock failed".into()))?;
                            match &*guard {
                                IfaValue::Moved => {
                                    return Err(IfaError::UndefinedVariable(
                                        "Use of moved variable".into(),
                                    ));
                                }
                                IfaValue::Int(a) => IfaValue::Int(a.checked_sub(imm).ok_or_else(
                                    || {
                                        IfaError::Overflow(format!(
                                            "{} - {} (use explicit Float conversion for large numbers)",
                                            a, imm
                                        ))
                                    },
                                )?),
                                IfaValue::Float(f) => IfaValue::float(*f - imm as f64),
                                other => {
                                    return Err(IfaError::TypeError {
                                        expected: "Int/Float".into(),
                                        got: other.type_name().into(),
                                    });
                                }
                            }
                        }
                        other => {
                            return Err(IfaError::TypeError {
                                expected: "Int/Float".into(),
                                got: other.type_name().into(),
                            });
                        }
                    };
                    self.push(res)?;
                }
            }
            OpCode::LtLocalIntJumpIfFalse => {
                let idx = Self::read_u16_at(bytecode, ip)? as usize;
                let imm = Self::read_i64_at(bytecode, ip)?;
                let target = Self::read_u32_at(bytecode, ip)? as usize;
                let slot_idx = *base_ptr + idx;
                let cond_true = if let Some(IfaValue::Int(a)) = self.ctx.stack.get(slot_idx) {
                    *a < imm
                } else {
                    let cur =
                        self.ctx.stack.get(slot_idx).cloned().ok_or_else(|| {
                            IfaError::UndefinedVariable(format!("<local:{}>", idx))
                        })?;
                    match cur {
                        IfaValue::Moved => {
                            return Err(IfaError::UndefinedVariable(
                                "Use of moved variable".into(),
                            ));
                        }
                        IfaValue::Float(f) => f < (imm as f64),
                        IfaValue::Upvalue(cell) => {
                            let cell_ref = cell.borrow();
                            let guard = cell_ref
                                .try_lock()
                                .map_err(|_| IfaError::Runtime("Upvalue lock failed".into()))?;
                            match &*guard {
                                IfaValue::Moved => {
                                    return Err(IfaError::UndefinedVariable(
                                        "Use of moved variable".into(),
                                    ));
                                }
                                IfaValue::Int(a) => *a < imm,
                                IfaValue::Float(f) => *f < (imm as f64),
                                other => {
                                    return Err(IfaError::TypeError {
                                        expected: "Int/Float".into(),
                                        got: format!("{} and Int", other.type_name()),
                                    });
                                }
                            }
                        }
                        other => {
                            return Err(IfaError::TypeError {
                                expected: "Int/Float".into(),
                                got: format!("{} and Int", other.type_name()),
                            });
                        }
                    }
                };
                if !cond_true {
                    *ip = target;
                    self.ctx.loop_stack.pop();
                } else {
                    let continue_ip = (*ip).saturating_sub(15);
                    if self.ctx.loop_stack.last() != Some(&(continue_ip, target)) {
                        self.ctx.loop_stack.push((continue_ip, target));
                    }
                }
            }
            OpCode::IsIre => {
                let value = self.pop()?;
                let is_ire = matches!(
                    value,
                    IfaValue::Result(ref payload) if matches!(&**payload, ResultPayload::Ire(_))
                );
                self.push(IfaValue::Bool(is_ire))?;
            }
            OpCode::IsIbi => {
                let value = self.pop()?;
                let is_ibi = matches!(
                    value,
                    IfaValue::Result(ref payload) if matches!(&**payload, ResultPayload::Ibi(_))
                );
                self.push(IfaValue::Bool(is_ibi))?;
            }
            OpCode::UnwrapResult => {
                let value = self.pop()?;
                match value {
                    IfaValue::Result(payload) => match *payload {
                        ResultPayload::Ire(ok) => self.push(ok)?,
                        ResultPayload::Ibi(err) => self.push(err)?,
                    },
                    other => self.push(other)?,
                }
            }
            OpCode::AssertType => {
                let type_id = Self::read_u8_at(bytecode, ip)?;
                let value = self.peek()?;
                let valid = match type_id {
                    0 => matches!(value, IfaValue::Int(_)),
                    1 => matches!(value, IfaValue::Float(_)),
                    2 => matches!(value, IfaValue::Str(_)),
                    3 => matches!(value, IfaValue::Bool(_)),
                    4 => matches!(value, IfaValue::List(_)),
                    5 => matches!(value, IfaValue::Map(_)),
                    6 => matches!(value, IfaValue::Fn(_) | IfaValue::Closure(_)),
                    255 => true, // Any
                    _ => false,
                };
                if !valid {
                    let expected_str = match type_id {
                        0 => "Int",
                        1 => "Float",
                        2 => "Str",
                        3 => "Bool",
                        4 => "List",
                        5 => "Map",
                        6 => "Function",
                        _ => "Any",
                    };
                    return Err(IfaError::TypeError {
                        expected: expected_str.into(),
                        got: value.type_name().to_string(),
                    });
                }
            }
        }
        Ok(())
    }

    fn dispatch_call(&mut self, bytecode: &Bytecode) -> IfaResult<()> {
        let arg_count = Self::read_u8_at(bytecode, &mut self.ctx.ip)? as usize;
        let stack_len = self.ctx.stack.len();
        if stack_len < arg_count + 1 {
            return Err(IfaError::Runtime("Stack underflow in dispatch_call".into()));
        }
        let callee_idx = stack_len - arg_count - 1;
        let func = std::mem::replace(&mut self.ctx.stack[callee_idx], IfaValue::null());
        self.call_value(func, arg_count, callee_idx, false, Some(bytecode))
    }

    fn dispatch_tail_call(&mut self, bytecode: &Bytecode) -> IfaResult<()> {
        let arg_count = Self::read_u8_at(bytecode, &mut self.ctx.ip)? as usize;
        let stack_len = self.ctx.stack.len();
        if stack_len < arg_count + 1 {
            return Err(IfaError::Runtime(
                "Stack underflow in dispatch_tail_call".into(),
            ));
        }
        let callee_idx = stack_len - arg_count - 1;
        let func = std::mem::replace(&mut self.ctx.stack[callee_idx], IfaValue::null());
        self.call_value(func, arg_count, callee_idx, true, Some(bytecode))
    }

    fn dispatch_return(&mut self) -> IfaResult<()> {
        let return_value = self.pop().unwrap_or(IfaValue::null());
        self.unwind_return(return_value)
    }

    fn unwind_return(&mut self, return_value: IfaValue) -> IfaResult<()> {
        let current_depth = self.ctx.frames.len();
        self.ctx
            .pending_finally
            .retain(|pf| pf.call_depth < current_depth);
        while self
            .ctx
            .recovery_stack
            .last()
            .is_some_and(|f| f.call_depth >= current_depth)
        {
            let frame = self.ctx.recovery_stack.pop().unwrap();
            if frame.call_depth > current_depth {
                continue;
            }
            if let Some(finally_ip) = frame.finally_ip {
                self.unwind_epochs_to(frame.epoch_depth)?;
                let rec_len = self.ctx.recovery_stack.len();
                self.ctx.pending_finally.push(PendingFinally {
                    call_depth: current_depth,
                    recovery_depth: rec_len,
                    resumption: FinallyResumption::Return { return_value },
                });
                self.ctx.ip = finally_ip;
                return Ok(());
            }
        }

        if let Some(frame) = self.ctx.frames.pop() {
            let target_scope = frame
                .epoch_depth
                .checked_sub(1)
                .and_then(|idx| self.ctx.epoch_stack.get(idx).copied())
                .unwrap_or(0) as u64;
            Self::promote_returned_resources(&return_value, target_scope, &self.resource_registry);
            self.unwind_epochs_to(frame.epoch_depth)?;
            if let Some(memo_key) = frame.memo_key {
                self.memo_cache.insert(memo_key, return_value.clone());
            }
            if self.ctx.stack.len() > frame.return_sp {
                self.ctx.stack.truncate(frame.return_sp);
            }
            if frame.async_return {
                self.push(IfaValue::future_ready(return_value))?;
            } else {
                self.push(return_value)?;
            }
            self.ctx.ip = frame.return_addr;
        } else {
            Self::promote_returned_resources(&return_value, 0, &self.resource_registry);
            self.unwind_epochs_to(0)?;
            self.ctx.stack.clear();
            self.push(return_value)?;
            self.ctx.halted = true;
        }

        Ok(())
    }

    fn dispatch_parallel_for(&mut self, bytecode: &Bytecode) -> IfaResult<()> {
        let closure_val = self.pop()?;
        let iterable_val = self.pop()?;

        let items_vec = match iterable_val {
            IfaValue::List(l) => l.clone(),
            _ => {
                return Err(IfaError::TypeError {
                    expected: "List".into(),
                    got: iterable_val.type_name().into(),
                });
            }
        };

        if !matches!(closure_val, IfaValue::Fn(_) | IfaValue::Closure(_)) {
            return Err(IfaError::TypeError {
                expected: "Closure".into(),
                got: closure_val.type_name().into(),
            });
        }

        let items_snapshot = items_vec.borrow().clone();
        let mut futures = Vec::with_capacity(items_snapshot.len());
        for item in items_snapshot.iter() {
            futures.push(self.spawn_task(closure_val.clone(), vec![item.clone()])?);
        }

        let mut results = Vec::with_capacity(futures.len());
        for fut in futures {
            let res = if matches!(fut, IfaValue::Future(_) | IfaValue::NativeFuture(_)) {
                self.await_future(&fut, bytecode)?
            } else {
                fut
            };
            results.push(res);
        }
        self.push(IfaValue::list(results))?;

        Ok(())
    }

    fn dispatch_call_method(&mut self, bytecode: &Bytecode) -> IfaResult<()> {
        let method_idx = Self::read_u16_at(bytecode, &mut self.ctx.ip)?;
        let arg_count = Self::read_u8_at(bytecode, &mut self.ctx.ip)?;

        let mut args = Vec::with_capacity(arg_count as usize);
        for _ in 0..arg_count {
            args.push(self.pop()?);
        }
        args.reverse();

        let object = self.pop()?;

        let method_name = bytecode
            .strings
            .get(method_idx as usize)
            .cloned()
            .ok_or_else(|| {
                IfaError::Custom(format!("Invalid method name index: {}", method_idx))
            })?;

        if let IfaValue::Str(s) = &object
            && let Some(domain_id) = parse_odu_mod_marker(s)
        {
            let result = self.call_registry(domain_id, &method_name, args, bytecode)?;
            self.push(result)?;
            return Ok(());
        }

        match object {
            IfaValue::Map(map) => {
                let key = ifa_types::CompactString::new(method_name.as_str());
                let func_opt = map.borrow().get(&key).cloned();
                if let Some(func) = func_opt {
                    let arg_count = args.len();
                    for arg in args {
                        self.push(arg)?;
                    }
                    let return_sp = self.ctx.stack.len() - arg_count;
                    self.call_value(func, arg_count, return_sp, false, Some(bytecode))?;
                } else {
                    return Err(IfaError::Custom(format!(
                        "Map has no method '{}'",
                        method_name
                    )));
                }
            }
            IfaValue::List(l) => {
                if method_name == "fikun" || method_name == "append" || method_name == "push" {
                    let val = args.first().ok_or_else(|| IfaError::ArityMismatch {
                        expected: 1,
                        got: args.len(),
                    })?;
                    l.try_borrow_mut()
                        .map_err(|e| IfaError::Runtime(e.to_string()))?
                        .push(val.clone());
                    self.push(IfaValue::null())?;
                    return Ok(());
                } else if method_name == "yi_pada"
                    || method_name == "yipada"
                    || method_name == "map"
                    || method_name == "maapu"
                {
                    let closure = args.first().ok_or_else(|| IfaError::ArityMismatch {
                        expected: 1,
                        got: args.len(),
                    })?;
                    let items_snapshot = l.borrow().clone();
                    let mut results = Vec::with_capacity(items_snapshot.len());
                    for item in items_snapshot.iter() {
                        let task_val = self.spawn_task(closure.clone(), vec![item.clone()])?;
                        let mapped = if let IfaValue::Future(_cell) = &task_val {
                            self.await_future(&task_val, bytecode)?
                        } else {
                            task_val
                        };
                        results.push(mapped);
                    }
                    self.push(IfaValue::List(ifa_types::gc::IfaGc::new(results)))?;
                    return Ok(());
                } else if method_name == "to" || method_name == "sort" {
                    let mut sorted = l.borrow().to_vec();
                    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    self.push(IfaValue::List(ifa_types::gc::IfaGc::new(sorted)))?;
                    return Ok(());
                } else if method_name == "gbogbo" || method_name == "all" {
                    let closure = args.first().ok_or_else(|| IfaError::ArityMismatch {
                        expected: 1,
                        got: args.len(),
                    })?;
                    let items_snapshot = l.borrow().clone();
                    for item in items_snapshot.iter() {
                        let task_val = self.spawn_task(closure.clone(), vec![item.clone()])?;
                        let keep = if let IfaValue::Future(_cell) = &task_val {
                            self.await_future(&task_val, bytecode)?
                        } else {
                            task_val
                        };
                        if !keep.is_truthy() {
                            self.push(IfaValue::bool(false))?;
                            return Ok(());
                        }
                    }
                    self.push(IfaValue::bool(true))?;
                    return Ok(());
                } else {
                    return Err(IfaError::Custom(format!(
                        "List has no method '{}'",
                        method_name
                    )));
                }
            }
            obj => {
                if let Some(registry) = self.registry.clone() {
                    let result = registry.call_method(&obj, method_idx, args)?;
                    self.push(result)?;
                } else {
                    return Err(IfaError::Custom(format!(
                        "Cannot call method '{}' on {}",
                        method_name,
                        obj.type_name()
                    )));
                }
            }
        }

        Ok(())
    }

    // =========================================================================
    // ARITHMETIC OPCODE HANDLER
    // =========================================================================

    // =========================================================================
    // COMPARISON OPCODE HANDLER
    // =========================================================================

    // =========================================================================
    // EXCEPTION OPCODE HANDLER
    // =========================================================================

    // =========================================================================
    // BYTECODE READING HELPERS
    // =========================================================================

    #[inline(always)]
    fn read_u8_at(bytecode: &Bytecode, ip: &mut usize) -> IfaResult<u8> {
        if *ip >= bytecode.code.len() {
            return Err(IfaError::Custom("Unexpected end of bytecode".to_string()));
        }
        let value = bytecode.code[*ip];
        *ip += 1;
        Ok(value)
    }

    #[inline(always)]
    fn read_u16_at(bytecode: &Bytecode, ip: &mut usize) -> IfaResult<u16> {
        let end = *ip + 2;
        if end > bytecode.code.len() {
            return Err(IfaError::Custom("Unexpected end of bytecode".to_string()));
        }
        let value = u16::from_le_bytes(bytecode.code[*ip..end].try_into().unwrap());
        *ip = end;
        Ok(value)
    }

    #[inline(always)]
    fn read_u32_at(bytecode: &Bytecode, ip: &mut usize) -> IfaResult<u32> {
        let end = *ip + 4;
        if end > bytecode.code.len() {
            return Err(IfaError::Custom("Unexpected end of bytecode".to_string()));
        }
        let value = u32::from_le_bytes(bytecode.code[*ip..end].try_into().unwrap());
        *ip = end;
        Ok(value)
    }

    #[inline(always)]
    fn read_i64_at(bytecode: &Bytecode, ip: &mut usize) -> IfaResult<i64> {
        let end = *ip + 8;
        if end > bytecode.code.len() {
            return Err(IfaError::Custom("Unexpected end of bytecode".to_string()));
        }
        let value = i64::from_le_bytes(bytecode.code[*ip..end].try_into().unwrap());
        *ip = end;
        Ok(value)
    }

    #[inline(always)]
    fn read_u64_at(bytecode: &Bytecode, ip: &mut usize) -> IfaResult<u64> {
        let end = *ip + 8;
        if end > bytecode.code.len() {
            return Err(IfaError::Custom("Unexpected end of bytecode".to_string()));
        }
        let value = u64::from_le_bytes(bytecode.code[*ip..end].try_into().unwrap());
        *ip = end;
        Ok(value)
    }

    #[inline(always)]
    fn read_f64_at(bytecode: &Bytecode, ip: &mut usize) -> IfaResult<f64> {
        let end = *ip + 8;
        if end > bytecode.code.len() {
            return Err(IfaError::Custom("Unexpected end of bytecode".to_string()));
        }
        let value = f64::from_le_bytes(bytecode.code[*ip..end].try_into().unwrap());
        *ip = end;
        Ok(value)
    }
}

#[cfg(feature = "compiler")]
fn collect_exports_vm(program: &crate::ast::Program) -> Vec<String> {
    let mut out = Vec::new();
    for stmt in &program.statements {
        match stmt {
            crate::ast::Statement::VarDecl {
                name,
                visibility: crate::ast::Visibility::Public,
                ..
            } => out.push(name.clone()),
            crate::ast::Statement::Const {
                name,
                visibility: crate::ast::Visibility::Public,
                ..
            } => out.push(name.clone()),
            crate::ast::Statement::EseDef {
                name,
                visibility: crate::ast::Visibility::Public,
                ..
            } => out.push(name.clone()),
            crate::ast::Statement::EnumDef {
                name,
                visibility: crate::ast::Visibility::Public,
                ..
            }
            | crate::ast::Statement::StructDef {
                name,
                visibility: crate::ast::Visibility::Public,
                ..
            } => out.push(name.clone()),
            _ => {}
        }
    }
    out
}

impl Default for IfaVM {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_odu_mod_marker(s: &str) -> Option<u8> {
    const PREFIX: &str = "__odu_mod__:";
    if let Some(rest) = s.strip_prefix(PREFIX) {
        if let Ok(id) = rest.parse::<u8>() {
            return Some(id);
        }
        if let Some(id) = odu_domain_id(rest) {
            return Some(id);
        }
    }
    None
}

fn parse_odu_fn_marker(s: &str) -> Option<(u8, String)> {
    const PREFIX: &str = "__odu_fn__:";
    if let Some(rest) = s.strip_prefix(PREFIX) {
        let mut parts = rest.splitn(2, ':');
        let domain = parts.next()?;
        let method = parts.next()?.to_string();
        if let Ok(id) = domain.parse::<u8>() {
            return Some((id, method));
        }
        if let Some(id) = odu_domain_id(domain) {
            return Some((id, method));
        }
    }
    None
}

fn parse_module_fn_marker(s: &str) -> Option<(String, String)> {
    const PREFIX: &str = "__module_fn__:";
    let rest = s.strip_prefix(PREFIX)?;
    let split_at = rest.rfind(':')?;
    let module_key = rest[..split_at].to_string();
    let function_name = rest[split_at + 1..].to_string();
    if module_key.is_empty() || function_name.is_empty() {
        return None;
    }
    Some((module_key, function_name))
}

fn odu_domain_id(name: &str) -> Option<u8> {
    match name.to_lowercase().as_str() {
        "ogbe" => Some(0),
        "oyeku" => Some(1),
        "iwori" => Some(2),
        "odi" => Some(3),
        "irosu" => Some(4),
        "owonrin" => Some(5),
        "obara" => Some(6),
        "okanran" => Some(7),
        "ogunda" => Some(8),
        "osa" => Some(9),
        "ika" => Some(10),
        "oturupon" => Some(11),
        "otura" => Some(12),
        "irete" => Some(13),
        "ose" => Some(14),
        "ofun" => Some(15),
        "coop" => Some(16),
        "cpu" => Some(18),
        "gpu" => Some(19),
        "storage" => Some(20),
        "sys" => Some(29),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::Compiler;
    use crate::parser::parse;

    #[test]
    fn test_simple_arithmetic() {
        let mut vm = IfaVM::new();

        // Push 5, Push 3, Add -> 8
        let mut bc = Bytecode::new("test");
        bc.code = vec![
            OpCode::PushInt as u8,
            5,
            0,
            0,
            0,
            0,
            0,
            0,
            0, // 5 as i64 LE
            OpCode::PushInt as u8,
            3,
            0,
            0,
            0,
            0,
            0,
            0,
            0, // 3 as i64 LE
            OpCode::Add as u8,
            OpCode::Halt as u8,
        ];

        let result = vm.execute(&bc).unwrap();
        assert_eq!(result, IfaValue::Int(8));
    }

    #[test]
    fn test_stack_operations() {
        let mut vm = IfaVM::new();

        vm.push(IfaValue::Int(1)).unwrap();
        vm.push(IfaValue::Int(2)).unwrap();
        vm.push(IfaValue::Int(3)).unwrap();

        assert_eq!(vm.pop().unwrap(), IfaValue::Int(3));
        assert_eq!(vm.pop().unwrap(), IfaValue::Int(2));
        assert_eq!(vm.pop().unwrap(), IfaValue::Int(1));
        assert!(vm.pop().is_err());
    }

    #[test]
    fn test_snapshot_yield() {
        let mut vm = IfaVM::new();

        let mut bc = Bytecode::new("test_yield");
        bc.code = vec![
            OpCode::PushInt as u8,
            5,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            OpCode::Yield as u8,
            OpCode::PushInt as u8,
            3,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            OpCode::Add as u8,
            OpCode::Halt as u8,
        ];

        // 1. Execute up to Yield
        let res = vm.execute(&bc);
        assert!(matches!(res, Err(IfaError::Yielded)));

        assert_eq!(vm.ctx.stack.len(), 1);
        assert_eq!(vm.ctx.stack[0], IfaValue::Int(5));

        // 2. Snapshot
        let snap = vm.snapshot(&bc).expect("Failed to create snapshot");

        // 3. Resume in a fresh VM
        let mut vm2 = IfaVM::resume(&snap, &bc).expect("Failed to resume snapshot");

        // 4. Continue execution
        let final_res = vm2.resume_execution(&bc).unwrap();

        assert_eq!(final_res, IfaValue::Int(8)); // 5 + 3 = 8
        assert_eq!(vm2.ctx.stack.len(), 0);
    }

    #[test]
    fn test_snapshot_resume_preserves_globals() {
        let mut vm = IfaVM::new();
        vm.set_global("answer", IfaValue::Int(41));

        let mut bc = Bytecode::new("test_snapshot_resume_preserves_globals");
        bc.strings.push("answer".to_string());
        bc.code = vec![
            OpCode::Yield as u8,
            OpCode::LoadGlobal as u8,
            0,
            0,
            OpCode::PushInt as u8,
            1,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            OpCode::Add as u8,
            OpCode::Halt as u8,
        ];

        let yielded = vm.execute(&bc);
        assert!(matches!(yielded, Err(IfaError::Yielded)));

        let snap = vm.snapshot(&bc).expect("snapshot should succeed");
        let mut restored = IfaVM::resume(&snap, &bc).expect("resume should succeed");

        let got = restored
            .resume_execution(&bc)
            .expect("resume_execution should succeed");
        assert_eq!(got, IfaValue::Int(42));
    }

    #[test]
    fn test_len_uses_unicode_code_points() {
        let mut vm = IfaVM::new();
        let mut bc = Bytecode::new("test_len_uses_unicode_code_points");
        bc.strings.push("🔥a".to_string());
        bc.code = vec![
            OpCode::PushStr as u8,
            0,
            0,
            OpCode::Len as u8,
            OpCode::Halt as u8,
        ];

        let got = vm.execute(&bc).expect("vm should succeed");
        assert_eq!(got, IfaValue::Int(2));
    }

    #[test]
    fn test_sandboxed_vm_sets_stricter_limits_and_fuel() {
        let vm = IfaVM::sandboxed(4096);
        assert_eq!(vm.stack_limit, Some(1024));
        assert_eq!(vm.frame_limit, Some(128));
        assert_eq!(vm.remaining_fuel(), Some(4096));
    }

    #[test]
    fn test_fuel_limit_exhausts_execution_budget() {
        let mut vm = IfaVM::sandboxed(0);
        let mut bc = Bytecode::new("test_fuel_limit_exhausts_execution_budget");
        bc.code = vec![OpCode::PushNull as u8, OpCode::Halt as u8];

        let err = vm
            .execute(&bc)
            .expect_err("fuel exhaustion should stop execution");
        assert!(matches!(
            err,
            IfaError::FuelExhausted {
                budget: 0,
                spent: 0
            }
        ));
    }

    #[test]
    fn test_boxed_primitive_opcode_path_for_bitwise_and_casts() {
        let mut vm = IfaVM::new();
        let mut bc = Bytecode::new("test_boxed_primitive_opcode_path_for_bitwise_and_casts");
        bc.code = vec![
            OpCode::PushInt as u8,
            6,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            OpCode::PushInt as u8,
            3,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            OpCode::And as u8,
            OpCode::PushTrue as u8,
            OpCode::ToInt as u8,
            OpCode::Add as u8,
            OpCode::Halt as u8,
        ];

        let got = vm.execute(&bc).expect("vm should succeed");
        assert_eq!(got, IfaValue::Int(3));
    }

    #[test]
    fn test_return_from_catch_runs_finally() {
        let source = r#"
        ayanmo y = 0;
        ese f() {
            gbiyanju {
                ayanmo _boom = 1 / 0;
            } gba (e) {
                pada 1;
            } nipari {
                y = 2;
            }
        }
        ayanmo _r = f();
        pada y;
        "#;

        let program = parse(source).expect("parse failed");
        let bytecode = Compiler::new("test_return_from_catch_runs_finally")
            .compile(&program)
            .expect("compile failed");
        let mut vm = IfaVM::new();
        let got = vm.execute(&bytecode).expect("vm failed");
        assert_eq!(got, IfaValue::Int(2));
    }

    #[test]
    fn test_nested_finally_runs_before_return_completes() {
        let source = r#"
        ayanmo y = 0;
        ese f() {
            gbiyanju {
                gbiyanju {
                    ayanmo _boom = 1 / 0;
                } gba (e) {
                    pada 7;
                } nipari {
                    y = 1;
                }
            } gba (outer) {
                pada 9;
            } nipari {
                y = 2;
            }
        }
        ayanmo _r = f();
        pada y;
        "#;

        let program = parse(source).expect("parse failed");
        let bytecode = Compiler::new("test_nested_finally_runs_before_return_completes")
            .compile(&program)
            .expect("compile failed");
        let mut vm = IfaVM::new();
        let got = vm.execute(&bytecode).expect("vm failed");
        assert_eq!(got, IfaValue::Int(2));
    }

    #[test]
    fn test_propagate_error_unwraps_ok_and_throws_err() {
        let mut ok_vm = IfaVM::new();
        ok_vm.set_global("okv", IfaValue::ire(IfaValue::Int(41)));
        let mut ok_bytecode = Bytecode::new("test_propagate_error_unwraps_ok");
        ok_bytecode.strings.push("okv".to_string());
        ok_bytecode.code = vec![
            OpCode::LoadGlobal as u8,
            0,
            0,
            OpCode::PropagateError as u8,
            OpCode::Return as u8,
        ];
        let ok_got = ok_vm.execute(&ok_bytecode).expect("vm failed");
        assert_eq!(ok_got, IfaValue::Int(41));

        let mut err_vm = IfaVM::new();
        err_vm.set_global("failv", IfaValue::ibi(IfaValue::str("boom")));
        let mut err_bytecode = Bytecode::new("test_propagate_error_throws_err");
        err_bytecode.strings.push("failv".to_string());
        err_bytecode.code = vec![
            OpCode::TryBegin as u8,
            10,
            0,
            0,
            0,
            OpCode::LoadGlobal as u8,
            0,
            0,
            OpCode::PropagateError as u8,
            OpCode::TryEnd as u8,
            OpCode::PushInt as u8,
            7,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            OpCode::Return as u8,
        ];
        let err_got = err_vm.execute(&err_bytecode).expect("vm failed");
        assert_eq!(err_got, IfaValue::Int(7));
    }

    #[test]
    fn test_positional_argument_order_and_stack_trace() {
        let src = "\
ese combine(a, b, c) {
    pada a * 100 + b * 10 + c;
}
ese wrapper(x, y, z) {
    pada combine(x, y, z);
}
ayanmo out = wrapper(1, 2, 3);
";
        let program = parse(src).expect("parse failed");
        let bytecode = Compiler::new("arg_order.ifa")
            .compile(&program)
            .expect("compile failed");
        let mut vm = IfaVM::new();
        vm.execute(&bytecode).expect("vm failed");
        assert_eq!(vm.get_global("out"), Some(&IfaValue::Int(123)));
    }
}
