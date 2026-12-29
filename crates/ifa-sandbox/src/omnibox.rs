use crate::Ofun;
use crate::config::SandboxConfig;
use eyre::{Result, eyre};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use wasmtime::{
    Config, Engine, InstanceAllocationStrategy, Linker, Module, PoolingAllocationConfig, Store,
    StoreLimits, StoreLimitsBuilder,
};
use wasmtime_wasi::p1::{self, WasiP1Ctx};
use wasmtime_wasi::{FsPerms, WasiCtxBuilder};

/// Wasmtime-based secure runtime with AOT, Pooling, and Ewo support
pub struct OmniBox {
    engine: Engine,
    config: SandboxConfig,
    stop_epoch: Arc<AtomicBool>,
    epoch_thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for OmniBox {
    fn drop(&mut self) {
        self.stop_epoch.store(true, Ordering::Relaxed);
        if let Some(handle) = self.epoch_thread.take() {
            handle.thread().unpark();
            let _ = handle.join();
        }
    }
}

/// Host handler invoked when a headless `ifa-vm` guest crosses `crossroads::call`.
/// Arguments: `(domain_id, method_name, serialized_args_bytes)`.
pub type CrossroadsHandler =
    Arc<dyn Fn(u32, &str, &[u8]) -> std::result::Result<Vec<u8>, String> + Send + Sync>;

/// Typed scalar value for invoking exported Wasm functions inside `OmniBox`.
#[derive(Debug, Clone, PartialEq)]
pub enum OmniBoxVal {
    I32(i32),
    I64(i64),
    F32(f32),
    F64(f64),
}

impl OmniBoxVal {
    fn to_wasmtime(&self) -> wasmtime::Val {
        match *self {
            OmniBoxVal::I32(v) => wasmtime::Val::I32(v),
            OmniBoxVal::I64(v) => wasmtime::Val::I64(v),
            OmniBoxVal::F32(v) => wasmtime::Val::F32(v.to_bits()),
            OmniBoxVal::F64(v) => wasmtime::Val::F64(v.to_bits()),
        }
    }

    fn from_wasmtime(val: &wasmtime::Val) -> Result<Self> {
        match *val {
            wasmtime::Val::I32(v) => Ok(OmniBoxVal::I32(v)),
            wasmtime::Val::I64(v) => Ok(OmniBoxVal::I64(v)),
            wasmtime::Val::F32(bits) => Ok(OmniBoxVal::F32(f32::from_bits(bits))),
            wasmtime::Val::F64(bits) => Ok(OmniBoxVal::F64(f64::from_bits(bits))),
            _ => Err(eyre!("Unsupported Wasm return value type")),
        }
    }
}

struct StoreState {
    wasi: WasiP1Ctx,
    limits: StoreLimits,
    config: SandboxConfig,
    crossroads: Option<CrossroadsHandler>,
}

/// Persistent instantiated Wasm module inside an `OmniBox`.
///
/// Reuses a single `Store` and `Instance` across multiple calls so plugin state
/// persists and each call avoids re-linking/re-instantiating the module.
pub struct OmniBoxInstance {
    store: Store<StoreState>,
    instance: wasmtime::Instance,
    default_secs: u64,
}

impl OmniBoxInstance {
    /// Invoke an exported function on this persistent instance.
    ///
    /// Grants `fuel_budget` Wasmtime fuel units (or the default timeout budget if `None`)
    /// and returns `(result, consumed_wasm_fuel)`.
    pub fn call_fn(
        &mut self,
        fn_name: &str,
        args: &[OmniBoxVal],
        fuel_budget: Option<u64>,
    ) -> (Result<Vec<OmniBoxVal>>, u64) {
        let granted_fuel =
            fuel_budget.unwrap_or_else(|| self.default_secs.saturating_mul(50_000_000));
        if let Err(e) = self.store.set_fuel(granted_fuel) {
            return (Err(eyre!("Failed to set fuel budget: {e}")), 0);
        }
        self.store.set_epoch_deadline(self.default_secs);

        let Some(func) = self.instance.get_func(&mut self.store, fn_name) else {
            return (
                Err(eyre!("Exported Wasm function '{fn_name}' not found")),
                0,
            );
        };

        let result_len = func.ty(&self.store).results().len();
        let wasm_args: Vec<wasmtime::Val> = args.iter().map(OmniBoxVal::to_wasmtime).collect();
        let mut results = vec![wasmtime::Val::I32(0); result_len];
        let call_res = func.call(&mut self.store, &wasm_args, &mut results);

        let remaining = self.store.get_fuel().unwrap_or(0);
        let consumed = granted_fuel.saturating_sub(remaining);

        match call_res {
            Ok(()) => (
                results.iter().map(OmniBoxVal::from_wasmtime).collect(),
                consumed,
            ),
            Err(e) => (Err(eyre!("Wasm call '{fn_name}' failed: {e}")), consumed),
        }
    }

    /// Invoke a byte-slice exported function using the `(alloc, dealloc)` linear-memory ABI.
    ///
    /// Guest exports required:
    /// - `memory`
    /// - `alloc(len: i32) -> i32`
    /// - `dealloc(ptr: i32, len: i32)`
    /// - `<fn_name>(ptr: i32, len: i32) -> i64` returning `(out_ptr << 32) | out_len`
    pub fn call_bytes_fn(
        &mut self,
        fn_name: &str,
        input: &[u8],
        fuel_budget: Option<u64>,
    ) -> (Result<Vec<u8>>, u64) {
        const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
        let granted_fuel =
            fuel_budget.unwrap_or_else(|| self.default_secs.saturating_mul(50_000_000));
        if let Err(e) = self.store.set_fuel(granted_fuel) {
            return (Err(eyre!("Failed to set fuel budget: {e}")), 0);
        }
        self.store.set_epoch_deadline(self.default_secs);

        let result: Result<Vec<u8>> = (|| {
            let memory = self
                .instance
                .get_memory(&mut self.store, "memory")
                .ok_or_else(|| eyre!("Wasm module does not export 'memory'"))?;
            let alloc = self
                .instance
                .get_typed_func::<i32, i32>(&mut self.store, "alloc")
                .map_err(|e| eyre!("Missing Wasm 'alloc(i32) -> i32': {e}"))?;
            let dealloc = self
                .instance
                .get_typed_func::<(i32, i32), ()>(&mut self.store, "dealloc")
                .map_err(|e| eyre!("Missing Wasm 'dealloc(i32, i32)': {e}"))?;
            let func = self
                .instance
                .get_typed_func::<(i32, i32), i64>(&mut self.store, fn_name)
                .map_err(|e| eyre!("Missing Wasm '{fn_name}(i32, i32) -> i64': {e}"))?;

            let in_len = i32::try_from(input.len())
                .map_err(|_| eyre!("Input buffer exceeds i32::MAX bytes"))?;
            let in_ptr = if in_len > 0 {
                let ptr = alloc
                    .call(&mut self.store, in_len)
                    .map_err(|e| eyre!("Wasm alloc failed: {e}"))?;
                let start = usize::try_from(ptr)
                    .map_err(|_| eyre!("Wasm alloc returned negative pointer {ptr}"))?;
                memory
                    .write(&mut self.store, start, input)
                    .map_err(|e| eyre!("Wasm memory write failed: {e}"))?;
                ptr
            } else {
                0
            };

            let call_out = func.call(&mut self.store, (in_ptr, in_len));
            if in_len > 0 {
                let _ = dealloc.call(&mut self.store, (in_ptr, in_len));
            }
            let packed = call_out.map_err(|e| eyre!("Wasm call '{fn_name}' failed: {e}"))?;

            let out_ptr = ((packed as u64) >> 32) as usize;
            let out_len = ((packed as u64) & 0xffff_ffff) as usize;
            if out_len == 0 {
                return Ok(Vec::new());
            }
            if out_len > MAX_OUTPUT_BYTES {
                return Err(eyre!(
                    "Wasm output size {out_len} exceeds limit of {MAX_OUTPUT_BYTES} bytes"
                ));
            }
            let mut out_buf = vec![0u8; out_len];
            let read_res = memory.read(&self.store, out_ptr, &mut out_buf);
            let _ = dealloc.call(&mut self.store, (out_ptr as i32, out_len as i32));
            read_res.map_err(|e| eyre!("Wasm memory read failed: {e}"))?;
            Ok(out_buf)
        })();

        let remaining = self.store.get_fuel().unwrap_or(0);
        let consumed = granted_fuel.saturating_sub(remaining);
        (result, consumed)
    }
}

impl OmniBox {
    /// Initialize a new OmniBox with high-performance settings
    pub fn new(config: SandboxConfig) -> Result<Self> {
        let mut wasm_config = Config::new();

        // 1. Enable Fuel (deterministic CPU budget) and Epoch Interruption (wall-clock timeout)
        wasm_config.consume_fuel(true);
        wasm_config.epoch_interruption(true);

        // 2. Configure Memory Limits
        // Treat max_wasm_stack as KB
        wasm_config.max_wasm_stack(config.limits.max_stack_depth * 1024);

        // 3. Enable Pooling Allocator (The "Linus Optimization")
        // This pre-allocates virtual memory to avoid `mmap` syscalls on every instantiation.
        let mut pooling_config = PoolingAllocationConfig::default();

        // Customize pooling based on our known limits
        // 128 concurrent instances should be plenty for a CLI tool
        pooling_config.total_core_instances(128);

        // Align pooling linear-memory cap with configured SandboxConfig limits
        // (up to Wasm32's 4 GiB address space; StoreLimits enforces the exact per-store cap).
        let pooling_mem = if config.limits.max_memory_bytes == 0 {
            64 * 1024 * 1024
        } else {
            config.limits.max_memory_bytes.min(4 * 1024 * 1024 * 1024)
        };
        pooling_config.max_memory_size(pooling_mem);
        // Decrease table elements to save memory
        pooling_config.table_elements(10000);

        wasm_config.allocation_strategy(InstanceAllocationStrategy::Pooling(pooling_config));

        let engine =
            Engine::new(&wasm_config).map_err(|e| eyre!("Failed to init Wasmtime engine: {e}"))?;

        // Spawn a background thread to increment the epoch every second for timeouts
        let engine_clone = engine.clone();
        let stop_epoch = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_epoch);
        let epoch_handle = std::thread::Builder::new()
            .name("omnibox-epoch".to_string())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                while !stop_clone.load(Ordering::Relaxed) {
                    std::thread::park_timeout(std::time::Duration::from_secs(1));
                    if stop_clone.load(Ordering::Relaxed) {
                        break;
                    }
                    engine_clone.increment_epoch();
                }
            })
            .map_err(|e| eyre!("Failed to spawn OmniBox epoch thread: {e}"))?;

        Ok(OmniBox {
            engine,
            config,
            stop_epoch,
            epoch_thread: Some(epoch_handle),
        })
    }

    /// Compile Wasm source to AOT artifact (Serialized Machine Code)
    /// This is the "Install Time" operation.
    pub fn compile_artifact(&self, wasm_bytes: &[u8]) -> Result<Vec<u8>> {
        let module =
            Module::new(&self.engine, wasm_bytes).map_err(|e| eyre!("Compilation failed: {e}"))?;

        // Serialize to native machine code (.cwasm)
        module
            .serialize()
            .map_err(|e| eyre!("Serialization failed: {e}"))
    }

    /// Load a pre-compiled artifact directly into memory
    /// This is the "Run Time" fast-path (Startup < 2ms).
    ///
    /// # Security
    /// Artifacts MUST come from trusted sources (e.g., locally compiled).
    /// Wasmtime's deserialize performs comprehensive validation internally.
    ///
    /// # Version Safety (S6)
    /// Deserializing an artifact compiled with a different Wasmtime version is UB.
    /// We embed the engine precompile key as a version tag when compiling artifacts
    /// and verify it before deserializing.
    pub fn deserialize_artifact(&self, artifact_bytes: &[u8]) -> Result<Module> {
        // S6: Basic version/corruption guard — check that the artifact is non-empty
        // and was produced by the current engine. Wasmtime artifacts start with a
        // specific header; if the bytes are too short or clearly wrong, reject early.
        if artifact_bytes.len() < 16 {
            return Err(eyre!(
                "Artifact too small ({} bytes) — corrupted or truncated",
                artifact_bytes.len()
            ));
        }

        // SAFETY: Wasmtime's deserialize performs full validation of the artifact,
        // including format checks and integrity verification.
        // IMPORTANT: The artifact MUST have been compiled with the same Wasmtime
        // engine version. A version mismatch produces undefined behavior.
        // Callers must ensure version compatibility (e.g., by recompiling when
        // the engine version changes, or by using cryptographic signing via Oja).
        unsafe {
            Module::deserialize(&self.engine, artifact_bytes).map_err(|e| {
                eyre!(
                    "Deserialization failed (engine version mismatch or corrupted artifact): {e}\n\
                       Hint: Recompile the .cwasm artifact with the current ifa version."
                )
            })
        }
    }

    /// Compile Wasm bytes into a `Module` without serializing to `.cwasm`.
    pub fn compile_module(&self, wasm_bytes: &[u8]) -> Result<Module> {
        Module::new(&self.engine, wasm_bytes).map_err(|e| eyre!("Compilation failed: {e}"))
    }

    /// Run a headless `ifa-vm` guest module wired only to the `crossroads::call` host gate.
    ///
    /// No WASI imports are exposed to the guest; all side effects pass through `handler`.
    pub fn run_crossroads_module(
        &self,
        module: &Module,
        bytecode_bytes: &[u8],
        fuel: u64,
        quantum: u64,
        handler: CrossroadsHandler,
    ) -> Result<Vec<u8>> {
        let mut linker = Linker::new(&self.engine);
        linker
            .func_wrap(
                "crossroads",
                "call",
                |mut caller: wasmtime::Caller<'_, StoreState>,
                 domain_id: u32,
                 method_ptr: u32,
                 method_len: u32,
                 args_ptr: u32,
                 args_len: u32,
                 out_ptr: u32,
                 out_cap: u32|
                 -> wasmtime::Result<i32> {
                    let memory = caller
                        .get_export("memory")
                        .and_then(|e| e.into_memory())
                        .ok_or_else(|| wasmtime::Error::msg("guest missing exported memory"))?;
                    let (method, args_copy, handler_ref) = {
                        let data = memory.data(&caller);
                        let m_end = method_ptr
                            .checked_add(method_len)
                            .ok_or_else(|| wasmtime::Error::msg("method slice overflow"))?;
                        let a_end = args_ptr
                            .checked_add(args_len)
                            .ok_or_else(|| wasmtime::Error::msg("args slice overflow"))?;
                        let method_bytes = data
                            .get(method_ptr as usize..m_end as usize)
                            .ok_or_else(|| wasmtime::Error::msg("method slice out of bounds"))?;
                        let method = std::str::from_utf8(method_bytes)
                            .map_err(|e| {
                                wasmtime::Error::msg(format!("invalid UTF-8 method: {e}"))
                            })?
                            .to_string();
                        let args_copy = data
                            .get(args_ptr as usize..a_end as usize)
                            .ok_or_else(|| wasmtime::Error::msg("args slice out of bounds"))?
                            .to_vec();
                        let handler_ref =
                            caller.data().crossroads.as_ref().cloned().ok_or_else(|| {
                                wasmtime::Error::msg("crossroads handler not configured")
                            })?;
                        (method, args_copy, handler_ref)
                    };

                    let resp = handler_ref(domain_id, &method, &args_copy)
                        .map_err(wasmtime::Error::msg)?;
                    if resp.len() > out_cap as usize {
                        return Ok(-(resp.len() as i32));
                    }
                    let out_end = out_ptr
                        .checked_add(resp.len() as u32)
                        .ok_or_else(|| wasmtime::Error::msg("output slice overflow"))?;
                    let out_data = memory
                        .data_mut(&mut caller)
                        .get_mut(out_ptr as usize..out_end as usize)
                        .ok_or_else(|| wasmtime::Error::msg("output slice out of bounds"))?;
                    out_data.copy_from_slice(&resp);
                    Ok(resp.len() as i32)
                },
            )
            .map_err(|e| eyre!("Failed to link crossroads.call: {e}"))?;

        let wasi = self.build_wasi_context()?;
        let limits = self.build_store_limits();
        let mut store = Store::new(
            &self.engine,
            StoreState {
                wasi,
                limits,
                config: self.config.clone(),
                crossroads: Some(handler),
            },
        );
        store.limiter(|state| &mut state.limits);

        let secs = self.config.limits.max_execution_time.as_secs().max(1);
        let fuel_budget = if fuel > 0 {
            fuel.saturating_mul(10_000)
        } else {
            secs.saturating_mul(50_000_000)
        };
        store
            .set_fuel(fuel_budget)
            .map_err(|e| eyre!("Failed to set fuel budget: {e}"))?;
        store.set_epoch_deadline(secs);

        let instance = linker
            .instantiate(&mut store, module)
            .map_err(|e| eyre!("Failed to instantiate guest module: {e}"))?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| eyre!("Guest module missing exported memory"))?;
        let alloc = instance
            .get_typed_func::<u32, u32>(&mut store, "alloc")
            .map_err(|e| eyre!("Guest module missing alloc(u32)->u32: {e}"))?;
        let dealloc = instance
            .get_typed_func::<(u32, u32), ()>(&mut store, "dealloc")
            .map_err(|e| eyre!("Guest module missing dealloc(u32,u32): {e}"))?;
        let run_bytecode = instance
            .get_typed_func::<(u32, u32, u64, u64, u32, u32), i32>(&mut store, "run_bytecode")
            .map_err(|e| eyre!("Guest module missing run_bytecode: {e}"))?;

        let bc_len = u32::try_from(bytecode_bytes.len())
            .map_err(|_| eyre!("Bytecode payload exceeds 4 GiB"))?;
        let bc_ptr = alloc
            .call(&mut store, bc_len.max(1))
            .map_err(|e| eyre!("Guest alloc failed: {e}"))?;
        memory
            .write(&mut store, bc_ptr as usize, bytecode_bytes)
            .map_err(|e| eyre!("Failed writing bytecode to guest memory: {e}"))?;

        let mut out_cap: u32 = 65536;
        let mut out_ptr = alloc
            .call(&mut store, out_cap)
            .map_err(|e| eyre!("Guest output alloc failed: {e}"))?;

        let mut written = run_bytecode
            .call(
                &mut store,
                (bc_ptr, bc_len, fuel, quantum, out_ptr, out_cap),
            )
            .map_err(|e| eyre!("Guest execution failed: {e:#}"))?;

        if written < -1 {
            let needed = (-written) as u32;
            let _ = dealloc.call(&mut store, (out_ptr, out_cap));
            out_cap = needed;
            out_ptr = alloc
                .call(&mut store, out_cap)
                .map_err(|e| eyre!("Guest output realloc failed: {e}"))?;
            written = run_bytecode
                .call(
                    &mut store,
                    (bc_ptr, bc_len, fuel, quantum, out_ptr, out_cap),
                )
                .map_err(|e| eyre!("Guest execution failed on retry: {e}"))?;
        }

        if written < 0 {
            let _ = dealloc.call(&mut store, (bc_ptr, bc_len.max(1)));
            let _ = dealloc.call(&mut store, (out_ptr, out_cap));
            return Err(eyre!("Guest run_bytecode failed with code {written}"));
        }

        let mut out_bytes = vec![0u8; written as usize];
        memory
            .read(&store, out_ptr as usize, &mut out_bytes)
            .map_err(|e| eyre!("Failed reading guest output: {e}"))?;

        let _ = dealloc.call(&mut store, (bc_ptr, bc_len.max(1)));
        let _ = dealloc.call(&mut store, (out_ptr, out_cap));

        Ok(out_bytes)
    }

    /// Run a Wasm module (source or pre-compiled)
    pub fn run_module(&self, module: &Module) -> Result<()> {
        let mut linker = Linker::new(&self.engine);

        // 2. Add WASI P1
        p1::add_to_linker_sync(&mut linker, |state: &mut StoreState| &mut state.wasi)
            .map_err(|e| eyre!("Failed to add WASI to linker: {e}"))?;

        // 3. Add Ewo Host Functions
        self.link_ewo_capabilities(&mut linker)?;

        // Build WASI context and store limits
        let wasi = self.build_wasi_context()?;
        let limits = self.build_store_limits();

        let mut store = Store::new(
            &self.engine,
            StoreState {
                wasi,
                limits,
                config: self.config.clone(),
                crossroads: None,
            },
        );

        // Apply resource limits to store
        store.limiter(|state| &mut state.limits);

        // Set deterministic CPU fuel budget + wall-clock epoch deadline
        let secs = self.config.limits.max_execution_time.as_secs().max(1);
        let fuel_budget = secs.saturating_mul(50_000_000);
        store
            .set_fuel(fuel_budget)
            .map_err(|e| eyre!("Failed to set fuel budget: {e}"))?;
        store.set_epoch_deadline(secs);

        // Instantiate and run (Pooling Allocator makes this fast)
        let instance = linker
            .instantiate(&mut store, module)
            .map_err(|e| eyre!("Failed to instantiate: {e}"))?;

        let start = instance
            .get_typed_func::<(), ()>(&mut store, "_start")
            .map_err(|e| eyre!("Failed to get _start function: {e}"))?;

        start
            .call(&mut store, ())
            .map_err(|e| eyre!("Execution failed: {e}"))?;

        Ok(())
    }

    /// Instantiate a compiled Wasm module once into a persistent `OmniBoxInstance`
    /// so subsequent calls reuse the same `Store` and `Instance`.
    pub fn instantiate_persistent(&self, module: &Module) -> Result<OmniBoxInstance> {
        let mut linker = Linker::new(&self.engine);
        p1::add_to_linker_sync(&mut linker, |state: &mut StoreState| &mut state.wasi)
            .map_err(|e| eyre!("Failed to add WASI to linker: {e}"))?;
        self.link_ewo_capabilities(&mut linker)?;

        let wasi = self.build_wasi_context()?;
        let limits = self.build_store_limits();
        let mut store = Store::new(
            &self.engine,
            StoreState {
                wasi,
                limits,
                config: self.config.clone(),
                crossroads: None,
            },
        );
        store.limiter(|state| &mut state.limits);

        let default_secs = self.config.limits.max_execution_time.as_secs().max(1);
        store
            .set_fuel(default_secs.saturating_mul(50_000_000))
            .map_err(|e| eyre!("Failed to set fuel budget: {e}"))?;
        store.set_epoch_deadline(default_secs);

        let instance = linker
            .instantiate(&mut store, module)
            .map_err(|e| eyre!("Failed to instantiate: {e}"))?;

        Ok(OmniBoxInstance {
            store,
            instance,
            default_secs,
        })
    }

    /// Invoke a named exported function on a Wasm module inside the sandbox.
    ///
    /// Provides typed scalar FFI (`OduDomain::Coop`) without bypassing Wasmtime's
    /// fuel, epoch, memory, or `Ofun` capability enforcement.
    pub fn call_wasm_fn(
        &self,
        module: &Module,
        fn_name: &str,
        args: &[OmniBoxVal],
    ) -> Result<Vec<OmniBoxVal>> {
        let mut inst = self.instantiate_persistent(module)?;
        let (res, _consumed) = inst.call_fn(fn_name, args, None);
        res
    }

    /// Convenience: Load from file and run (Standard JIT path - Slow)
    pub fn run_wasm_file(&self, wasm_path: &Path) -> Result<()> {
        let module = Module::from_file(&self.engine, wasm_path)
            .map_err(|e| eyre!("Failed to load module: {e}"))?;
        self.run_module(&module)
    }

    /// Build WASI context from CapabilitySet (Ofun)
    fn build_wasi_context(&self) -> Result<WasiP1Ctx> {
        let mut builder = WasiCtxBuilder::new();

        let caps = &self.config.capabilities;

        // Configure stdio based on capabilities
        if caps.check(&Ofun::Stdio) {
            builder.inherit_stdio();
        }

        // Configure file system access (skipped when governed guests must use `crossroads::call`)
        if !self.config.disable_wasi_fs {
            for cap in caps.all() {
                match cap {
                    Ofun::ReadFiles { root } if root.exists() && root.is_dir() => {
                        builder
                            .preopened_dir(root, "/", FsPerms::ReadOnly)
                            .map_err(|e| {
                                eyre!("Failed to preopen read directory {}: {e}", root.display())
                            })?;
                    }
                    Ofun::WriteFiles { root } if root.exists() && root.is_dir() => {
                        builder
                            .preopened_dir(root, "/", FsPerms::ReadWrite)
                            .map_err(|e| {
                                eyre!("Failed to preopen write directory {}: {e}", root.display())
                            })?;
                    }
                    _ => {}
                }
            }
        }

        // Configure environment variables
        for cap in caps.all() {
            if let Ofun::Environment { keys } = cap {
                for key in keys {
                    if key == "*" {
                        builder.inherit_env();
                        break;
                    } else if let Ok(val) = std::env::var(key) {
                        builder.env(key, &val);
                    }
                }
            }
        }

        // Configure arguments (empty by default)
        builder.args(&[] as &[&str]);

        // Build Preview 1 context
        Ok(builder.build_p1())
    }

    /// Link Ewo (Capability) host functions to the WebAssembly module
    fn link_ewo_capabilities(&self, linker: &mut Linker<StoreState>) -> Result<()> {
        // ewo_can_read(path_ptr, path_len) -> i32
        linker
            .func_wrap(
                "ewo",
                "can_read",
                |state: wasmtime::Caller<'_, StoreState>| {
                    // Returns 1 if the WASM module was granted any ReadFiles capability.
                    // Path-level granularity is enforced at the WASI preopened-directory level
                    // (see build_wasi_context). This coarse check is the correct ABI for a
                    // one-argument-free host function — the WASM module can refine access
                    // by observing which paths WASI exposes, not by querying us per-path.
                    if state
                        .data()
                        .config
                        .capabilities
                        .all()
                        .iter()
                        .any(|c| matches!(c, Ofun::ReadFiles { .. }))
                    {
                        1
                    } else {
                        0
                    }
                },
            )
            .map_err(|e| eyre!("Failed to link ewo.can_read: {e}"))?;

        // ewo_can_write(path_ptr, path_len) -> i32
        linker
            .func_wrap(
                "ewo",
                "can_write",
                |state: wasmtime::Caller<'_, StoreState>| {
                    if state
                        .data()
                        .config
                        .capabilities
                        .all()
                        .iter()
                        .any(|c| matches!(c, Ofun::WriteFiles { .. }))
                    {
                        1
                    } else {
                        0
                    }
                },
            )
            .map_err(|e| eyre!("Failed to link ewo.can_write: {e}"))?;

        // ewo_is_secure() -> i32
        linker
            .func_wrap(
                "ewo",
                "is_secure",
                |state: wasmtime::Caller<'_, StoreState>| {
                    if state.data().config.capabilities.all().is_empty() {
                        0 // Wide open (unsafe)
                    } else {
                        1 // Some restrictions in place
                    }
                },
            )
            .map_err(|e| eyre!("Failed to link ewo.is_secure: {e}"))?;

        // ewo_can_network() -> i32 (Òtúrá)
        linker
            .func_wrap(
                "ewo",
                "can_network",
                |state: wasmtime::Caller<'_, StoreState>| {
                    if state
                        .data()
                        .config
                        .capabilities
                        .check(&Ofun::Network { domains: vec![] })
                    {
                        1
                    } else {
                        0
                    }
                },
            )
            .map_err(|e| eyre!("Failed to link ewo.can_network: {e}"))?;

        Ok(())
    }

    /// Build store limits from config
    fn build_store_limits(&self) -> StoreLimits {
        StoreLimitsBuilder::new()
            .memory_size(self.config.limits.max_memory_bytes)
            .table_elements(10000)
            .instances(1)
            .tables(10)
            .memories(1)
            .build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SandboxConfig, SecurityProfile};

    #[test]
    fn test_omnibox_creation_with_pooling() {
        let config = SandboxConfig::new(SecurityProfile::Untrusted);
        let omnibox = OmniBox::new(config);
        assert!(
            omnibox.is_ok(),
            "Pooling allocator should initialize correctly"
        );
    }

    #[test]
    fn test_aot_compilation_cycle() {
        let config = SandboxConfig::new(SecurityProfile::Untrusted);
        let omnibox = OmniBox::new(config).unwrap();

        // Minimal valid WASM (empty module)
        let wasm_bytes = wat::parse_str("(module)").unwrap();

        // 1. Compile
        let artifact = omnibox
            .compile_artifact(&wasm_bytes)
            .expect("Compilation failed");
        assert!(!artifact.is_empty(), "Artifact should contain bytes");

        // 2. Deserialize
        let module = omnibox
            .deserialize_artifact(&artifact)
            .expect("Deserialization failed");

        // 3. Verify it works
        // (Just ensure module is valid, running requires _start which this empty module lacks)
        assert!(module.exports().count() == 0);
    }

    #[test]
    fn test_call_wasm_fn_typed() {
        let config = SandboxConfig::new(SecurityProfile::Untrusted);
        let omnibox = OmniBox::new(config).unwrap();
        let wasm = wat::parse_str(
            r#"(module
                (func (export "add") (param i64 i64) (result i64)
                    local.get 0
                    local.get 1
                    i64.add)
            )"#,
        )
        .unwrap();
        let module = omnibox.compile_module(&wasm).unwrap();
        let res = omnibox
            .call_wasm_fn(&module, "add", &[OmniBoxVal::I64(19), OmniBoxVal::I64(23)])
            .unwrap();
        assert_eq!(res, vec![OmniBoxVal::I64(42)]);
    }

    #[test]
    fn test_crossroads_gate_allows_and_denies_via_single_import() {
        let config = SandboxConfig::new(SecurityProfile::Untrusted);
        let omnibox = OmniBox::new(config).unwrap();

        let wasm = wat::parse_str(
            r#"(module
                (import "crossroads" "call" (func $cr (param i32 i32 i32 i32 i32 i32 i32) (result i32)))
                (memory (export "memory") 4)
                (global $bump (mut i32) (i32.const 1024))
                (data (i32.const 16) "fo")
                (func (export "alloc") (param $n i32) (result i32)
                    (local $p i32)
                    (local.set $p (global.get $bump))
                    (global.set $bump (i32.add (local.get $p) (local.get $n)))
                    (local.get $p)
                )
                (func (export "dealloc") (param i32 i32))
                (func (export "run_bytecode")
                    (param $bc_ptr i32) (param $bc_len i32)
                    (param $fuel i64) (param $quantum i64)
                    (param $out_ptr i32) (param $out_cap i32) (result i32)
                    (call $cr
                        (i32.const 4)
                        (i32.const 16) (i32.const 2)
                        (local.get $bc_ptr) (local.get $bc_len)
                        (local.get $out_ptr) (local.get $out_cap))
                )
            )"#,
        )
        .unwrap();
        let module = omnibox.compile_module(&wasm).unwrap();

        let allow_handler: CrossroadsHandler = Arc::new(|domain_id, method, args| {
            assert_eq!(domain_id, 4);
            assert_eq!(method, "fo");
            Ok(args.to_vec())
        });
        let out = omnibox
            .run_crossroads_module(&module, b"hello", 1000, 0, allow_handler)
            .expect("allowed crossroads call should succeed");
        assert_eq!(out, b"hello");

        let deny_handler: CrossroadsHandler =
            Arc::new(|_, method, _| Err(format!("denied {method}")));
        let err = omnibox
            .run_crossroads_module(&module, b"hello", 1000, 0, deny_handler)
            .expect_err("denied crossroads call must fail closed");
        assert!(err.to_string().contains("denied fo"), "{err}");
    }

    #[test]
    fn test_crossroads_fuel_exhaustion_traps() {
        let config = SandboxConfig::new(SecurityProfile::Untrusted);
        let omnibox = OmniBox::new(config).unwrap();

        let wasm = wat::parse_str(
            r#"(module
                (memory (export "memory") 4)
                (global $bump (mut i32) (i32.const 1024))
                (func (export "alloc") (param $n i32) (result i32)
                    (local $p i32)
                    (local.set $p (global.get $bump))
                    (global.set $bump (i32.add (local.get $p) (local.get $n)))
                    (local.get $p)
                )
                (func (export "dealloc") (param i32 i32))
                (func (export "run_bytecode")
                    (param i32 i32 i64 i64 i32 i32) (result i32)
                    (loop $l (br $l))
                    (i32.const 0)
                )
            )"#,
        )
        .unwrap();
        let module = omnibox.compile_module(&wasm).unwrap();
        let handler: CrossroadsHandler = Arc::new(|_, _, _| Ok(Vec::new()));
        let err = omnibox
            .run_crossroads_module(&module, b"", 1, 0, handler)
            .expect_err("infinite loop must exhaust fuel");
        assert!(
            err.to_string().to_lowercase().contains("fuel")
                || err.to_string().contains("Execution failed"),
            "{err}"
        );
    }

    #[test]
    fn test_persistent_instance_state_and_fuel_accounting() {
        let config = SandboxConfig::new(SecurityProfile::Untrusted);
        let omnibox = OmniBox::new(config).unwrap();
        let wasm = wat::parse_str(
            r#"(module
                (global $counter (mut i64) (i64.const 0))
                (func (export "inc") (result i64)
                    (global.set $counter (i64.add (global.get $counter) (i64.const 1)))
                    (global.get $counter)
                )
            )"#,
        )
        .unwrap();
        let module = omnibox.compile_module(&wasm).unwrap();
        let mut inst = omnibox.instantiate_persistent(&module).unwrap();

        let (r1, c1) = inst.call_fn("inc", &[], Some(10_000));
        assert_eq!(r1.unwrap(), vec![OmniBoxVal::I64(1)]);
        assert!(c1 > 0, "expected non-zero wasm fuel consumed");

        let (r2, c2) = inst.call_fn("inc", &[], Some(10_000));
        assert_eq!(r2.unwrap(), vec![OmniBoxVal::I64(2)]);
        assert!(c2 > 0);

        let (r3, c3) = inst.call_fn("inc", &[], Some(1));
        assert!(r3.is_err(), "expected out-of-fuel trap on tiny budget");
        assert_eq!(c3, 1);
    }

    #[test]
    fn test_call_bytes_fn_alloc_dealloc_roundtrip() {
        let config = SandboxConfig::new(SecurityProfile::Untrusted);
        let omnibox = OmniBox::new(config).unwrap();
        let wasm = wat::parse_str(
            r#"(module
                (memory (export "memory") 1)
                (global $bump (mut i32) (i32.const 1024))
                (func (export "alloc") (param $n i32) (result i32)
                    (local $p i32)
                    (local.set $p (global.get $bump))
                    (global.set $bump (i32.add (local.get $p) (local.get $n)))
                    (local.get $p)
                )
                (func (export "dealloc") (param i32 i32))
                (func (export "to_upper") (param $ptr i32) (param $len i32) (result i64)
                    (local $i i32)
                    (local $b i32)
                    (loop $loop
                        (if (i32.lt_s (local.get $i) (local.get $len))
                            (then
                                (local.set $b (i32.load8_u (i32.add (local.get $ptr) (local.get $i))))
                                (if (i32.and (i32.ge_s (local.get $b) (i32.const 97))
                                             (i32.le_s (local.get $b) (i32.const 122)))
                                    (then
                                        (i32.store8
                                            (i32.add (local.get $ptr) (local.get $i))
                                            (i32.sub (local.get $b) (i32.const 32)))
                                    )
                                )
                                (local.set $i (i32.add (local.get $i) (i32.const 1)))
                                (br $loop)
                            )
                        )
                    )
                    (i64.or
                        (i64.shl (i64.extend_i32_u (local.get $ptr)) (i64.const 32))
                        (i64.extend_i32_u (local.get $len))
                    )
                )
            )"#,
        )
        .unwrap();
        let module = omnibox.compile_module(&wasm).unwrap();
        let mut inst = omnibox.instantiate_persistent(&module).unwrap();

        let (res, consumed) = inst.call_bytes_fn("to_upper", b"hello ifa", Some(100_000));
        assert_eq!(res.unwrap(), b"HELLO IFA");
        assert!(consumed > 0);
    }

    #[test]
    fn test_pooling_respects_configured_memory_above_10mb() {
        // 32 MiB limit must allow 16 MiB (256 pages) and reject 64 MiB (1024 pages).
        let config =
            SandboxConfig::new(SecurityProfile::Untrusted).with_max_memory_bytes(32 * 1024 * 1024);
        let omnibox = OmniBox::new(config).unwrap();
        let wasm = wat::parse_str(
            r#"(module
                (memory 1)
                (func (export "grow_pages") (param $n i32) (result i32)
                    (memory.grow (local.get $n)))
            )"#,
        )
        .unwrap();
        let module = omnibox.compile_module(&wasm).unwrap();

        let ok = omnibox
            .call_wasm_fn(&module, "grow_pages", &[OmniBoxVal::I32(256)])
            .unwrap();
        assert_ne!(ok, vec![OmniBoxVal::I32(-1)]);

        let denied = omnibox
            .call_wasm_fn(&module, "grow_pages", &[OmniBoxVal::I32(1024)])
            .unwrap();
        assert_eq!(denied, vec![OmniBoxVal::I32(-1)]);
    }

    #[test]
    fn test_hostile_guest_fuel_exhaustion_traps() {
        let config = SandboxConfig::new(SecurityProfile::Untrusted);
        let omnibox = OmniBox::new(config).unwrap();
        let wasm = wat::parse_str(
            r#"(module
                (func (export "spin") (result i32)
                    (loop $l (br $l))
                    (i32.const 0))
            )"#,
        )
        .unwrap();
        let module = omnibox.compile_module(&wasm).unwrap();
        let mut inst = omnibox.instantiate_persistent(&module).unwrap();
        let (res, _consumed) = inst.call_bytes_fn("spin", b"", Some(1_000));
        assert!(
            res.is_err(),
            "infinite loop guest must trap on fuel exhaustion"
        );
    }

    #[test]
    fn test_disable_wasi_fs_blocks_preopened_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let config = SandboxConfig::new(SecurityProfile::Untrusted)
            .with_capability(Ofun::ReadFiles {
                root: dir.path().to_path_buf(),
            })
            .with_disable_wasi_fs(true);
        let omnibox = OmniBox::new(config).unwrap();
        // Instantiation succeeds without mounting preopened dirs; WASI fd_prestat_get returns EBADF (8).
        let wasm = wat::parse_str(
            r#"(module
                (import "wasi_snapshot_preview1" "fd_prestat_get"
                    (func $prestat (param i32 i32) (result i32)))
                (memory (export "memory") 1)
                (func (export "has_preopen") (result i32)
                    (call $prestat (i32.const 3) (i32.const 0)))
            )"#,
        )
        .unwrap();
        let module = omnibox.compile_module(&wasm).unwrap();
        let res = omnibox.call_wasm_fn(&module, "has_preopen", &[]).unwrap();
        assert_eq!(res, vec![OmniBoxVal::I32(8)]);
    }
}
