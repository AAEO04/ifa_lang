//! # Ifá-Lang Embedding SDK (`ifa-sdk`)
//!
//! High-level Rust host API for executing untrusted or AI-generated Ifá programs
//! under explicit `Ofun` capability grants, conserved `FuelBudget`, `Coop.host`
//! bridge callbacks, and SHA-256 `WitnessLog` receipts.

use ifa_babalawo::{BabalawoConfig, Severity, analyze_program};
use ifa_std::vm_registry::StdRegistry;
use ifa_types::target::Target;
use ifa_vm::bytecode::Bytecode;
use ifa_vm::error::IfaError;
use ifa_vm::native::OduRegistry;
use ifa_vm::vm::IfaVM;
use ifa_vm::witness::WitnessLog;

pub use ifa_types::capability::{CapabilitySet, OduGrid, Ofun};
pub use ifa_types::value_union::IfaValue;
pub use ifa_vm::error::IfaResult;
pub use ifa_vm::witness::{CrossroadsEvent, WitnessMode};

/// Errors returned by [`Engine`] operations.
#[derive(Debug, thiserror::Error)]
pub enum SdkError {
    #[error("parse error: {0}")]
    Parse(String),
    #[error("static analysis failed: {0}")]
    Analysis(String),
    #[error("compile error: {0}")]
    Compile(String),
    #[error("runtime error: {0}")]
    Runtime(#[from] IfaError),
}

/// Execution policy and telemetry settings for [`Engine`].
#[derive(Debug, Clone, Default)]
pub struct RunConfig {
    /// Explicit authority granted to the guest program.
    pub capabilities: CapabilitySet,
    /// Optional conserved execution fuel budget (ticks).
    pub fuel: Option<u64>,
    /// Optional wall-clock Orí limit per crossroads call (milliseconds).
    pub ori_limit_ms: Option<u64>,
    /// Optional cooperative scheduler tick quantum.
    pub task_quantum: Option<usize>,
    /// When `true`, record every `crossroads` crossing into `WitnessLog`.
    pub witness: bool,
    /// When `true`, run Babalawo static analysis before compiling source.
    pub babalawo: bool,
    /// When `true` (and `babalawo` is enabled), escalate warnings to errors.
    pub babalawo_strict: bool,
}

/// Result of running or replaying an Ifá program in [`Engine`].
#[derive(Debug, Clone)]
pub struct RunOutput {
    /// Final return value (or `IfaValue::Null`).
    pub value: IfaValue,
    /// Remaining fuel ticks (`None` if fuel was unlimited).
    pub fuel_remaining: Option<u64>,
    /// Recorded or replayed `WitnessLog` (when witnessing was enabled).
    pub witness: Option<WitnessLog>,
    /// Hex-encoded SHA-256 `chain_head` of `witness` (when present).
    pub chain_head_hex: Option<String>,
}

/// Embeddable governed Ifá execution engine.
pub struct Engine {
    config: RunConfig,
    registry: StdRegistry,
}

impl Engine {
    /// Create a new [`Engine`] with the given [`RunConfig`].
    pub fn new(config: RunConfig) -> Self {
        let mut registry = StdRegistry::new();
        registry.set_capabilities(config.capabilities.clone());
        Self { config, registry }
    }

    /// Register a host function callable from Ifá via `Coop.host(namespace, name, args)`.
    ///
    /// Every invocation is gated by `required_cap`, metered by `FuelBudget`, and
    /// recorded in `WitnessLog` (redacted to `__REDACTED__:<sha256>` when `is_secret` is true).
    pub fn register_bridge_fn<F>(
        &self,
        namespace: impl Into<String>,
        name: impl Into<String>,
        required_cap: Ofun,
        is_secret: bool,
        handler: F,
    ) where
        F: Fn(&[IfaValue]) -> IfaResult<IfaValue> + Send + Sync + 'static,
    {
        self.registry
            .register_bridge_fn(namespace, name, required_cap, is_secret, handler);
    }

    /// Parse, optionally analyze, compile, and execute Ifá source code.
    pub fn run_source(&self, source: &str) -> Result<RunOutput, SdkError> {
        let bytecode = self.compile_source(source)?;
        self.run_bytecode(&bytecode)
    }

    /// Execute precompiled [`Bytecode`] under this engine's policy and bridge registry.
    pub fn run_bytecode(&self, bytecode: &Bytecode) -> Result<RunOutput, SdkError> {
        let mut vm = self.build_vm(bytecode, None);
        vm.registry = Some(std::sync::Arc::from(self.registry.clone_registry()));
        let value = vm.execute_to_completion(bytecode)?;
        Ok(Self::collect_output(vm, value))
    }

    /// Deterministically replay Ifá source code against a recorded [`WitnessLog`]
    /// without invoking host I/O.
    pub fn replay_source(&self, source: &str, log: WitnessLog) -> Result<RunOutput, SdkError> {
        let bytecode = self.compile_source(source)?;
        self.replay_bytecode(&bytecode, log)
    }

    /// Deterministically replay precompiled [`Bytecode`] against a recorded [`WitnessLog`].
    pub fn replay_bytecode(
        &self,
        bytecode: &Bytecode,
        log: WitnessLog,
    ) -> Result<RunOutput, SdkError> {
        let mut vm = self.build_vm(bytecode, Some(log));
        vm.registry = Some(std::sync::Arc::from(self.registry.clone_registry()));
        let value = vm.execute_to_completion(bytecode)?;
        Ok(Self::collect_output(vm, value))
    }

    /// Compile Ifá source code (running Babalawo if `config.babalawo` is enabled).
    pub fn compile_source(&self, source: &str) -> Result<Bytecode, SdkError> {
        let program = ifa_parser::parse(source).map_err(|e| SdkError::Parse(e.to_string()))?;
        if self.config.babalawo {
            let (baba, _) = analyze_program(
                &program,
                "<sdk>",
                BabalawoConfig {
                    target: Target::Native,
                    include_wisdom: false,
                    taboos: Vec::new(),
                },
            );
            let has_errors = baba.error_count() > 0
                || (self.config.babalawo_strict
                    && baba
                        .diagnostics
                        .iter()
                        .any(|d| d.severity == Severity::Warning));
            if has_errors {
                return Err(SdkError::Analysis(baba.format()));
            }
        }
        ifa_compiler::compile(source).map_err(|e| SdkError::Compile(e.to_string()))
    }

    fn build_vm(&self, bytecode: &Bytecode, replay: Option<WitnessLog>) -> IfaVM {
        let mut vm = IfaVM::new();
        if let Some(fuel) = self.config.fuel {
            vm = vm.with_fuel(fuel);
        }
        if let Some(ori) = self.config.ori_limit_ms {
            vm.ori_limit = Some(ori);
        }
        if let Some(quantum) = self.config.task_quantum {
            vm = vm.with_task_quantum(quantum);
        }
        if let Some(log) = replay {
            vm = vm.with_witness_replay(log);
        } else if self.config.witness {
            vm = vm.with_witness_record(bytecode);
        }
        vm
    }

    fn collect_output(mut vm: IfaVM, value: IfaValue) -> RunOutput {
        let fuel_remaining = vm.remaining_fuel();
        let witness = vm.witness.take();
        let chain_head_hex = witness
            .as_ref()
            .map(|w| w.chain_head.iter().map(|b| format!("{b:02x}")).collect());
        RunOutput {
            value,
            fuel_remaining,
            witness,
            chain_head_hex,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_runs_source_with_fuel_and_stdio_capability() {
        let mut caps = CapabilitySet::new();
        caps.grant(Ofun::Stdio);
        let engine = Engine::new(RunConfig {
            capabilities: caps,
            fuel: Some(5_000),
            witness: true,
            ..Default::default()
        });
        let out = engine
            .run_source("ayanmo x = 6 * 7;\nIrosu.fo(x);\npada x;")
            .expect("execution should succeed");
        assert_eq!(out.value, IfaValue::int(42));
        assert!(out.fuel_remaining.unwrap() < 5_000);
        assert!(out.chain_head_hex.is_some());
    }

    #[test]
    fn engine_denies_undeclared_capabilities_and_exhausts_fuel() {
        let engine = Engine::new(RunConfig {
            capabilities: CapabilitySet::new(),
            fuel: Some(1_000),
            ..Default::default()
        });
        let denied = engine
            .run_source("Odi.ka(\"secret.txt\");")
            .expect_err("undeclared read must fail closed");
        assert!(matches!(
            denied,
            SdkError::Runtime(IfaError::PermissionDenied(_))
        ));

        let low_fuel_engine = Engine::new(RunConfig {
            capabilities: CapabilitySet::new(),
            fuel: Some(50),
            ..Default::default()
        });
        let oom = low_fuel_engine
            .run_source("ayanmo i = 0;\nnigba (i < 10000) {\n    i = i + 1;\n}")
            .expect_err("long loop must exhaust FuelBudget");
        assert!(
            matches!(oom, SdkError::Runtime(IfaError::FuelExhausted { .. }))
                || oom.to_string().contains("fuel exhausted"),
            "expected FuelExhausted, got {oom:?}"
        );
    }

    #[test]
    fn engine_host_bridge_records_and_replays_witness() {
        let mut caps = CapabilitySet::new();
        caps.grant(Ofun::Bridge {
            language: "host".into(),
            target: "kv:get".into(),
        });
        let engine = Engine::new(RunConfig {
            capabilities: caps,
            fuel: Some(5_000),
            witness: true,
            ..Default::default()
        });
        engine.register_bridge_fn(
            "kv",
            "get",
            Ofun::Bridge {
                language: "host".into(),
                target: "kv:get".into(),
            },
            false,
            |args| {
                let k = args.first().map(|v| v.to_string()).unwrap_or_default();
                Ok(IfaValue::str(format!("v:{k}")))
            },
        );

        let src = r#"pada Coop.host("kv", "get", ["port"]);"#;
        let live = engine
            .run_source(src)
            .expect("live host bridge should work");
        assert_eq!(live.value, IfaValue::str("v:port"));
        let log = live.witness.clone().expect("witness log expected");
        let expected_head = log.chain_head;

        let replay_log = WitnessLog::replay(log.bytecode_hash, log.events);
        let replayed = engine
            .replay_source(src, replay_log)
            .expect("replay should succeed");
        assert_eq!(replayed.value, IfaValue::str("v:port"));
        assert!(replayed.witness.unwrap().verify_head(&expected_head));
    }
}
