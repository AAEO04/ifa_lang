//! Storage Domain (Domain 20) wrapper
//! Bridges the VM dispatch to the async OduStore persistence layer.
//!
//! The storage worker thread owns a `SysRuntime` (from `ifa-infra`) rather than
//! building a raw tokio runtime inline. This ensures the runtime lifecycle is
//! managed through the shared abstraction layer used by the rest of `ifa-infra`.

use ifa_types::value_union::IfaValue;
use ifa_types::{IfaError, IfaResult};
use std::sync::{Arc, RwLock};

/// Host-pluggable key-value storage backend for Domain 20 (`Storage`).
///
/// Native hosts use `OduStore` (`tokio` + `persistence`); `wasm32` or embedded
/// hosts can attach an IndexedDB / in-memory / custom host adapter without
/// changing VM dispatch.
pub trait StorageBackend: Send + Sync {
    fn open(&self, path: &str) -> Result<u64, String>;
    fn get_bytes(&self, id: u64, key: &str) -> Result<Option<Vec<u8>>, String>;
    fn set_bytes(&self, id: u64, key: &str, val_bytes: &[u8]) -> Result<(), String>;
    fn delete(&self, id: u64, key: &str) -> Result<(), String>;
    fn compact(&self, id: u64) -> Result<(), String>;
}

fn ready_future(val: &IfaValue) -> IfaResult<IfaValue> {
    let bytes = bincode::serialize(val)
        .map_err(|e| IfaError::Runtime(format!("Storage serialization error: {e}")))?;
    let cell = Arc::new(RwLock::new(
        ifa_types::value_union::NativeFutureState::Ready(bytes),
    ));
    Ok(IfaValue::NativeFuture(cell))
}

fn parse_handle(args: &[IfaValue], op: &str) -> IfaResult<u64> {
    match args.first() {
        Some(IfaValue::Int(i)) => Ok(*i as u64),
        _ => Err(IfaError::ArgumentError(format!(
            "storage.{op}: first arg must be store handle (Int)"
        ))),
    }
}

#[cfg(all(feature = "tokio", feature = "persistence"))]
pub enum StorageCmd {
    Open {
        path: String,
        cell: ifa_types::value_union::NativeFutureCell,
    },
    Set {
        id: u64,
        key: String,
        /// The pre-serialized value bytes (bincode(IfaValue)). Passing Vec<u8> ensures
        /// StorageCmd is Send (since IfaValue contains IfaGc which is !Send).
        /// OduStore::set_bytes writes these raw bytes directly into the store so that
        /// OduStore::get::<IfaValue> deserializes them in a single pass.
        val_bytes: Vec<u8>,
        cell: ifa_types::value_union::NativeFutureCell,
    },
    Get {
        id: u64,
        key: String,
        cell: ifa_types::value_union::NativeFutureCell,
    },
    Delete {
        id: u64,
        key: String,
        cell: ifa_types::value_union::NativeFutureCell,
    },
    Compact {
        id: u64,
        cell: ifa_types::value_union::NativeFutureCell,
    },
}

#[derive(Clone)]
pub struct StorageWorker {
    #[cfg(all(feature = "tokio", feature = "persistence"))]
    pub sender: std::sync::mpsc::SyncSender<StorageCmd>,
    custom_backend: Option<Arc<dyn StorageBackend>>,
}

#[cfg(all(feature = "tokio", feature = "persistence"))]
impl Default for StorageWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl StorageWorker {
    /// Create a `StorageWorker` backed by a custom host `StorageBackend`.
    pub fn with_backend(backend: Arc<dyn StorageBackend>) -> Self {
        #[cfg(all(feature = "tokio", feature = "persistence"))]
        {
            let (sender, _rx) = std::sync::mpsc::sync_channel::<StorageCmd>(1);
            Self {
                sender,
                custom_backend: Some(backend),
            }
        }
        #[cfg(not(all(feature = "tokio", feature = "persistence")))]
        {
            Self {
                custom_backend: Some(backend),
            }
        }
    }
}

#[cfg(all(feature = "tokio", feature = "persistence"))]
impl StorageWorker {
    pub fn new() -> Self {
        let (tx, rx) = std::sync::mpsc::sync_channel::<StorageCmd>(64);

        std::thread::Builder::new()
            .name("ifa-storage".into())
            .spawn(move || {
                use ifa_infra::runtime::SysRuntime;
                use ifa_infra::storage::OduStore;

                // Use the shared SysRuntime abstraction instead of building a raw
                // tokio runtime inline. The .expect() is safe: SysRuntime::new()
                // only fails if tokio's builder fails, which cannot happen here
                // since this block is already gated on feature = "tokio".
                let rt = SysRuntime::new().expect("ifa-storage SysRuntime failed");

                let mut stores: std::collections::HashMap<u64, OduStore> =
                    std::collections::HashMap::new();
                let mut next_id: u64 = 1;

                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        StorageCmd::Open { path, cell } => {
                            // SysRuntime::block_on returns IfaResult<F::Output>.
                            // The outer .expect() panics on runtime failure (impossible here).
                            // The inner match handles OduStore's own Result.
                            let val = match rt
                                .block_on(OduStore::open(&path))
                                .expect("ifa-storage runtime")
                            {
                                Ok(store) => {
                                    let id = next_id;
                                    next_id += 1;
                                    stores.insert(id, store);
                                    IfaValue::int(id as i64)
                                }
                                Err(e) => IfaValue::str(format!("StorageError: {e}")),
                            };
                            // Lock poison handling: if the VM thread panicked while holding
                            // the future lock, recover the inner value so the future resolves.
                            *cell.write().unwrap_or_else(|e| e.into_inner()) =
                                ifa_types::value_union::NativeFutureState::Ready(
                                    bincode::serialize(&val).unwrap(),
                                );
                            ifa_types::value_union::notify_native_future();
                        }
                        StorageCmd::Get { id, key, cell } => {
                            let val = match stores.get(&id) {
                                Some(store) => {
                                    match rt
                                        .block_on(async { store.get::<IfaValue>(&key).await })
                                        .expect("ifa-storage runtime")
                                    {
                                        Ok(v) => v,
                                        Err(ifa_infra::storage::StorageError::KeyNotFound) => {
                                            IfaValue::null()
                                        }
                                        Err(e) => IfaValue::str(format!("StorageError: {e}")),
                                    }
                                }
                                None => IfaValue::str("StorageError: Invalid store handle"),
                            };
                            // Lock poison handling: recover the inner value if the lock is poisoned.
                            *cell.write().unwrap_or_else(|e| e.into_inner()) =
                                ifa_types::value_union::NativeFutureState::Ready(
                                    bincode::serialize(&val).unwrap(),
                                );
                        }
                        StorageCmd::Set {
                            id,
                            key,
                            val_bytes,
                            cell,
                        } => {
                            let res_val = match stores.get_mut(&id) {
                                Some(store) => {
                                    match rt
                                        .block_on(async { store.set_bytes(&key, &val_bytes).await })
                                        .expect("ifa-storage runtime")
                                    {
                                        Ok(_) => IfaValue::null(),
                                        Err(e) => IfaValue::str(format!("StorageError: {e}")),
                                    }
                                }
                                None => IfaValue::str("StorageError: Invalid store handle"),
                            };
                            // Lock poison handling: if the worker thread panicked, force-write
                            // the Ready state so surviving handles can still access the result.
                            *cell.write().unwrap_or_else(|e| e.into_inner()) =
                                ifa_types::value_union::NativeFutureState::Ready(
                                    bincode::serialize(&res_val).unwrap(),
                                );
                        }
                        StorageCmd::Delete { id, key, cell } => {
                            let val = match stores.get_mut(&id) {
                                Some(store) => {
                                    match rt
                                        .block_on(async { store.delete(&key).await })
                                        .expect("ifa-storage runtime")
                                    {
                                        Ok(_) => IfaValue::null(),
                                        Err(e) => IfaValue::str(format!("StorageError: {e}")),
                                    }
                                }
                                None => IfaValue::str("StorageError: Invalid store handle"),
                            };
                            // Lock poison handling: recover the inner value if the lock is poisoned.
                            *cell.write().unwrap_or_else(|e| e.into_inner()) =
                                ifa_types::value_union::NativeFutureState::Ready(
                                    bincode::serialize(&val).unwrap(),
                                );
                        }
                        StorageCmd::Compact { id, cell } => {
                            let val = match stores.get_mut(&id) {
                                Some(store) => match rt
                                    .block_on(async { store.compact().await })
                                    .expect("ifa-storage runtime")
                                {
                                    Ok(_) => IfaValue::null(),
                                    Err(e) => IfaValue::str(format!("StorageError: {e}")),
                                },
                                None => IfaValue::str("StorageError: Invalid store handle"),
                            };
                            // Lock poison handling: recover the inner value if the lock is poisoned.
                            *cell.write().unwrap_or_else(|e| e.into_inner()) =
                                ifa_types::value_union::NativeFutureState::Ready(
                                    bincode::serialize(&val).unwrap(),
                                );
                        }
                    }
                }
            })
            .expect("Failed to spawn storage thread");

        Self {
            sender: tx,
            custom_backend: None,
        }
    }
}

fn dispatch_backend(
    backend: &dyn StorageBackend,
    method: &str,
    args: Vec<IfaValue>,
) -> IfaResult<IfaValue> {
    match method {
        "open" | "si" => {
            let path = args.first().map(|v| v.to_string()).unwrap_or_default();
            let val = match backend.open(&path) {
                Ok(id) => IfaValue::int(id as i64),
                Err(e) => IfaValue::str(format!("StorageError: {e}")),
            };
            ready_future(&val)
        }
        "get" | "gba" => {
            let id = parse_handle(&args, "get")?;
            let key = args.get(1).map(|v| v.to_string()).unwrap_or_default();
            let val = match backend.get_bytes(id, &key) {
                Ok(Some(bytes)) => bincode::deserialize::<IfaValue>(&bytes).map_err(|e| {
                    IfaError::Runtime(format!("Storage deserialization error: {e}"))
                })?,
                Ok(None) => IfaValue::null(),
                Err(e) => IfaValue::str(format!("StorageError: {e}")),
            };
            ready_future(&val)
        }
        "set" | "fi" => {
            let id = parse_handle(&args, "set")?;
            let key = args.get(1).map(|v| v.to_string()).unwrap_or_default();
            let val = args.into_iter().nth(2).unwrap_or(IfaValue::null());
            let val_bytes = bincode::serialize(&val)
                .map_err(|e| IfaError::Runtime(format!("Storage serialization error: {e}")))?;
            let res = match backend.set_bytes(id, &key, &val_bytes) {
                Ok(()) => IfaValue::null(),
                Err(e) => IfaValue::str(format!("StorageError: {e}")),
            };
            ready_future(&res)
        }
        "delete" | "del" => {
            let id = parse_handle(&args, "delete")?;
            let key = args.get(1).map(|v| v.to_string()).unwrap_or_default();
            let res = match backend.delete(id, &key) {
                Ok(()) => IfaValue::null(),
                Err(e) => IfaValue::str(format!("StorageError: {e}")),
            };
            ready_future(&res)
        }
        "compact" | "di" => {
            let id = parse_handle(&args, "compact")?;
            let res = match backend.compact(id) {
                Ok(()) => IfaValue::null(),
                Err(e) => IfaValue::str(format!("StorageError: {e}")),
            };
            ready_future(&res)
        }
        _ => Err(IfaError::Custom(format!(
            "Storage: unknown method '{method}'"
        ))),
    }
}

pub fn dispatch(worker: &StorageWorker, method: &str, args: Vec<IfaValue>) -> IfaResult<IfaValue> {
    if let Some(ref backend) = worker.custom_backend {
        return dispatch_backend(backend.as_ref(), method, args);
    }

    #[cfg(all(feature = "tokio", feature = "persistence"))]
    {
        let cell = std::sync::Arc::new(std::sync::RwLock::new(
            ifa_types::value_union::NativeFutureState::Pending,
        ));

        let cmd = match method {
            "open" | "si" => {
                let path = args.first().map(|v| v.to_string()).unwrap_or_default();
                StorageCmd::Open {
                    path,
                    cell: cell.clone(),
                }
            }
            "get" | "gba" => {
                let id = match args.first() {
                    Some(IfaValue::Int(i)) => *i as u64,
                    _ => {
                        return Err(IfaError::ArgumentError(
                            "storage.get: first arg must be store handle (Int)".into(),
                        ));
                    }
                };
                let key = args.get(1).map(|v| v.to_string()).unwrap_or_default();
                StorageCmd::Get {
                    id,
                    key,
                    cell: cell.clone(),
                }
            }
            "set" | "fi" => {
                let id = match args.first() {
                    Some(IfaValue::Int(i)) => *i as u64,
                    _ => {
                        return Err(IfaError::ArgumentError(
                            "storage.set: first arg must be store handle (Int)".into(),
                        ));
                    }
                };
                let key = args.get(1).map(|v| v.to_string()).unwrap_or_default();
                let val = args.into_iter().nth(2).unwrap_or(IfaValue::null());
                let val_bytes = bincode::serialize(&val)
                    .map_err(|e| IfaError::Runtime(format!("Storage serialization error: {e}")))?;
                StorageCmd::Set {
                    id,
                    key,
                    val_bytes,
                    cell: cell.clone(),
                }
            }
            "delete" | "del" => {
                let id = match args.first() {
                    Some(IfaValue::Int(i)) => *i as u64,
                    _ => {
                        return Err(IfaError::ArgumentError(
                            "storage.delete: first arg must be store handle (Int)".into(),
                        ));
                    }
                };
                let key = args.get(1).map(|v| v.to_string()).unwrap_or_default();
                StorageCmd::Delete {
                    id,
                    key,
                    cell: cell.clone(),
                }
            }
            "compact" | "di" => {
                let id = match args.first() {
                    Some(IfaValue::Int(i)) => *i as u64,
                    _ => {
                        return Err(IfaError::ArgumentError(
                            "storage.compact: first arg must be store handle (Int)".into(),
                        ));
                    }
                };
                StorageCmd::Compact {
                    id,
                    cell: cell.clone(),
                }
            }
            _ => {
                return Err(IfaError::Custom(format!(
                    "Storage: unknown method '{}'",
                    method
                )));
            }
        };

        worker
            .sender
            .send(cmd)
            .map_err(|_| IfaError::Runtime("Storage worker channel closed".into()))?;

        Ok(IfaValue::NativeFuture(cell))
    }

    #[cfg(not(all(feature = "tokio", feature = "persistence")))]
    {
        let _ = (worker, method, args);
        Err(IfaError::Runtime(
            "Storage requires the 'tokio'+'persistence' features or a host StorageBackend".into(),
        ))
    }
}

#[cfg(not(all(feature = "tokio", feature = "persistence")))]
impl Default for StorageWorker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(not(all(feature = "tokio", feature = "persistence")))]
impl StorageWorker {
    pub fn new() -> Self {
        Self {
            custom_backend: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    type StoreMap = HashMap<u64, HashMap<String, Vec<u8>>>;

    struct MemBackend {
        stores: Mutex<(u64, StoreMap)>,
    }

    impl MemBackend {
        fn new() -> Self {
            Self {
                stores: Mutex::new((1, HashMap::new())),
            }
        }
    }

    impl StorageBackend for MemBackend {
        fn open(&self, _path: &str) -> Result<u64, String> {
            let mut guard = self.stores.lock().unwrap();
            let id = guard.0;
            guard.0 += 1;
            guard.1.insert(id, HashMap::new());
            Ok(id)
        }

        fn get_bytes(&self, id: u64, key: &str) -> Result<Option<Vec<u8>>, String> {
            let guard = self.stores.lock().unwrap();
            let store = guard.1.get(&id).ok_or("Invalid store handle")?;
            Ok(store.get(key).cloned())
        }

        fn set_bytes(&self, id: u64, key: &str, val_bytes: &[u8]) -> Result<(), String> {
            let mut guard = self.stores.lock().unwrap();
            let store = guard.1.get_mut(&id).ok_or("Invalid store handle")?;
            store.insert(key.to_string(), val_bytes.to_vec());
            Ok(())
        }

        fn delete(&self, id: u64, key: &str) -> Result<(), String> {
            let mut guard = self.stores.lock().unwrap();
            let store = guard.1.get_mut(&id).ok_or("Invalid store handle")?;
            store.remove(key);
            Ok(())
        }

        fn compact(&self, id: u64) -> Result<(), String> {
            let guard = self.stores.lock().unwrap();
            guard.1.get(&id).ok_or("Invalid store handle")?;
            Ok(())
        }
    }

    fn resolve_ready(val: IfaValue) -> IfaValue {
        match val {
            IfaValue::NativeFuture(cell) => cell
                .read()
                .unwrap()
                .try_resolve()
                .expect("expected ready future")
                .unwrap(),
            other => other,
        }
    }

    #[test]
    fn custom_storage_backend_roundtrip() {
        let worker = StorageWorker::with_backend(Arc::new(MemBackend::new()));
        let handle =
            resolve_ready(dispatch(&worker, "open", vec![IfaValue::str("idb://app")]).unwrap());
        let IfaValue::Int(id) = handle else {
            panic!("expected Int handle, got {handle:?}");
        };

        resolve_ready(
            dispatch(
                &worker,
                "set",
                vec![IfaValue::Int(id), IfaValue::str("k1"), IfaValue::Int(42)],
            )
            .unwrap(),
        );
        let got = resolve_ready(
            dispatch(&worker, "get", vec![IfaValue::Int(id), IfaValue::str("k1")]).unwrap(),
        );
        assert_eq!(got, IfaValue::Int(42));

        resolve_ready(
            dispatch(
                &worker,
                "delete",
                vec![IfaValue::Int(id), IfaValue::str("k1")],
            )
            .unwrap(),
        );
        let gone = resolve_ready(
            dispatch(&worker, "get", vec![IfaValue::Int(id), IfaValue::str("k1")]).unwrap(),
        );
        assert_eq!(gone, IfaValue::null());
    }
}
