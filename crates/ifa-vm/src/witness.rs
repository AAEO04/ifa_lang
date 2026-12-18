//! Witnessed Execution & Cast-and-Replay Log
//!
//! Records every `crossroads` (`OduRegistry`) crossing as an append-only
//! SHA-256 hash chain `H(prev || event)` so untrusted runs can be replayed
//! deterministically with host I/O disabled and their `chain_head` verified.

use ifa_types::shared::IfaShared;
use ifa_types::{IfaError, IfaResult, IfaValue};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Canonical IEEE-754 bit pattern for NaN so cross-platform replay hashes match.
const CANONICAL_NAN_BITS: u64 = 0x7ff8_0000_0000_0000;

/// Canonicalize float bit representations inside `IfaShared` before hashing/logging.
fn canonicalize_shared(val: &IfaShared) -> IfaShared {
    match val {
        IfaShared::Float(f) => {
            if f.is_nan() {
                IfaShared::Float(f64::from_bits(CANONICAL_NAN_BITS))
            } else if *f == 0.0 {
                IfaShared::Float(0.0)
            } else {
                IfaShared::Float(*f)
            }
        }
        IfaShared::List(items) => {
            IfaShared::List(items.iter().map(canonicalize_shared).collect())
        }
        IfaShared::Map(map) => {
            let mut out = std::collections::HashMap::with_capacity(map.len());
            for (k, v) in map {
                out.insert(k.clone(), canonicalize_shared(v));
            }
            IfaShared::Map(out)
        }
        other => other.clone(),
    }
}

fn hash_shared_into(hasher: &mut Sha256, val: &IfaShared) {
    match val {
        IfaShared::Null => hasher.update([0u8]),
        IfaShared::Bool(b) => {
            hasher.update([1u8, u8::from(*b)]);
        }
        IfaShared::Int(n) => {
            hasher.update([2u8]);
            hasher.update(n.to_le_bytes());
        }
        IfaShared::Float(f) => {
            hasher.update([3u8]);
            let bits = if f.is_nan() {
                CANONICAL_NAN_BITS
            } else if *f == 0.0 {
                0u64
            } else {
                f.to_bits()
            };
            hasher.update(bits.to_le_bytes());
        }
        IfaShared::Str(s) => {
            hasher.update([4u8]);
            hasher.update((s.len() as u64).to_le_bytes());
            hasher.update(s.as_bytes());
        }
        IfaShared::List(items) => {
            hasher.update([5u8]);
            hasher.update((items.len() as u64).to_le_bytes());
            for item in items {
                hash_shared_into(hasher, item);
            }
        }
        IfaShared::Map(map) => {
            hasher.update([6u8]);
            hasher.update((map.len() as u64).to_le_bytes());
            let mut entries: Vec<(&std::sync::Arc<str>, &IfaShared)> = map.iter().collect();
            entries.sort_by(|(a, _), (b, _)| a.cmp(b));
            for (k, v) in entries {
                hasher.update((k.len() as u64).to_le_bytes());
                hasher.update(k.as_bytes());
                hash_shared_into(hasher, v);
            }
        }
        _ => {
            let bytes = bincode::serialize(val).unwrap_or_default();
            hasher.update([255u8]);
            hasher.update((bytes.len() as u64).to_le_bytes());
            hasher.update(&bytes);
        }
    }
}

fn digest_args(args: &[IfaValue]) -> IfaResult<[u8; 32]> {
    let mut hasher = Sha256::new();
    hasher.update((args.len() as u64).to_le_bytes());
    for arg in args {
        let frozen = canonicalize_shared(&arg.freeze()?);
        hash_shared_into(&mut hasher, &frozen);
    }
    Ok(hasher.finalize().into())
}

fn step_chain_head(prev: &[u8; 32], event: &CrossroadsEvent) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(prev);
    hasher.update((event.tick as u64).to_le_bytes());
    hasher.update([event.domain_id]);
    hasher.update((event.method.len() as u64).to_le_bytes());
    hasher.update(event.method.as_bytes());
    hasher.update(event.args_digest);
    hash_shared_into(&mut hasher, &event.result);
    hasher.finalize().into()
}

/// A single recorded `crossroads` (`OduRegistry`) crossing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrossroadsEvent {
    pub tick: usize,
    pub domain_id: u8,
    pub method: String,
    pub args_digest: [u8; 32],
    pub result: IfaShared,
}

/// Witness mode for `IfaVM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WitnessMode {
    Record,
    Replay(usize),
}

/// Append-only witnessed execution log and SHA-256 hash chain.
#[derive(Debug, Clone)]
pub struct WitnessLog {
    pub bytecode_hash: u64,
    pub events: Vec<CrossroadsEvent>,
    pub chain_head: [u8; 32],
    pub mode: WitnessMode,
}

impl WitnessLog {
    /// Start recording a new witnessed run for `bytecode_hash`.
    pub fn record(bytecode_hash: u64) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(b"IFA_WITNESS_V1");
        hasher.update(bytecode_hash.to_le_bytes());
        Self {
            bytecode_hash,
            events: Vec::new(),
            chain_head: hasher.finalize().into(),
            mode: WitnessMode::Record,
        }
    }

    /// Create a replay log from previously recorded events.
    ///
    /// Recomputes `chain_head` incrementally during replay so callers can
    /// verify `replayed.verify_head(&expected_head)` after execution.
    pub fn replay(bytecode_hash: u64, events: Vec<CrossroadsEvent>) -> Self {
        let mut base = Self::record(bytecode_hash);
        base.events = events;
        base.mode = WitnessMode::Replay(0);
        base
    }

    /// Record a host `crossroads` call and advance `chain_head`.
    pub fn record_event(
        &mut self,
        tick: usize,
        domain_id: u8,
        method: &str,
        args: &[IfaValue],
        result: &IfaValue,
    ) -> IfaResult<()> {
        let args_digest = digest_args(args)?;
        let frozen_result = canonicalize_shared(&result.freeze()?);
        let event = CrossroadsEvent {
            tick,
            domain_id,
            method: method.to_string(),
            args_digest,
            result: frozen_result,
        };
        self.chain_head = step_chain_head(&self.chain_head, &event);
        self.events.push(event);
        Ok(())
    }

    /// Consume the next recorded `crossroads` event during deterministic replay.
    ///
    /// Verifies `tick`, `domain_id`, `method`, and `args_digest` match, advances
    /// `chain_head`, and returns the thawed `IfaValue` without touching host I/O.
    pub fn next_replay_event(
        &mut self,
        tick: usize,
        domain_id: u8,
        method: &str,
        args: &[IfaValue],
    ) -> IfaResult<IfaValue> {
        let WitnessMode::Replay(idx) = self.mode else {
            return Err(IfaError::Runtime(
                "WitnessLog::next_replay_event called while not in Replay mode".into(),
            ));
        };
        let event = self.events.get(idx).ok_or_else(|| {
            IfaError::Runtime(format!(
                "Witness replay exhausted at event {idx} (unexpected call {domain_id}.{method})"
            ))
        })?;

        let actual_digest = digest_args(args)?;
        if event.tick != tick
            || event.domain_id != domain_id
            || event.method != method
            || event.args_digest != actual_digest
        {
            return Err(IfaError::Runtime(format!(
                "Witness replay divergence at event {idx}: expected (tick={}, domain={}, method={}), got (tick={}, domain={}, method={})",
                event.tick, event.domain_id, event.method, tick, domain_id, method
            )));
        }

        self.chain_head = step_chain_head(&self.chain_head, event);
        self.mode = WitnessMode::Replay(idx + 1);
        Ok(event.result.thaw())
    }

    /// Returns `true` iff all replay events were consumed and `chain_head == expected`.
    pub fn verify_head(&self, expected: &[u8; 32]) -> bool {
        let all_consumed = match self.mode {
            WitnessMode::Record => true,
            WitnessMode::Replay(idx) => idx == self.events.len(),
        };
        all_consumed && &self.chain_head == expected
    }

    /// Encode recorded events losslessly (preserving exact IEEE-754 float bits).
    pub fn encode_events(&self) -> IfaResult<Vec<u8>> {
        bincode::serialize(&self.events)
            .map_err(|e| IfaError::Runtime(format!("Witness encode failed: {e}")))
    }

    /// Decode events encoded by [`WitnessLog::encode_events`].
    pub fn decode_events(bytes: &[u8]) -> IfaResult<Vec<CrossroadsEvent>> {
        bincode::deserialize(bytes)
            .map_err(|e| IfaError::Runtime(format!("Witness decode failed: {e}")))
    }
}
