//! # Ifá-Lang WASM Bindings
//!
//! WebAssembly bindings for the Ifá-Lang playground.
//! Bridges the browser to the core Rust runtime.

use ifa_parser::parse;
use ifa_vm::Compiler;
use ifa_vm::IfaVM;
use wasm_bindgen::prelude::*;

// =============================================================================
// STRUCTURED RESULT
// =============================================================================

/// Structured execution result returned from `run_code`
#[wasm_bindgen]
pub struct RunResult {
    success: bool,
    output: String,
    error: Option<String>,
    events: String,
}

#[wasm_bindgen]
impl RunResult {
    #[wasm_bindgen(getter)]
    pub fn success(&self) -> bool {
        self.success
    }

    #[wasm_bindgen(getter)]
    pub fn output(&self) -> String {
        self.output.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn error(&self) -> Option<String> {
        self.error.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn events(&self) -> String {
        self.events.clone()
    }
}

// =============================================================================
// INTERPRETER WASM EXPORTS
// =============================================================================

/// Run Ifá-Lang code and return the structured RunResult.
/// This runs synchronously as the WASM execution is fast and event-loop yielding
/// belongs at a higher orchestration layer (e.g. Web Workers) rather than fake promises.
#[wasm_bindgen]
pub fn run_code(source: String) -> RunResult {
    // Parse source code
    match parse(&source) {
        Ok(program) => {
            let compiler = Compiler::new("wasm");
            match compiler.compile(&program) {
                Ok(bytecode) => {
                    let mut caps = ifa_types::capability::CapabilitySet::new();
                    caps.grant(ifa_types::capability::Ofun::Stdio);
                    caps.grant(ifa_types::capability::Ofun::Random);
                    caps.grant(ifa_types::capability::Ofun::Time);
                    caps.grant(ifa_types::capability::Ofun::Crypto);

                    let mut registry = ifa_std::vm_registry::StdRegistry::new();
                    registry.set_capabilities(caps);
                    let mut vm = IfaVM::new().with_registry(Box::new(registry));
                    match vm.execute(&bytecode) {
                        Ok(value) => {
                            let history = vm.opon.get_history();
                            let events = serde_json::to_string(&history)
                                .unwrap_or_else(|_| "[]".to_string());
                            let mut printed = String::new();
                            for event in &history {
                                if event.spirit == "Ìrosù"
                                    && (event.action == "fọ̀ (spoke)"
                                        || event.action == "fọ̀ (spoke_raw)"
                                        || event.action == "kígbe (screamed)")
                                {
                                    web_sys::console::log_1(&wasm_bindgen::JsValue::from_str(
                                        &event.value,
                                    ));
                                    printed.push_str(&event.value);
                                    if event.action == "fọ̀ (spoke)"
                                        || event.action == "kígbe (screamed)"
                                    {
                                        printed.push('\n');
                                    }
                                }
                            }
                            let output = if !printed.is_empty() {
                                printed
                            } else {
                                value.to_string()
                            };
                            RunResult {
                                success: true,
                                output,
                                error: None,
                                events,
                            }
                        }
                        Err(e) => RunResult {
                            success: false,
                            output: String::new(),
                            error: Some(format!("Runtime Error: {}", e)),
                            events: "[]".to_string(),
                        },
                    }
                }
                Err(e) => RunResult {
                    success: false,
                    output: String::new(),
                    error: Some(format!("Compile Error: {}", e)),
                    events: "[]".to_string(),
                },
            }
        }
        Err(e) => RunResult {
            success: false,
            output: String::new(),
            error: Some(format!("Parse Error: {}", e)),
            events: "[]".to_string(),
        },
    }
}

/// Format Ifá-Lang source code
#[wasm_bindgen]
pub fn format_code(source: String) -> String {
    let config = ifa_fmt::FormatterConfig::default();
    ifa_fmt::format(&source, config)
}

/// Get version information
#[wasm_bindgen]
pub fn get_version() -> String {
    format!("Ifá-Lang v{} (WASM Core)", env!("CARGO_PKG_VERSION"))
}

/// Cast the Opele and return an Odu name using JS-native Math.random()
#[wasm_bindgen]
pub fn cast_opele() -> String {
    let random_val = js_sys::Math::random();
    let byte = (random_val * 256.0).floor() as u8;
    let odu = ifa_std::opele::Odu::from_byte(byte);
    odu.name()
}

// =============================================================================
// GOVERNED EXECUTION WASM EXPORTS (Capabilities + FuelBudget + WitnessLog)
// =============================================================================

/// Result returned by [`run_governed`] including remaining fuel and witness chain head.
#[wasm_bindgen]
pub struct GovernedRunResult {
    success: bool,
    output: String,
    error: Option<String>,
    events: String,
    fuel_remaining: Option<u64>,
    witness_head: Option<String>,
    witness_json: Option<String>,
}

#[wasm_bindgen]
impl GovernedRunResult {
    #[wasm_bindgen(getter)]
    pub fn success(&self) -> bool {
        self.success
    }

    #[wasm_bindgen(getter)]
    pub fn output(&self) -> String {
        self.output.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn error(&self) -> Option<String> {
        self.error.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn events(&self) -> String {
        self.events.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn fuel_remaining(&self) -> Option<u64> {
        self.fuel_remaining
    }

    #[wasm_bindgen(getter)]
    pub fn witness_head(&self) -> Option<String> {
        self.witness_head.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn witness_json(&self) -> Option<String> {
        self.witness_json.clone()
    }
}

#[derive(serde::Deserialize, Default)]
struct WasmGrants {
    #[serde(default)]
    stdio: bool,
    #[serde(default)]
    time: bool,
    #[serde(default)]
    random: bool,
    #[serde(default)]
    crypto: bool,
    #[serde(default)]
    read: Vec<String>,
    #[serde(default)]
    write: Vec<String>,
    #[serde(default, alias = "network")]
    net: Vec<String>,
    #[serde(default)]
    env: Vec<String>,
    #[serde(default)]
    exec: Vec<String>,
    #[serde(default)]
    bridge: Vec<String>,
}

fn parse_grants_json(grants_json: &str) -> Result<ifa_types::capability::CapabilitySet, String> {
    use ifa_types::capability::{CapabilitySet, Ofun};
    let trimmed = grants_json.trim();
    if trimmed.is_empty() {
        return Ok(CapabilitySet::new());
    }
    let parsed: WasmGrants =
        serde_json::from_str(trimmed).map_err(|e| format!("Invalid grants JSON: {e}"))?;
    let mut caps = CapabilitySet::new();
    if parsed.stdio {
        caps.grant(Ofun::Stdio);
    }
    if parsed.time {
        caps.grant(Ofun::Time);
    }
    if parsed.random {
        caps.grant(Ofun::Random);
    }
    if parsed.crypto {
        caps.grant(Ofun::Crypto);
    }
    for root in parsed.read {
        caps.grant(Ofun::ReadFiles { root: root.into() });
    }
    for root in parsed.write {
        caps.grant(Ofun::WriteFiles { root: root.into() });
    }
    if !parsed.net.is_empty() {
        caps.grant(Ofun::Network {
            domains: parsed.net,
        });
    }
    if !parsed.env.is_empty() {
        caps.grant(Ofun::Environment { keys: parsed.env });
    }
    if !parsed.exec.is_empty() {
        caps.grant(Ofun::Execute {
            programs: parsed.exec,
        });
    }
    for spec in parsed.bridge {
        let (language, target) = match spec.split_once(':') {
            Some((l, t)) => (l.to_string(), t.to_string()),
            None => (spec, "*".to_string()),
        };
        caps.grant(Ofun::Bridge { language, target });
    }
    Ok(caps)
}

fn execute_governed(
    source: &str,
    grants_json: &str,
    fuel: Option<u64>,
    witness: bool,
    log_to_console: bool,
) -> GovernedRunResult {
    let err_result = |msg: String| GovernedRunResult {
        success: false,
        output: String::new(),
        error: Some(msg),
        events: "[]".to_string(),
        fuel_remaining: None,
        witness_head: None,
        witness_json: None,
    };

    let caps = match parse_grants_json(grants_json) {
        Ok(c) => c,
        Err(e) => return err_result(e),
    };
    let program = match parse(source) {
        Ok(p) => p,
        Err(e) => return err_result(format!("Parse Error: {e}")),
    };
    let bytecode = match Compiler::new("wasm").compile(&program) {
        Ok(bc) => bc,
        Err(e) => return err_result(format!("Compile Error: {e}")),
    };

    let mut registry = ifa_std::vm_registry::StdRegistry::new();
    registry.set_capabilities(caps);

    let mut vm = IfaVM::new().with_registry(Box::new(registry));
    if let Some(budget) = fuel {
        vm = vm.with_fuel(budget);
    }
    if witness {
        vm = vm.with_witness_record(&bytecode);
    }

    match vm.execute(&bytecode) {
        Ok(value) => {
            let history = vm.opon.get_history();
            let events = serde_json::to_string(&history).unwrap_or_else(|_| "[]".to_string());
            let mut printed = String::new();
            for event in &history {
                if event.spirit == "Ìrosù"
                    && (event.action == "fọ̀ (spoke)"
                        || event.action == "fọ̀ (spoke_raw)"
                        || event.action == "kígbe (screamed)")
                {
                    if log_to_console {
                        #[cfg(target_arch = "wasm32")]
                        web_sys::console::log_1(&wasm_bindgen::JsValue::from_str(&event.value));
                    }
                    printed.push_str(&event.value);
                    if event.action == "fọ̀ (spoke)" || event.action == "kígbe (screamed)" {
                        printed.push('\n');
                    }
                }
            }
            let output = if !printed.is_empty() {
                printed
            } else {
                value.to_string()
            };
            let fuel_remaining = vm.remaining_fuel();
            let (witness_head, witness_json) = match vm.witness.take() {
                Some(log) => {
                    let head: String = log.chain_head.iter().map(|b| format!("{b:02x}")).collect();
                    let json = serde_json::to_string(&serde_json::json!({
                        "bytecode_hash": log.bytecode_hash,
                        "chain_head": head,
                        "events_count": log.events.len(),
                    }))
                    .ok();
                    (Some(head), json)
                }
                None => (None, None),
            };
            GovernedRunResult {
                success: true,
                output,
                error: None,
                events,
                fuel_remaining,
                witness_head,
                witness_json,
            }
        }
        Err(e) => GovernedRunResult {
            success: false,
            output: String::new(),
            error: Some(format!("Runtime Error: {e}")),
            events: "[]".to_string(),
            fuel_remaining: vm.remaining_fuel(),
            witness_head: None,
            witness_json: None,
        },
    }
}

/// Run Ifá-Lang code in browser/edge JS under explicit JSON `grants_json`, `fuel`, and `witness`.
#[wasm_bindgen]
pub fn run_governed(
    source: String,
    grants_json: String,
    fuel: Option<u64>,
    witness: bool,
) -> GovernedRunResult {
    execute_governed(&source, &grants_json, fuel, witness, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn governed_run_enforces_grants_fuel_and_witness() {
        let ok = execute_governed(
            "Irosu.fo(\"ok\");\npada 42;",
            r#"{"stdio": true}"#,
            Some(5_000),
            true,
            false,
        );
        assert!(ok.success(), "error: {:?}", ok.error());
        assert_eq!(ok.output().trim(), "ok");
        assert!(ok.fuel_remaining().unwrap() < 5_000);
        assert!(ok.witness_head().is_some());
        assert!(ok.witness_json().unwrap().contains("events_count"));

        let denied = execute_governed("Irosu.fo(\"no\");", "{}", Some(5_000), false, false);
        assert!(!denied.success());
        assert!(
            denied.error().unwrap().contains("PermissionDenied")
                || denied.error().unwrap().contains("capability")
        );

        let oom = execute_governed(
            "ayanmo i = 0;\nnigba (i < 10000) {\n i = i + 1;\n}",
            "{}",
            Some(50),
            false,
            false,
        );
        assert!(!oom.success());
        assert!(oom.error().unwrap().contains("fuel exhausted"));
    }
}
