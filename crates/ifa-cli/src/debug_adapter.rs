//! Debug Adapter Protocol (DAP) Implementation for Ifá-Lang Bytecode VM.
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use ifa_types::{Bytecode, IfaValue, OpCode};
use ifa_vm::IfaVM;

struct DebugServer {
    vm: Option<IfaVM>,
    bytecode: Option<Bytecode>,
    program_path: Option<PathBuf>,
    breakpoints: HashMap<String, Vec<u32>>,
    step_mode: StepMode,
    target_depth: usize,
    stop_on_entry: bool,
    has_started: bool,
    /// Temporary table of compound values (`List`/`Map`) inspectable during the current stop.
    /// Assigned `variablesReference` IDs starting at `COMPOUND_REF_BASE`.
    compound_vars: Vec<IfaValue>,
}

const GLOBALS_REF: u64 = 1;
const COMPOUND_REF_BASE: u64 = 1000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum StepMode {
    None,
    StepIn,
    StepOver,
    StepOut,
    Continue,
}

impl DebugServer {
    fn new() -> Self {
        Self {
            vm: None,
            bytecode: None,
            program_path: None,
            breakpoints: HashMap::new(),
            step_mode: StepMode::None,
            target_depth: 0,
            stop_on_entry: false,
            has_started: false,
            compound_vars: Vec::new(),
        }
    }

    fn load_program(&mut self, file: PathBuf) -> Result<(), String> {
        let source_code = std::fs::read_to_string(&file)
            .map_err(|e| format!("Failed to read {}: {}", file.display(), e))?;
        let program = ifa_parser::parse(&source_code).map_err(|e| format!("Parse error: {}", e))?;

        let display_name = file.display().to_string();
        let bytecode = ifa_vm::Compiler::new(&display_name)
            .compile(&program)
            .map_err(|e| format!("Compile error: {}", e))?;

        let mut registry = ifa_std::vm_registry::StdRegistry::new();
        let mut caps = crate::declared_capabilities(&file)
            .ok()
            .flatten()
            .unwrap_or_default();
        caps.grant(ifa_sandbox::Ofun::Stdio);
        let program_dir = file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        caps.grant(ifa_sandbox::Ofun::ReadFiles {
            root: program_dir.to_path_buf(),
        });
        registry.set_capabilities(caps);

        let mut vm = IfaVM::with_file(&file).with_registry(Box::new(registry));
        vm.ctx.ip = 0;
        vm.ctx.halted = false;
        let _ = vm.ikin.load_from_bytecode(&bytecode);

        let (stack_cap, _frame_cap) = bytecode.opon_size.limits();
        if let Some(cap) = stack_cap {
            vm.ctx.stack.reserve(cap);
        }

        self.vm = Some(vm);
        self.bytecode = Some(bytecode);
        self.program_path = Some(file);
        self.has_started = false;
        self.compound_vars.clear();
        Ok(())
    }

    fn matches_program_path(&self, candidate: &str) -> bool {
        let cand_path = Path::new(candidate);
        if let Some(prog) = &self.program_path
            && paths_match(prog, cand_path)
        {
            return true;
        }
        if let Some(bc) = &self.bytecode {
            return paths_match(Path::new(&bc.source_name), cand_path);
        }
        false
    }

    fn active_breakpoint_lines(&self, bytecode: &Bytecode) -> HashSet<u32> {
        let mut resolved = HashSet::new();
        for (src, lines) in &self.breakpoints {
            if self.matches_program_path(src) {
                for &req_line in lines {
                    if let Some(actual) = bytecode.resolve_breakpoint_line(req_line) {
                        resolved.insert(actual);
                    }
                }
            }
        }
        resolved
    }

    fn register_compound(&mut self, val: &IfaValue) -> u64 {
        match val {
            IfaValue::List(items) if !items.borrow().is_empty() => {
                let idx = self.compound_vars.len() as u64;
                self.compound_vars.push(val.clone());
                COMPOUND_REF_BASE + idx
            }
            IfaValue::Map(entries) if !entries.borrow().is_empty() => {
                let idx = self.compound_vars.len() as u64;
                self.compound_vars.push(val.clone());
                COMPOUND_REF_BASE + idx
            }
            _ => 0,
        }
    }

    fn format_debug_value(&mut self, val: &IfaValue) -> (String, &'static str, u64) {
        let ty = val.type_name();
        let child_ref = self.register_compound(val);
        let text = match val {
            IfaValue::Str(s) => format!("{:?}", s.as_str()),
            IfaValue::List(items) => format!("List({})", items.borrow().len()),
            IfaValue::Map(entries) => format!("Map({})", entries.borrow().len()),
            IfaValue::Fn(f) => format!("<ese {}>", f.name),
            IfaValue::Closure(c) => format!("<closure {}>", c.borrow().fn_data.name),
            other => format!("{}", other),
        };
        (text, ty, child_ref)
    }
}

fn paths_match(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => {
            if cfg!(windows) {
                ca.to_string_lossy()
                    .eq_ignore_ascii_case(&cb.to_string_lossy())
            } else {
                ca == cb
            }
        }
        _ => {
            let na = a.to_string_lossy().replace('\\', "/");
            let nb = b.to_string_lossy().replace('\\', "/");
            let (na_cmp, nb_cmp) = if cfg!(windows) {
                (na.to_lowercase(), nb.to_lowercase())
            } else {
                (na, nb)
            };
            if na_cmp == nb_cmp {
                return true;
            }
            // Only allow suffix matching when one side is a relative path at a `/` boundary.
            if !a.is_absolute() {
                let rel = na_cmp.trim_start_matches("./");
                return nb_cmp.ends_with(&format!("/{}", rel));
            }
            if !b.is_absolute() {
                let rel = nb_cmp.trim_start_matches("./");
                return na_cmp.ends_with(&format!("/{}", rel));
            }
            false
        }
    }
}

fn unwrap_slot_value(val: &IfaValue) -> Option<IfaValue> {
    match val {
        IfaValue::Moved => None,
        IfaValue::Upvalue(cell) => {
            let cell_ref = cell.borrow();
            let inner = cell_ref.try_lock().ok()?.clone();
            if matches!(inner, IfaValue::Moved) {
                None
            } else {
                Some(inner)
            }
        }
        other => Some(other.clone()),
    }
}

pub fn run_debug_session(initial_file: Option<PathBuf>) -> color_eyre::Result<()> {
    eprintln!("Starting Ifá-Lang Bytecode DAP Server...");

    let mut server = DebugServer::new();
    if let Some(file) = initial_file {
        server
            .load_program(file)
            .map_err(|e| color_eyre::eyre::eyre!(e))?;
    }

    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut stdout = io::stdout();

    run_dap_loop(&mut reader, &mut stdout, &mut server)
}

fn run_dap_loop(
    reader: &mut dyn BufRead,
    writer: &mut dyn Write,
    server: &mut DebugServer,
) -> color_eyre::Result<()> {
    loop {
        let mut content_length = 0usize;
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) => return Ok(()),
                Ok(_) => {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = trimmed.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                        && let Ok(len) = v.trim().parse::<usize>()
                    {
                        content_length = len;
                    }
                }
                Err(_) => return Ok(()),
            }
        }

        if content_length == 0 {
            continue;
        }

        let mut body = vec![0u8; content_length];
        if reader.read_exact(&mut body).is_err() {
            return Ok(());
        }

        let request: Value = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => continue,
        };

        if let Some(type_val) = request.get("type")
            && type_val == "request"
            && let Some(command) = request.get("command").and_then(|v| v.as_str())
        {
            let seq = request.get("seq").unwrap_or(&json!(0)).clone();
            let should_exit = handle_request(command, seq, &request, writer, server)?;
            if should_exit {
                return Ok(());
            }
        }
    }
}

/// Returns `Ok(true)` when the session should exit (`disconnect`/`terminate`).
fn handle_request(
    command: &str,
    seq: Value,
    request: &Value,
    writer: &mut dyn Write,
    server: &mut DebugServer,
) -> color_eyre::Result<bool> {
    match command {
        "initialize" => {
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": "initialize",
                "body": {
                    "supportsConfigurationDoneRequest": true,
                    "supportsEvaluateForHovers": true,
                }
            });
            send_message(writer, &response)?;
            let event = json!({ "type": "event", "event": "initialized", "seq": 0 });
            send_message(writer, &event)?;
        }
        "launch" | "attach" => {
            if let Some(args) = request.get("arguments") {
                if let Some(stop) = args.get("stopOnEntry").and_then(|v| v.as_bool()) {
                    server.stop_on_entry = stop;
                }
                if let Some(prog) = args.get("program").and_then(|p| p.as_str())
                    && let Err(err) = server.load_program(PathBuf::from(prog))
                {
                    let response = json!({
                        "type": "response",
                        "request_seq": seq,
                        "success": false,
                        "command": command,
                        "message": err,
                    });
                    send_message(writer, &response)?;
                    return Ok(false);
                }
            }
            if server.vm.is_none() || server.bytecode.is_none() {
                let response = json!({
                    "type": "response",
                    "request_seq": seq,
                    "success": false,
                    "command": command,
                    "message": "No program loaded: pass --file <PATH> or provide arguments.program in launch",
                });
                send_message(writer, &response)?;
                return Ok(false);
            }
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": command
            });
            send_message(writer, &response)?;
        }
        "setBreakpoints" => {
            if let Some(args) = request.get("arguments")
                && let Some(source) = args
                    .get("source")
                    .and_then(|s| s.get("path"))
                    .and_then(|p| p.as_str())
            {
                let mut req_lines = Vec::new();
                if let Some(arr) = args.get("breakpoints").and_then(|b| b.as_array()) {
                    for bp in arr {
                        if let Some(line) = bp.get("line").and_then(|l| l.as_u64()) {
                            req_lines.push(line as u32);
                        }
                    }
                }

                let matches_loaded = server.matches_program_path(source);
                let mut bp_responses = Vec::with_capacity(req_lines.len());
                for &line in &req_lines {
                    if matches_loaded && let Some(bc) = &server.bytecode {
                        if let Some(resolved) = bc.resolve_breakpoint_line(line) {
                            bp_responses.push(json!({ "verified": true, "line": resolved }));
                        } else {
                            bp_responses.push(json!({ "verified": false, "line": line }));
                        }
                    } else {
                        bp_responses.push(json!({ "verified": true, "line": line }));
                    }
                }

                server.breakpoints.insert(source.to_string(), req_lines);

                let response = json!({
                    "type": "response",
                    "request_seq": seq,
                    "success": true,
                    "command": "setBreakpoints",
                    "body": { "breakpoints": bp_responses }
                });
                send_message(writer, &response)?;
                return Ok(false);
            }
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": "setBreakpoints",
                "body": { "breakpoints": [] }
            });
            send_message(writer, &response)?;
        }
        "configurationDone" => {
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": "configurationDone"
            });
            send_message(writer, &response)?;

            if server.stop_on_entry {
                server.has_started = true;
                server.step_mode = StepMode::None;
                send_stopped(writer, "entry")?;
            } else {
                server.step_mode = StepMode::Continue;
                run_vm(server, writer)?;
            }
        }
        "threads" => {
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": "threads",
                "body": {
                    "threads": [ { "id": 1, "name": "Main Thread" } ]
                }
            });
            send_message(writer, &response)?;
        }
        "stackTrace" => {
            let mut frames_json = Vec::new();
            let mut total_frames = 0usize;
            if let (Some(vm), Some(bytecode)) = (&server.vm, &server.bytecode) {
                let trace = vm.stack_trace(bytecode);
                total_frames = trace.len();

                let start_frame = request
                    .get("arguments")
                    .and_then(|a| a.get("startFrame"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as usize;
                let levels = request
                    .get("arguments")
                    .and_then(|a| a.get("levels"))
                    .and_then(|v| v.as_u64())
                    .map(|v| v as usize)
                    .filter(|&v| v > 0)
                    .unwrap_or(total_frames);

                let source_path = server
                    .program_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| bytecode.source_name.clone());
                let source_short = Path::new(&source_path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&source_path)
                    .to_string();

                for (id, frame) in trace.iter().enumerate().skip(start_frame).take(levels) {
                    frames_json.push(json!({
                        "id": id,
                        "name": frame.name,
                        "line": frame.line,
                        "column": 1,
                        "source": {
                            "name": source_short,
                            "path": source_path,
                        }
                    }));
                }
            }
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": "stackTrace",
                "body": {
                    "stackFrames": frames_json,
                    "totalFrames": total_frames
                }
            });
            send_message(writer, &response)?;
        }
        "scopes" => {
            let frame_id = request
                .get("arguments")
                .and_then(|a| a.get("frameId"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let locals_ref = (frame_id + 1) * 2;
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": "scopes",
                "body": {
                    "scopes": [
                        { "name": "Locals", "variablesReference": locals_ref, "expensive": false },
                        { "name": "Globals", "variablesReference": GLOBALS_REF, "expensive": false }
                    ]
                }
            });
            send_message(writer, &response)?;
        }
        "variables" => {
            let ref_id = request
                .get("arguments")
                .and_then(|a| a.get("variablesReference"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);

            let vars_json = collect_variables(server, ref_id);
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": "variables",
                "body": { "variables": vars_json }
            });
            send_message(writer, &response)?;
        }
        "evaluate" => {
            let expr = request
                .get("arguments")
                .and_then(|a| a.get("expression"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let frame_id = request
                .get("arguments")
                .and_then(|a| a.get("frameId"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;

            if let Some(val) = lookup_variable_by_name(server, frame_id, expr) {
                let (text, ty, child_ref) = server.format_debug_value(&val);
                let response = json!({
                    "type": "response",
                    "request_seq": seq,
                    "success": true,
                    "command": "evaluate",
                    "body": {
                        "result": text,
                        "type": ty,
                        "variablesReference": child_ref
                    }
                });
                send_message(writer, &response)?;
            } else {
                let response = json!({
                    "type": "response",
                    "request_seq": seq,
                    "success": false,
                    "command": "evaluate",
                    "message": format!("Undefined variable '{}'", expr)
                });
                send_message(writer, &response)?;
            }
        }
        "continue" => {
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": "continue",
                "body": { "allThreadsContinued": true }
            });
            send_message(writer, &response)?;
            server.step_mode = StepMode::Continue;
            run_vm(server, writer)?;
        }
        "next" => {
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": "next"
            });
            send_message(writer, &response)?;
            if let Some(vm) = &server.vm {
                server.target_depth = vm.ctx.frames.len();
            }
            server.step_mode = StepMode::StepOver;
            run_vm(server, writer)?;
        }
        "stepIn" => {
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": "stepIn"
            });
            send_message(writer, &response)?;
            server.step_mode = StepMode::StepIn;
            run_vm(server, writer)?;
        }
        "stepOut" => {
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": "stepOut"
            });
            send_message(writer, &response)?;
            if let Some(vm) = &server.vm {
                server.target_depth = vm.ctx.frames.len().saturating_sub(1);
            }
            server.step_mode = StepMode::StepOut;
            run_vm(server, writer)?;
        }
        "disconnect" | "terminate" => {
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": command
            });
            send_message(writer, &response)?;
            return Ok(true);
        }
        _ => {
            let response = json!({
                "type": "response",
                "request_seq": seq,
                "success": false,
                "command": command,
                "message": format!("Unsupported DAP command: {}", command)
            });
            send_message(writer, &response)?;
        }
    }
    Ok(false)
}

fn collect_variables(server: &mut DebugServer, ref_id: u64) -> Vec<Value> {
    if ref_id == GLOBALS_REF {
        let entries: Vec<(String, IfaValue)> = match &server.vm {
            Some(vm) => vm
                .globals()
                .names
                .iter()
                .zip(vm.globals().values.iter())
                .filter_map(|(name, opt)| {
                    let val = opt.as_ref()?;
                    if matches!(val, IfaValue::Moved) {
                        return None;
                    }
                    Some((name.clone(), val.clone()))
                })
                .collect(),
            None => return Vec::new(),
        };
        let mut out = Vec::with_capacity(entries.len());
        for (name, val) in entries {
            let (text, ty, child_ref) = server.format_debug_value(&val);
            out.push(json!({
                "name": name,
                "value": text,
                "type": ty,
                "variablesReference": child_ref
            }));
        }
        return out;
    }

    if ref_id >= COMPOUND_REF_BASE {
        let idx = (ref_id - COMPOUND_REF_BASE) as usize;
        let Some(compound) = server.compound_vars.get(idx).cloned() else {
            return Vec::new();
        };
        return match compound {
            IfaValue::List(items) => {
                let cloned: Vec<IfaValue> = items.borrow().iter().cloned().collect();
                let mut out = Vec::with_capacity(cloned.len());
                for (i, item) in cloned.into_iter().enumerate() {
                    let (text, ty, child_ref) = server.format_debug_value(&item);
                    out.push(json!({
                        "name": format!("[{}]", i),
                        "value": text,
                        "type": ty,
                        "variablesReference": child_ref
                    }));
                }
                out
            }
            IfaValue::Map(entries) => {
                let mut pairs: Vec<(String, IfaValue)> = entries
                    .borrow()
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.clone()))
                    .collect();
                pairs.sort_by(|a, b| a.0.cmp(&b.0));
                let mut out = Vec::with_capacity(pairs.len());
                for (k, v) in pairs {
                    let (text, ty, child_ref) = server.format_debug_value(&v);
                    out.push(json!({
                        "name": k,
                        "value": text,
                        "type": ty,
                        "variablesReference": child_ref
                    }));
                }
                out
            }
            _ => Vec::new(),
        };
    }

    if ref_id >= 2 && ref_id.is_multiple_of(2) {
        let frame_id = (ref_id / 2 - 1) as usize;
        let locals: Vec<(String, IfaValue)> = match (&server.vm, &server.bytecode) {
            (Some(vm), Some(bytecode)) => {
                let trace = vm.stack_trace(bytecode);
                let Some(frame) = trace.get(frame_id) else {
                    return Vec::new();
                };
                let upper_bound = if frame_id == 0 {
                    vm.ctx.stack.len()
                } else {
                    trace[frame_id - 1].base_ptr
                };
                let mut collected: Vec<(String, IfaValue)> = bytecode
                    .locals_at(frame.fn_start_ip, frame.ip)
                    .into_iter()
                    .filter_map(|(slot, name)| {
                        let abs_idx = frame.base_ptr + slot as usize;
                        if abs_idx < upper_bound {
                            let val = vm.ctx.stack.get(abs_idx)?;
                            Some((name.to_string(), unwrap_slot_value(val)?))
                        } else {
                            None
                        }
                    })
                    .collect();

                if let Some(env) = &frame.closure_env {
                    for (up_idx, up_name) in bytecode.upvalues_for(frame.fn_start_ip) {
                        if collected.iter().any(|(n, _)| n == up_name) {
                            continue;
                        }
                        if let Some(cell) = env.get(up_idx as usize)
                            && let cell_ref = cell.borrow()
                            && let Ok(guard) = cell_ref.try_lock()
                            && !matches!(&*guard, IfaValue::Moved)
                        {
                            collected.push((up_name.to_string(), guard.clone()));
                        }
                    }
                }
                collected
            }
            _ => return Vec::new(),
        };

        let mut out = Vec::with_capacity(locals.len());
        for (name, val) in locals {
            let (text, ty, child_ref) = server.format_debug_value(&val);
            out.push(json!({
                "name": name,
                "value": text,
                "type": ty,
                "variablesReference": child_ref
            }));
        }
        return out;
    }

    Vec::new()
}

fn lookup_variable_by_name(server: &DebugServer, frame_id: usize, name: &str) -> Option<IfaValue> {
    let (vm, bytecode) = (server.vm.as_ref()?, server.bytecode.as_ref()?);
    let trace = vm.stack_trace(bytecode);
    if let Some(frame) = trace.get(frame_id) {
        let upper_bound = if frame_id == 0 {
            vm.ctx.stack.len()
        } else {
            trace[frame_id - 1].base_ptr
        };
        for (slot, sym_name) in bytecode.locals_at(frame.fn_start_ip, frame.ip) {
            if sym_name == name {
                let abs_idx = frame.base_ptr + slot as usize;
                if abs_idx < upper_bound
                    && let Some(raw) = vm.ctx.stack.get(abs_idx)
                    && let Some(val) = unwrap_slot_value(raw)
                {
                    return Some(val);
                }
            }
        }
        if let Some(env) = &frame.closure_env {
            for (up_idx, up_name) in bytecode.upvalues_for(frame.fn_start_ip) {
                if up_name == name
                    && let Some(cell) = env.get(up_idx as usize)
                    && let cell_ref = cell.borrow()
                    && let Ok(guard) = cell_ref.try_lock()
                    && !matches!(&*guard, IfaValue::Moved)
                {
                    return Some(guard.clone());
                }
            }
        }
    }
    vm.get_global(name)
        .filter(|v| !matches!(v, IfaValue::Moved))
        .cloned()
}

fn is_terminal_halt(vm: &IfaVM, bytecode: &Bytecode) -> bool {
    vm.ctx.frames.is_empty() && bytecode.code.get(vm.ctx.ip) == Some(&(OpCode::Halt as u8))
}

fn run_vm(server: &mut DebugServer, writer: &mut dyn Write) -> color_eyre::Result<()> {
    server.compound_vars.clear();

    let active_bps = match &server.bytecode {
        Some(bc) => server.active_breakpoint_lines(bc),
        None => return Ok(()),
    };

    let (Some(vm), Some(bytecode)) = (server.vm.as_mut(), server.bytecode.as_ref()) else {
        return Ok(());
    };

    if !server.has_started {
        server.has_started = true;
        if let Some(line) = bytecode.get_line(vm.ctx.ip)
            && active_bps.contains(&line)
        {
            server.step_mode = StepMode::None;
            send_stopped(writer, "breakpoint")?;
            return Ok(());
        }
    }

    let start_depth = vm.ctx.frames.len();
    let start_line = bytecode.get_line(vm.ctx.ip);
    let mut prev_depth = start_depth;
    let mut prev_line = start_line;

    loop {
        if vm.ctx.halted || vm.ctx.ip >= bytecode.code.len() {
            let event = json!({ "type": "event", "event": "terminated", "seq": 0 });
            send_message(writer, &event)?;
            return Ok(());
        }

        let step_ip = vm.ctx.ip;
        if let Err(e) = vm.step_with_recovery(bytecode) {
            let error_msg = format!("Runtime Error: {}\n{}\n", e, vm.format_backtrace(bytecode));
            let out_ev = json!({
                "type": "event",
                "event": "output",
                "body": { "category": "stderr", "output": error_msg }
            });
            send_message(writer, &out_ev)?;

            let term_ev = json!({ "type": "event", "event": "terminated", "seq": 0 });
            send_message(writer, &term_ev)?;
            return Ok(());
        }

        if vm.ctx.halted || vm.ctx.ip >= bytecode.code.len() {
            let event = json!({ "type": "event", "event": "terminated", "seq": 0 });
            send_message(writer, &event)?;
            return Ok(());
        }

        // Let the final top-level Halt execute without a spurious stop on the synthetic trailer.
        if is_terminal_halt(vm, bytecode) {
            continue;
        }

        let cur_depth = vm.ctx.frames.len();
        let cur_line = bytecode.get_line(vm.ctx.ip);
        let jumped_backward = vm.ctx.ip <= step_ip && cur_depth == prev_depth;
        let entered_line = cur_line.is_some()
            && ((cur_depth, cur_line) != (prev_depth, prev_line) || jumped_backward);

        if entered_line
            && let Some(line) = cur_line
            && active_bps.contains(&line)
        {
            server.step_mode = StepMode::None;
            send_stopped(writer, "breakpoint")?;
            return Ok(());
        }

        let should_stop_step = match server.step_mode {
            StepMode::StepIn => {
                cur_line.is_some()
                    && (cur_depth != start_depth || cur_line != start_line || jumped_backward)
            }
            StepMode::StepOver => {
                cur_line.is_some()
                    && (cur_depth < server.target_depth
                        || (cur_depth == server.target_depth
                            && (cur_line != start_line || jumped_backward)))
            }
            StepMode::StepOut => start_depth > 0 && cur_line.is_some() && cur_depth < start_depth,
            StepMode::Continue | StepMode::None => false,
        };

        if should_stop_step {
            server.step_mode = StepMode::None;
            send_stopped(writer, "step")?;
            return Ok(());
        }

        prev_depth = cur_depth;
        prev_line = cur_line;
    }
}

fn send_stopped(writer: &mut dyn Write, reason: &str) -> io::Result<()> {
    let event = json!({
        "type": "event",
        "event": "stopped",
        "body": {
            "reason": reason,
            "threadId": 1,
            "allThreadsStopped": true
        }
    });
    send_message(writer, &event)
}

fn send_message(writer: &mut dyn Write, message: &Value) -> io::Result<()> {
    let payload = serde_json::to_string(message)?;
    write!(
        writer,
        "Content-Length: {}\r\n\r\n{}",
        payload.len(),
        payload
    )?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::{Cursor, Read};

    fn parse_dap_messages(raw: &[u8]) -> Vec<Value> {
        let mut reader = Cursor::new(raw);
        let mut msgs = Vec::new();
        loop {
            let mut content_len = 0usize;
            let mut got_any = false;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    if !got_any {
                        return msgs;
                    }
                    break;
                }
                got_any = true;
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    break;
                }
                if let Some((k, v)) = trimmed.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse().unwrap();
                }
            }
            if content_len == 0 {
                break;
            }
            let mut buf = vec![0u8; content_len];
            reader.read_exact(&mut buf).unwrap();
            msgs.push(serde_json::from_slice(&buf).unwrap());
        }
        msgs
    }

    fn send_req(server: &mut DebugServer, seq: u64, command: &str, args: Value) -> Vec<Value> {
        let req = json!({
            "seq": seq,
            "type": "request",
            "command": command,
            "arguments": args
        });
        let mut out = Vec::new();
        handle_request(command, json!(seq), &req, &mut out, server).unwrap();
        parse_dap_messages(&out)
    }

    #[test]
    fn test_dap_breakpoints_stack_trace_variables_and_stepping() {
        let dir = std::env::temp_dir().join(format!("ifa_dap_unit_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("sample_debug.ifa");
        // Line 1: ese double_plus(a, b) {
        // Line 2:     ayanmo sum = a + b;
        // Line 3:     ayanmo doubled = sum * 2;
        // Line 4:     pada doubled;
        // Line 5: }
        // Line 6: ayanmo base = 10;
        // Line 7: ayanmo ans = double_plus(base, 5);
        // Line 8: ayanmo after = ans + 1;
        let src = "\
ese double_plus(a, b) {
    ayanmo sum = a + b;
    ayanmo doubled = sum * 2;
    pada doubled;
}
ayanmo base = 10;
ayanmo ans = double_plus(base, 5);
ayanmo after = ans + 1;
";
        fs::write(&file, src).unwrap();

        let mut server = DebugServer::new();

        // 1. Initialize & Launch via arguments.program (no --file needed)
        let init_msgs = send_req(&mut server, 1, "initialize", json!({}));
        assert_eq!(init_msgs[0]["success"], true);

        let launch_msgs = send_req(
            &mut server,
            2,
            "launch",
            json!({ "program": file.display().to_string() }),
        );
        assert_eq!(launch_msgs[0]["success"], true);

        // 2. Set breakpoint on line 3 inside double_plus ( verify it must NOT fire before double_plus is called )
        let bp_msgs = send_req(
            &mut server,
            3,
            "setBreakpoints",
            json!({
                "source": { "path": file.display().to_string() },
                "breakpoints": [ { "line": 3 } ]
            }),
        );
        assert_eq!(bp_msgs[0]["body"]["breakpoints"][0]["verified"], true);
        assert_eq!(bp_msgs[0]["body"]["breakpoints"][0]["line"], 3);

        // 3. configurationDone -> runs until breakpoint at line 3 inside double_plus
        let cfg_msgs = send_req(&mut server, 4, "configurationDone", json!({}));
        let stopped = cfg_msgs
            .iter()
            .find(|m| m["event"] == "stopped")
            .expect("must stop on breakpoint at line 3");
        assert_eq!(stopped["body"]["reason"], "breakpoint");

        // 4. Inspect stackTrace: frame 0 = double_plus at line 3, frame 1 = <main> at line 7
        let st_msgs = send_req(&mut server, 5, "stackTrace", json!({ "threadId": 1 }));
        let frames = st_msgs[0]["body"]["stackFrames"].as_array().unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0]["name"], "double_plus");
        assert_eq!(frames[0]["line"], 3);
        assert_eq!(frames[1]["name"], "<main>");
        assert_eq!(frames[1]["line"], 7);

        // 5. Inspect Locals of frame 0 (variablesReference = 2): a=10, b=5, sum=15 (`doubled` not declared yet!)
        let var_msgs = send_req(
            &mut server,
            6,
            "variables",
            json!({ "variablesReference": 2 }),
        );
        let locals = var_msgs[0]["body"]["variables"].as_array().unwrap();
        let local_map: HashMap<String, String> = locals
            .iter()
            .map(|v| {
                (
                    v["name"].as_str().unwrap().to_string(),
                    v["value"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        assert_eq!(local_map.get("a").map(String::as_str), Some("10"));
        assert_eq!(local_map.get("b").map(String::as_str), Some("5"));
        assert_eq!(local_map.get("sum").map(String::as_str), Some("15"));
        assert!(!local_map.contains_key("doubled"));

        // 6. Inspect Globals (variablesReference = 1): base = 10
        let glob_msgs = send_req(
            &mut server,
            7,
            "variables",
            json!({ "variablesReference": 1 }),
        );
        let globals = glob_msgs[0]["body"]["variables"].as_array().unwrap();
        assert!(
            globals
                .iter()
                .any(|v| v["name"] == "base" && v["value"] == "10")
        );

        // 7. StepOver (`next`) -> moves from line 3 to line 4 (`doubled` = 30 is now live!)
        let next_msgs = send_req(&mut server, 8, "next", json!({ "threadId": 1 }));
        assert!(next_msgs.iter().any(|m| m["event"] == "stopped"));

        let st_after_next = send_req(&mut server, 9, "stackTrace", json!({ "threadId": 1 }));
        assert_eq!(st_after_next[0]["body"]["stackFrames"][0]["line"], 4);

        let eval_msgs = send_req(
            &mut server,
            10,
            "evaluate",
            json!({ "expression": "doubled", "frameId": 0 }),
        );
        assert_eq!(eval_msgs[0]["body"]["result"], "30");

        // 8. StepOut -> returns from double_plus back to <main> call site (line 7),
        // then `next` completes `ayanmo ans = ...` and lands on line 8 with `ans = 30`.
        let out_msgs = send_req(&mut server, 11, "stepOut", json!({ "threadId": 1 }));
        assert!(out_msgs.iter().any(|m| m["event"] == "stopped"));

        let st_after_out = send_req(&mut server, 12, "stackTrace", json!({ "threadId": 1 }));
        let out_frames = st_after_out[0]["body"]["stackFrames"].as_array().unwrap();
        assert_eq!(out_frames.len(), 1);
        assert_eq!(out_frames[0]["name"], "<main>");
        assert_eq!(out_frames[0]["line"], 7);

        let next_main = send_req(&mut server, 13, "next", json!({ "threadId": 1 }));
        assert!(next_main.iter().any(|m| m["event"] == "stopped"));
        let st_line8 = send_req(&mut server, 14, "stackTrace", json!({ "threadId": 1 }));
        assert_eq!(st_line8[0]["body"]["stackFrames"][0]["line"], 8);
        let eval_ans = send_req(
            &mut server,
            15,
            "evaluate",
            json!({ "expression": "ans", "frameId": 0 }),
        );
        assert_eq!(eval_ans[0]["body"]["result"], "30");

        // 9. Continue -> runs to completion and emits `terminated`
        let cont_msgs = send_req(&mut server, 16, "continue", json!({ "threadId": 1 }));
        assert!(cont_msgs.iter().any(|m| m["event"] == "terminated"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_paths_match_rejects_same_basename_in_different_dirs() {
        let base = std::env::temp_dir().join(format!("ifa_dap_paths_{}", std::process::id()));
        let dir_a = base.join("a");
        let dir_b = base.join("b");
        let _ = fs::create_dir_all(&dir_a);
        let _ = fs::create_dir_all(&dir_b);
        let file_a = dir_a.join("mod.ifa");
        let file_b = dir_b.join("mod.ifa");
        fs::write(&file_a, "ayanmo x = 1;\n").unwrap();
        fs::write(&file_b, "ayanmo x = 2;\n").unwrap();

        assert!(paths_match(&file_a, &file_a));
        assert!(
            !paths_match(&file_a, &file_b),
            "Distinct files sharing a basename must NEVER collide"
        );
        // Relative suffix against absolute path must still match
        assert!(paths_match(&file_a, Path::new("a/mod.ifa")));
        assert!(!paths_match(&file_a, Path::new("b/mod.ifa")));

        // Verify Clap CommandFactory subcommand lookup has a single source of truth
        assert!(crate::is_known_subcommand("debug"));
        assert!(crate::is_known_subcommand("self-update"));
        assert!(crate::is_known_subcommand("run"));
        assert!(!crate::is_known_subcommand("mod.ifa"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_dap_closure_upvalues_outer_and_inner_frames() {
        let dir = std::env::temp_dir().join(format!("ifa_dap_closure_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("closure_debug.ifa");
        // Line 1: ese outer(seed) {
        // Line 2:     ayanmo factor = seed + 2;
        // Line 3:     ese inner(v) {
        // Line 4:         ayanmo prod = v * factor;
        // Line 5:         pada prod;
        // Line 6:     }
        // Line 7:     ayanmo r = inner(4);
        // Line 8:     pada r;
        // Line 9: }
        // Line 10: ayanmo total = outer(5);
        let src = "\
ese outer(seed) {
    ayanmo factor = seed + 2;
    ese inner(v) {
        ayanmo prod = v * factor;
        pada prod;
    }
    ayanmo r = inner(4);
    pada r;
}
ayanmo total = outer(5);
";
        fs::write(&file, src).unwrap();

        let mut server = DebugServer::new();
        send_req(&mut server, 1, "initialize", json!({}));
        send_req(
            &mut server,
            2,
            "launch",
            json!({ "program": file.display().to_string() }),
        );
        send_req(
            &mut server,
            3,
            "setBreakpoints",
            json!({
                "source": { "path": file.display().to_string() },
                "breakpoints": [ { "line": 5 } ]
            }),
        );
        let cfg = send_req(&mut server, 4, "configurationDone", json!({}));
        assert!(cfg.iter().any(|m| m["event"] == "stopped"));

        // Inside `inner` (frame 0, variablesReference = 2):
        // local `v` = 4, local `prod` = 28, AND captured upvalue `factor` = 7!
        let inner_vars = send_req(
            &mut server,
            5,
            "variables",
            json!({ "variablesReference": 2 }),
        );
        let inner_map: HashMap<String, String> = inner_vars[0]["body"]["variables"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                (
                    v["name"].as_str().unwrap().to_string(),
                    v["value"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        assert_eq!(inner_map.get("v").map(String::as_str), Some("4"));
        assert_eq!(inner_map.get("prod").map(String::as_str), Some("28"));
        assert_eq!(
            inner_map.get("factor").map(String::as_str),
            Some("7"),
            "Captured upvalue `factor` must be visible inside closure frame"
        );

        // In caller `outer` (frame 1, variablesReference = 4):
        // `factor` was boxed into IfaValue::Upvalue on stack — must unwrap cleanly to `"7"`!
        let outer_vars = send_req(
            &mut server,
            6,
            "variables",
            json!({ "variablesReference": 4 }),
        );
        let outer_map: HashMap<String, String> = outer_vars[0]["body"]["variables"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                (
                    v["name"].as_str().unwrap().to_string(),
                    v["value"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        assert_eq!(outer_map.get("seed").map(String::as_str), Some("5"));
        assert_eq!(
            outer_map.get("factor").map(String::as_str),
            Some("7"),
            "Outer frame must unwrap IfaValue::Upvalue cell to underlying value"
        );

        let eval_up = send_req(
            &mut server,
            7,
            "evaluate",
            json!({ "expression": "factor", "frameId": 0 }),
        );
        assert_eq!(eval_up[0]["body"]["result"], "7");

        let cont = send_req(&mut server, 8, "continue", json!({ "threadId": 1 }));
        assert!(cont.iter().any(|m| m["event"] == "terminated"));

        let _ = fs::remove_dir_all(&dir);
    }
}
