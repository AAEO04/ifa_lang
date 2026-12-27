//! PyO3 Python bindings for Ifá-Lang (`ifa-sdk`).
//!
//! Build & install into an active virtualenv with:
//! `maturin develop --manifest-path crates/ifa-py/Cargo.toml`

use std::path::PathBuf;
use std::sync::Arc;

use ifa_sdk::{CapabilitySet, CrossroadsEvent, Engine, IfaValue, Ofun, RunConfig};
use ifa_vm::witness::WitnessLog;
use pyo3::exceptions::{PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyAny, PyBool, PyBytes, PyDict, PyFloat, PyInt, PyList, PyString};

#[pyclass(name = "RunResult")]
pub struct PyRunResult {
    #[pyo3(get)]
    pub value: Py<PyAny>,
    #[pyo3(get)]
    pub fuel_remaining: Option<u64>,
    #[pyo3(get)]
    pub witness_head: Option<String>,
    #[pyo3(get)]
    pub witness_bytes: Option<Vec<u8>>,
}

fn ifa_to_py(py: Python<'_>, val: &IfaValue) -> PyResult<Py<PyAny>> {
    match val {
        IfaValue::Null => Ok(py.None()),
        IfaValue::Bool(b) => Ok(PyBool::new(py, *b).to_owned().into_any().unbind()),
        IfaValue::Int(i) => Ok(i.into_pyobject(py)?.into_any().unbind()),
        IfaValue::Float(f) => Ok(f.into_pyobject(py)?.into_any().unbind()),
        IfaValue::Str(s) => Ok(PyString::new(py, s.as_str()).into_any().unbind()),
        IfaValue::List(items) => {
            let list = PyList::empty(py);
            for item in items.borrow().iter() {
                list.append(ifa_to_py(py, item)?)?;
            }
            Ok(list.into_any().unbind())
        }
        IfaValue::Map(map) => {
            let dict = PyDict::new(py);
            for (k, v) in map.borrow().iter() {
                dict.set_item(k.as_str(), ifa_to_py(py, v)?)?;
            }
            Ok(dict.into_any().unbind())
        }
        other => Ok(PyString::new(py, &other.to_string()).into_any().unbind()),
    }
}

fn py_to_ifa(obj: &Bound<'_, PyAny>) -> PyResult<IfaValue> {
    if obj.is_none() {
        Ok(IfaValue::null())
    } else if let Ok(b) = obj.cast::<PyBool>() {
        Ok(IfaValue::bool(b.is_true()))
    } else if let Ok(i) = obj.cast::<PyInt>() {
        Ok(IfaValue::int(i.extract::<i64>()?))
    } else if let Ok(f) = obj.cast::<PyFloat>() {
        Ok(IfaValue::float(f.extract::<f64>()?))
    } else if let Ok(s) = obj.cast::<PyString>() {
        Ok(IfaValue::str(s.extract::<String>()?))
    } else if let Ok(list) = obj.cast::<PyList>() {
        let mut out = Vec::with_capacity(list.len());
        for item in list.iter() {
            out.push(py_to_ifa(&item)?);
        }
        Ok(IfaValue::list(out))
    } else if let Ok(dict) = obj.cast::<PyDict>() {
        let mut out = std::collections::HashMap::with_capacity(dict.len());
        for (k, v) in dict.iter() {
            let key: String = k.extract()?;
            out.insert(key, py_to_ifa(&v)?);
        }
        Ok(IfaValue::map(out))
    } else {
        Err(PyTypeError::new_err(format!(
            "Unsupported Python value for Ifá conversion: {}",
            obj.get_type().name()?
        )))
    }
}

fn parse_grants(grants: Option<&Bound<'_, PyDict>>) -> PyResult<CapabilitySet> {
    let mut caps = CapabilitySet::new();
    let Some(dict) = grants else {
        return Ok(caps);
    };

    for (k, v) in dict.iter() {
        let key: String = k.extract()?;
        match key.as_str() {
            "stdio" if v.extract::<bool>()? => caps.grant(Ofun::Stdio),
            "time" if v.extract::<bool>()? => caps.grant(Ofun::Time),
            "random" if v.extract::<bool>()? => caps.grant(Ofun::Random),
            "crypto" if v.extract::<bool>()? => caps.grant(Ofun::Crypto),
            "stdio" | "time" | "random" | "crypto" => {}
            "read" => {
                for root in v.extract::<Vec<String>>()? {
                    caps.grant(Ofun::ReadFiles {
                        root: PathBuf::from(root),
                    });
                }
            }
            "write" => {
                for root in v.extract::<Vec<String>>()? {
                    caps.grant(Ofun::WriteFiles {
                        root: PathBuf::from(root),
                    });
                }
            }
            "net" | "network" => {
                let domains: Vec<String> = v.extract()?;
                if !domains.is_empty() {
                    caps.grant(Ofun::Network { domains });
                }
            }
            "env" => {
                let keys: Vec<String> = v.extract()?;
                if !keys.is_empty() {
                    caps.grant(Ofun::Environment { keys });
                }
            }
            "exec" => {
                let programs: Vec<String> = v.extract()?;
                if !programs.is_empty() {
                    caps.grant(Ofun::Execute { programs });
                }
            }
            "bridge" => {
                for spec in v.extract::<Vec<String>>()? {
                    let (language, target) = match spec.split_once(':') {
                        Some((l, t)) => (l.to_string(), t.to_string()),
                        None => (spec, "*".to_string()),
                    };
                    caps.grant(Ofun::Bridge { language, target });
                }
            }
            other => {
                return Err(PyValueError::new_err(format!(
                    "Unknown capability key in grants: '{other}'"
                )));
            }
        }
    }
    Ok(caps)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SerializedWitness {
    bytecode_hash: u64,
    events: Vec<CrossroadsEvent>,
    chain_head: [u8; 32],
}

/// Run an Ifá script under explicit `grants`, `fuel`, optional `witness` recording,
/// and Python `bridges` callable from Ifá via `Coop.host(namespace, name, args)`.
#[pyfunction]
#[pyo3(signature = (script, *, grants=None, fuel=None, witness=false, bridges=None))]
fn run(
    py: Python<'_>,
    script: &str,
    grants: Option<&Bound<'_, PyDict>>,
    fuel: Option<u64>,
    witness: bool,
    bridges: Option<&Bound<'_, PyDict>>,
) -> PyResult<PyRunResult> {
    let caps = parse_grants(grants)?;
    let engine = Engine::new(RunConfig {
        capabilities: caps,
        fuel,
        witness,
        ..Default::default()
    });

    if let Some(bridge_dict) = bridges {
        for (k, v) in bridge_dict.iter() {
            let full_name: String = k.extract()?;
            let (ns, fn_name) = full_name.split_once(':').ok_or_else(|| {
                PyValueError::new_err(format!(
                    "Bridge key '{full_name}' must have 'namespace:name' format"
                ))
            })?;
            let (cap, is_secret, callable): (Ofun, bool, Py<PyAny>) =
                if let Ok((spec, secret, func)) =
                    v.extract::<(String, bool, Py<PyAny>)>()
                {
                    let (lang, tgt) = match spec.split_once(':') {
                        Some((l, t)) => (l.to_string(), t.to_string()),
                        None => (spec, "*".to_string()),
                    };
                    (Ofun::Bridge { language: lang, target: tgt }, secret, func)
                } else {
                    (
                        Ofun::Bridge {
                            language: "host".into(),
                            target: full_name.clone(),
                        },
                        false,
                        v.unbind(),
                    )
                };
            let callable = Arc::new(callable);
            engine.register_bridge_fn(ns, fn_name, cap, is_secret, move |args| {
                Python::attach(|py| {
                    let py_args = PyList::empty(py);
                    for a in args {
                        let obj = ifa_to_py(py, a)
                            .map_err(|e| ifa_vm::error::IfaError::Runtime(e.to_string()))?;
                        py_args
                            .append(obj)
                            .map_err(|e| ifa_vm::error::IfaError::Runtime(e.to_string()))?;
                    }
                    let res = callable
                        .bind(py)
                        .call1((py_args,))
                        .map_err(|e| ifa_vm::error::IfaError::Runtime(e.to_string()))?;
                    py_to_ifa(&res).map_err(|e| ifa_vm::error::IfaError::Runtime(e.to_string()))
                })
            });
        }
    }

    let out = engine
        .run_source(script)
        .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
    let py_val = ifa_to_py(py, &out.value)?;
    let witness_bytes = match out.witness {
        Some(log) => {
            let sw = SerializedWitness {
                bytecode_hash: log.bytecode_hash,
                events: log.events,
                chain_head: log.chain_head,
            };
            Some(
                bincode::serialize(&sw)
                    .map_err(|e| PyRuntimeError::new_err(e.to_string()))?,
            )
        }
        None => None,
    };

    Ok(PyRunResult {
        value: py_val,
        fuel_remaining: out.fuel_remaining,
        witness_head: out.chain_head_hex,
        witness_bytes,
    })
}

/// Deterministically replay an Ifá script against previously recorded `witness_bytes`.
#[pyfunction]
#[pyo3(signature = (script, witness_bytes))]
fn replay(
    py: Python<'_>,
    script: &str,
    witness_bytes: &Bound<'_, PyBytes>,
) -> PyResult<PyRunResult> {
    let sw: SerializedWitness = bincode::deserialize(witness_bytes.as_bytes())
        .map_err(|e| PyValueError::new_err(format!("Invalid witness_bytes: {e}")))?;
    let expected_head = sw.chain_head;
    let log = WitnessLog::replay(sw.bytecode_hash, sw.events);
    let engine = Engine::new(RunConfig {
        witness: true,
        ..Default::default()
    });
    let out = engine
        .replay_source(script, log)
        .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
    if let Some(ref w) = out.witness
        && !w.verify_head(&expected_head)
    {
        return Err(PyRuntimeError::new_err("Witness chain_head mismatch on replay"));
    }
    Ok(PyRunResult {
        value: ifa_to_py(py, &out.value)?,
        fuel_remaining: out.fuel_remaining,
        witness_head: out.chain_head_hex,
        witness_bytes: None,
    })
}

#[pymodule]
fn ifa(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyRunResult>()?;
    m.add_function(wrap_pyfunction!(run, m)?)?;
    m.add_function(wrap_pyfunction!(replay, m)?)?;
    Ok(())
}
