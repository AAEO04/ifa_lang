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
pub use ifa_types::pack::{AseCert, verify_ase_chain};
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
    #[error("certificate error: {0}")]
    Certificate(String),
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

    /// Create a new [`Engine`] governed by a verified Àṣẹ capability certificate chain.
    ///
    /// Enforces `cert_caps` (intersected with `config.capabilities` if non-empty) and caps
    /// `config.fuel` to the leaf certificate's `fuel_slice`.
    pub fn from_ase_chain(
        mut config: RunConfig,
        certs: &[AseCert],
        trusted_root_pk: Option<&[u8]>,
        now_unix_secs: u64,
    ) -> Result<Self, SdkError> {
        let mut crypto_caps = CapabilitySet::new();
        crypto_caps.grant(Ofun::Crypto);
        let irete = ifa_std::odu::irete::Irete::new(ifa_std::esu::Esu::new(crypto_caps));
        let sha256_fn = |data: &[u8]| -> [u8; 32] {
            use ring::digest::{Context, SHA256};
            let mut ctx = Context::new(&SHA256);
            ctx.update(data);
            let digest = ctx.finish();
            let mut out = [0u8; 32];
            out.copy_from_slice(digest.as_ref());
            out
        };
        let verify_fn = |pk: &[u8], payload: &[u8], sig: &[u8]| -> Result<bool, String> {
            irete
                .ed25519_verify(pk, payload, sig)
                .map_err(|e| format!("Àṣẹ certificate verify error: {e}"))
        };
        let cert_caps = verify_ase_chain(
            certs,
            trusted_root_pk,
            now_unix_secs,
            &sha256_fn,
            &verify_fn,
        )
        .map_err(SdkError::Certificate)?;

        if config.capabilities.all().is_empty() {
            config.capabilities = cert_caps;
        } else {
            config.capabilities = config.capabilities.intersect(&cert_caps);
        }
        if let Some(leaf_fuel) = certs.last().and_then(|c| c.fuel_slice) {
            config.fuel = Some(config.fuel.map_or(leaf_fuel, |f| f.min(leaf_fuel)));
        }
        Ok(Self::new(config))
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
        assert!(
            matches!(denied, SdkError::Runtime(IfaError::PermissionDenied(_))),
            "expected PermissionDenied, got {denied:?}"
        );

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

    #[test]
    fn engine_enforces_ase_cert_chain_and_fuel_slice() {
        use ifa_types::pack::ase_cert_signing_payload;
        let mut crypto_caps = CapabilitySet::new();
        crypto_caps.grant(Ofun::Crypto);
        let irete = ifa_std::odu::irete::Irete::new(ifa_std::esu::Esu::new(crypto_caps));
        let (root_priv, root_pub) = irete.ed25519_generate().unwrap();
        let (_leaf_priv, leaf_pub) = irete.ed25519_generate().unwrap();

        let mut root_cert = AseCert {
            issuer_key: root_pub.clone(),
            subject_key: leaf_pub,
            capabilities: vec![Ofun::Stdio],
            odu_grid: OduGrid::ALL.as_bytes(),
            deny_grid: [0; 32],
            fuel_slice: Some(2_000),
            expiry_unix_secs: Some(2_000),
            parent_hash: None,
            signature: Vec::new(),
        };
        let payload = ase_cert_signing_payload(&root_cert).unwrap();
        root_cert.signature = irete.ed25519_sign(&root_priv, &payload).unwrap();

        let engine = Engine::from_ase_chain(
            RunConfig {
                fuel: Some(50_000),
                witness: true,
                ..Default::default()
            },
            &[root_cert.clone()],
            Some(&root_pub),
            1_000,
        )
        .expect("valid Àṣẹ cert should construct Engine");

        let out = engine
            .run_source("Irosu.fo(\"sdk-ase\");\npada 7;")
            .expect("Stdio granted by Àṣẹ cert should succeed");
        assert_eq!(out.value, IfaValue::int(7));
        assert!(out.fuel_remaining.unwrap() <= 2_000);

        let denied = engine
            .run_source("Odi.ka(\"secret.txt\");")
            .expect_err("ReadFiles not in Àṣẹ cert must fail");
        assert!(
            matches!(denied, SdkError::Runtime(IfaError::PermissionDenied(_))),
            "expected PermissionDenied, got {denied:?}"
        );

        let expired =
            Engine::from_ase_chain(RunConfig::default(), &[root_cert], Some(&root_pub), 3_000);
        assert!(matches!(expired, Err(SdkError::Certificate(_))));
    }
}
