//! # Ifá-Lang WASM Bindings
//!
//! WebAssembly bindings for the Ifá-Lang playground.
//! Bridges the browser to the core Rust runtime.

use ifa_parser::parse;
use ifa_types::IfaError;
use ifa_types::capability::{CapabilitySet, Ofun};
#[cfg(target_arch = "wasm32")]
use ifa_types::odu_metadata::method_name_from_id;
use ifa_types::value_union::IfaValue;
use ifa_vm::Compiler;
use ifa_vm::IfaVM;
use ifa_vm::native::{OduRegistry, VmContext};
use std::sync::{Arc, Mutex};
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
    use ifa_types::capability::CapabilitySet;
    #[cfg(any(target_arch = "wasm32", test))]
    use ifa_types::capability::Ofun;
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

fn build_governed_result(
    vm: &mut IfaVM,
    exec_result: ifa_types::IfaResult<IfaValue>,
    log_to_console: bool,
) -> GovernedRunResult {
    match exec_result {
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

fn err_governed_result(msg: String) -> GovernedRunResult {
    GovernedRunResult {
        success: false,
        output: String::new(),
        error: Some(msg),
        events: "[]".to_string(),
        fuel_remaining: None,
        witness_head: None,
        witness_json: None,
    }
}

/// Extract the host from an `http://` or `https://` URL for `Ofun::Network` allowlist checks.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
fn extract_url_host(url: &str) -> Result<String, String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or_else(|| format!("Otura WASM fetch only allows http/https URLs: '{url}'"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = if let Some(stripped) = host_port.strip_prefix('[') {
        stripped
            .split(']')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    } else {
        host_port
            .split(':')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    if host.is_empty() {
        return Err(format!("Otura WASM fetch URL missing host: '{url}'"));
    }
    Ok(host)
}

#[derive(Clone, Copy)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
enum PendingKind {
    Fetch { structured: bool },
    WebCryptoSha256,
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
struct PendingHostCall {
    kind: PendingKind,
    domain_id: u8,
    method: String,
    args: Vec<IfaValue>,
    #[cfg(target_arch = "wasm32")]
    promise: js_sys::Promise,
}

// SAFETY: wasm32 is single-threaded; on non-wasm32 `PendingHostCall` holds no JS values.
unsafe impl Send for PendingHostCall {}
unsafe impl Sync for PendingHostCall {}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
struct WasmCrossroadsRegistry {
    inner: ifa_std::vm_registry::StdRegistry,
    caps: CapabilitySet,
    pending: Arc<Mutex<Option<PendingHostCall>>>,
}

impl WasmCrossroadsRegistry {
    fn new(caps: CapabilitySet, pending: Arc<Mutex<Option<PendingHostCall>>>) -> Self {
        let mut inner = ifa_std::vm_registry::StdRegistry::new();
        inner.set_capabilities(caps.clone());
        Self {
            inner,
            caps,
            pending,
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn try_intercept_async(
        &self,
        domain_id: u8,
        method: &str,
        args: &[IfaValue],
    ) -> Option<ifa_types::IfaResult<IfaValue>> {
        // Òtúrá (12): allowlisted browser/edge `fetch`
        if domain_id == 12
            && matches!(
                method,
                "get" | "gba" | "fetch" | "ibeere" | "request" | "post" | "fi_ranse"
            )
        {
            let url = match args.first() {
                Some(v) => v.to_string(),
                None => return Some(Err(IfaError::Runtime("Otura fetch requires a URL".into()))),
            };
            let host = match extract_url_host(&url) {
                Ok(h) => h,
                Err(e) => return Some(Err(IfaError::PermissionDenied(e))),
            };
            let req_cap = Ofun::Network {
                domains: vec![host],
            };
            if !self.caps.check(&req_cap) {
                return Some(Err(IfaError::PermissionDenied(format!(
                    "Network access denied by Ofun allowlist for '{url}'"
                ))));
            }

            let init = web_sys::RequestInit::new();
            let http_method = if matches!(method, "post" | "fi_ranse") {
                "POST"
            } else {
                "GET"
            };
            init.set_method(http_method);
            if http_method == "POST"
                && let Some(body) = args.get(1)
            {
                init.set_body(&JsValue::from_str(&body.to_string()));
            }
            let request = match web_sys::Request::new_with_str_and_init(&url, &init) {
                Ok(r) => r,
                Err(e) => {
                    return Some(Err(IfaError::Runtime(format!(
                        "Otura Request init failed: {e:?}"
                    ))));
                }
            };
            let promise = match start_fetch_promise(&request) {
                Ok(p) => p,
                Err(e) => return Some(Err(IfaError::Runtime(e))),
            };
            let mut slot = self.pending.lock().unwrap();
            *slot = Some(PendingHostCall {
                kind: PendingKind::Fetch {
                    structured: matches!(method, "ibeere" | "request"),
                },
                domain_id,
                method: method.to_string(),
                args: args.to_vec(),
                promise,
            });
            return Some(Err(IfaError::Yielded));
        }

        // Ìrẹtẹ̀ (13): host WebCrypto SHA-256
        if domain_id == 13 && matches!(method, "sha256" | "hash" | "se_edi") {
            if !self.caps.check(&Ofun::Crypto) {
                return Some(Err(IfaError::PermissionDenied(
                    "Crypto access denied by Ofun policy".into(),
                )));
            }
            let data = args
                .first()
                .map(|v| v.to_string().into_bytes())
                .unwrap_or_default();
            let promise = match start_webcrypto_sha256(&data) {
                Ok(p) => p,
                Err(e) => return Some(Err(IfaError::Runtime(e))),
            };
            let mut slot = self.pending.lock().unwrap();
            *slot = Some(PendingHostCall {
                kind: PendingKind::WebCryptoSha256,
                domain_id,
                method: method.to_string(),
                args: args.to_vec(),
                promise,
            });
            return Some(Err(IfaError::Yielded));
        }

        None
    }
}

impl OduRegistry for WasmCrossroadsRegistry {
    fn call(
        &self,
        domain_id: u8,
        method_name: &str,
        args: Vec<IfaValue>,
        ctx: &mut VmContext,
    ) -> ifa_types::IfaResult<IfaValue> {
        #[cfg(target_arch = "wasm32")]
        if let Some(res) = self.try_intercept_async(domain_id, method_name, &args) {
            return res;
        }
        self.inner.call(domain_id, method_name, args, ctx)
    }

    fn call_fast(
        &self,
        domain_id: u8,
        method_id: u16,
        args: Vec<IfaValue>,
        ctx: &mut VmContext,
    ) -> ifa_types::IfaResult<IfaValue> {
        #[cfg(target_arch = "wasm32")]
        if let Some(name) = method_name_from_id(domain_id, method_id)
            && let Some(res) = self.try_intercept_async(domain_id, name, &args)
        {
            return res;
        }
        self.inner.call_fast(domain_id, method_id, args, ctx)
    }

    fn clone_registry(&self) -> Box<dyn OduRegistry> {
        Box::new(Self::new(self.caps.clone(), self.pending.clone()))
    }

    fn check_effect(&self, domain_id: u8) -> ifa_types::IfaResult<()> {
        self.inner.check_effect(domain_id)
    }
}

#[cfg(target_arch = "wasm32")]
fn start_fetch_promise(request: &web_sys::Request) -> Result<js_sys::Promise, String> {
    let global = js_sys::global();
    if let Ok(win) = global.clone().dyn_into::<web_sys::Window>() {
        return Ok(win.fetch_with_request(request));
    }
    if let Ok(worker) = global.dyn_into::<web_sys::WorkerGlobalScope>() {
        return Ok(worker.fetch_with_request(request));
    }
    Err("No Window or WorkerGlobalScope available for Otura fetch".into())
}

#[cfg(target_arch = "wasm32")]
fn start_webcrypto_sha256(data: &[u8]) -> Result<js_sys::Promise, String> {
    let global = js_sys::global();
    let crypto = if let Ok(win) = global.clone().dyn_into::<web_sys::Window>() {
        win.crypto()
            .map_err(|e| format!("Window.crypto unavailable: {e:?}"))?
    } else if let Ok(worker) = global.dyn_into::<web_sys::WorkerGlobalScope>() {
        worker
            .crypto()
            .map_err(|e| format!("WorkerGlobalScope.crypto unavailable: {e:?}"))?
    } else {
        return Err("No Window or WorkerGlobalScope available for Irete WebCrypto".into());
    };
    let subtle = crypto.subtle();
    subtle
        .digest_with_str_and_u8_array("SHA-256", data)
        .map_err(|e| format!("SubtleCrypto.digest failed: {e:?}"))
}

#[cfg(target_arch = "wasm32")]
async fn resolve_pending_host_call(pending: PendingHostCall) -> ifa_types::IfaResult<IfaValue> {
    use wasm_bindgen_futures::JsFuture;
    let js_val = JsFuture::from(pending.promise)
        .await
        .map_err(|e| IfaError::Runtime(format!("Host JS Promise rejected: {e:?}")))?;

    match pending.kind {
        PendingKind::Fetch { structured } => {
            let resp: web_sys::Response = js_val
                .dyn_into()
                .map_err(|_| IfaError::Runtime("fetch did not resolve to Response".into()))?;
            let status = resp.status() as i64;
            let ok = resp.ok();
            let text_promise = resp
                .text()
                .map_err(|e| IfaError::Runtime(format!("Response.text() failed: {e:?}")))?;
            let body_js = JsFuture::from(text_promise)
                .await
                .map_err(|e| IfaError::Runtime(format!("Response.text() rejected: {e:?}")))?;
            let body = body_js.as_string().unwrap_or_default();
            if structured {
                let mut map = std::collections::HashMap::new();
                map.insert("status".to_string(), IfaValue::int(status));
                map.insert("ok".to_string(), IfaValue::bool(ok));
                map.insert("body".to_string(), IfaValue::str(body));
                Ok(IfaValue::map(map))
            } else {
                Ok(IfaValue::str(body))
            }
        }
        PendingKind::WebCryptoSha256 => {
            let bytes = js_sys::Uint8Array::new(&js_val).to_vec();
            let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            Ok(IfaValue::str(hex))
        }
    }
}

fn execute_governed(
    source: &str,
    grants_json: &str,
    fuel: Option<u64>,
    witness: bool,
    log_to_console: bool,
) -> GovernedRunResult {
    let caps = match parse_grants_json(grants_json) {
        Ok(c) => c,
        Err(e) => return err_governed_result(e),
    };
    let program = match parse(source) {
        Ok(p) => p,
        Err(e) => return err_governed_result(format!("Parse Error: {e}")),
    };
    let bytecode = match Compiler::new("wasm").compile(&program) {
        Ok(bc) => bc,
        Err(e) => return err_governed_result(format!("Compile Error: {e}")),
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

    let exec_res = vm.execute(&bytecode);
    build_governed_result(&mut vm, exec_res, log_to_console)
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

/// Async Promise-yielding governed runner supporting allowlisted `Otura` `fetch` and host `Irete` WebCrypto.
#[wasm_bindgen]
pub async fn run_governed_async(
    source: String,
    grants_json: String,
    fuel: Option<u64>,
    witness: bool,
) -> GovernedRunResult {
    let caps = match parse_grants_json(&grants_json) {
        Ok(c) => c,
        Err(e) => return err_governed_result(e),
    };
    let program = match parse(&source) {
        Ok(p) => p,
        Err(e) => return err_governed_result(format!("Parse Error: {e}")),
    };
    let bytecode = match Compiler::new("wasm").compile(&program) {
        Ok(bc) => bc,
        Err(e) => return err_governed_result(format!("Compile Error: {e}")),
    };

    let pending: Arc<Mutex<Option<PendingHostCall>>> = Arc::new(Mutex::new(None));
    let registry = WasmCrossroadsRegistry::new(caps, pending.clone());

    let mut vm = IfaVM::new().with_registry(Box::new(registry));
    if let Some(budget) = fuel {
        vm = vm.with_fuel(budget);
    }
    if witness {
        vm = vm.with_witness_record(&bytecode);
    }

    let mut exec_res = vm.execute(&bytecode);
    while matches!(exec_res, Err(IfaError::Yielded)) {
        let pending_call = pending.lock().unwrap().take();
        if let Some(call) = pending_call {
            #[cfg(target_arch = "wasm32")]
            {
                let domain_id = call.domain_id;
                let method = call.method.clone();
                let args = call.args.clone();
                match resolve_pending_host_call(call).await {
                    Ok(val) => {
                        if let Err(e) =
                            vm.record_yielded_witness(domain_id, &method, &args, &val, false)
                        {
                            exec_res = Err(e);
                            break;
                        }
                        if let Err(e) = vm.push_resume_value(val) {
                            exec_res = Err(e);
                            break;
                        }
                    }
                    Err(e) => {
                        exec_res = Err(e);
                        break;
                    }
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let _ = call;
                exec_res = Err(IfaError::Runtime(
                    "Async JS Promise host calls require wasm32 target".into(),
                ));
                break;
            }
        } else {
            #[cfg(target_arch = "wasm32")]
            {
                let _ = wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(
                    &JsValue::UNDEFINED,
                ))
                .await;
            }
        }
        exec_res = vm.resume_execution(&bytecode);
    }

    build_governed_result(&mut vm, exec_res, true)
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

    #[test]
    fn extract_url_host_and_network_allowlist_fail_closed() {
        assert_eq!(
            extract_url_host("https://API.Example.com:8443/v1/data?x=1").unwrap(),
            "api.example.com"
        );
        assert_eq!(
            extract_url_host("http://localhost:3000/ping").unwrap(),
            "localhost"
        );
        assert!(extract_url_host("javascript:alert(1)").is_err());
        assert!(extract_url_host("file:///etc/passwd").is_err());

        let mut caps = CapabilitySet::new();
        caps.grant(Ofun::Network {
            domains: vec!["api.example.com".to_string()],
        });
        assert!(caps.check(&Ofun::Network {
            domains: vec![extract_url_host("https://api.example.com/ok").unwrap()],
        }));
        assert!(!caps.check(&Ofun::Network {
            domains: vec![extract_url_host("https://evil.example.net/steal").unwrap()],
        }));
    }

    #[test]
    fn yielded_crossroads_resumes_and_records_witness() {
        struct MockYieldRegistry {
            yielded_once: Arc<Mutex<bool>>,
        }
        impl OduRegistry for MockYieldRegistry {
            fn call(
                &self,
                _domain_id: u8,
                _method_name: &str,
                _args: Vec<IfaValue>,
                _ctx: &mut VmContext,
            ) -> ifa_types::IfaResult<IfaValue> {
                let mut flag = self.yielded_once.lock().unwrap();
                if !*flag {
                    *flag = true;
                    return Err(IfaError::Yielded);
                }
                Ok(IfaValue::str("already-resumed"))
            }

            fn clone_registry(&self) -> Box<dyn OduRegistry> {
                Box::new(Self {
                    yielded_once: self.yielded_once.clone(),
                })
            }
        }

        let program = parse("ayanmo r = Otura.gba(\"https://api.example.com\");\npada r;").unwrap();
        let bytecode = Compiler::new("yield_test").compile(&program).unwrap();
        let flag = Arc::new(Mutex::new(false));
        let mut vm = IfaVM::new()
            .with_registry(Box::new(MockYieldRegistry {
                yielded_once: flag.clone(),
            }))
            .with_witness_record(&bytecode);

        let first = vm.execute(&bytecode);
        assert!(matches!(first, Err(IfaError::Yielded)));
        assert!(*flag.lock().unwrap());

        let resolved = IfaValue::str("{\"ok\":true}");
        vm.record_yielded_witness(
            12,
            "gba",
            &[IfaValue::str("https://api.example.com")],
            &resolved,
            false,
        )
        .unwrap();
        vm.push_resume_value(resolved).unwrap();

        let final_val = vm.resume_execution(&bytecode).unwrap();
        assert_eq!(final_val.to_string(), "{\"ok\":true}");
        let log = vm.witness.take().unwrap();
        assert_eq!(log.events.len(), 1);
        assert_ne!(log.chain_head, [0u8; 32]);
    }
}
