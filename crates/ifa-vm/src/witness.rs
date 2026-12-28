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
        IfaShared::List(items) => IfaShared::List(items.iter().map(canonicalize_shared).collect()),
        IfaShared::Map(map) => {
            let mut out = indexmap::IndexMap::with_capacity(map.len());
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
            entries.sort_by_key(|(a, _)| *a);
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

/// First point of divergence between two [`WitnessLog`]s.
#[derive(Debug, Clone)]
pub enum WitnessDivergence {
    BytecodeHashMismatch {
        left: u64,
        right: u64,
    },
    AuthorityMismatch {
        left: Option<[u8; 32]>,
        right: Option<[u8; 32]>,
    },
    EventMismatch {
        index: usize,
        left: Box<CrossroadsEvent>,
        right: Box<CrossroadsEvent>,
    },
    LengthMismatch {
        common_prefix: usize,
        left_len: usize,
        right_len: usize,
    },
    ChainHeadMismatch {
        left: [u8; 32],
        right: [u8; 32],
    },
}

/// Append-only witnessed execution log and SHA-256 hash chain.
#[derive(Debug, Clone)]
pub struct WitnessLog {
    pub bytecode_hash: u64,
    pub cert_chain_hash: Option<[u8; 32]>,
    pub events: Vec<CrossroadsEvent>,
    pub chain_head: [u8; 32],
    pub mode: WitnessMode,
    /// Maps live/replay `ResourceToken` IDs to deterministic witness-local IDs (1, 2, ...).
    resource_map: std::collections::HashMap<u64, u64>,
    next_resource_id: u64,
}

impl WitnessLog {
    /// Start recording a new witnessed run for `bytecode_hash`.
    pub fn record(bytecode_hash: u64) -> Self {
        Self::record_with_authority(bytecode_hash, None)
    }

    /// Start recording a new witnessed run bound to an optional Àṣẹ `cert_chain` SHA-256 digest.
    pub fn record_with_authority(bytecode_hash: u64, cert_chain_hash: Option<[u8; 32]>) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(b"IFA_WITNESS_V1");
        hasher.update(bytecode_hash.to_le_bytes());
        if let Some(cert_hash) = cert_chain_hash {
            hasher.update(b"IFA_ASE_CHAIN_V1");
            hasher.update(cert_hash);
        }
        Self {
            bytecode_hash,
            cert_chain_hash,
            events: Vec::new(),
            chain_head: hasher.finalize().into(),
            mode: WitnessMode::Record,
            resource_map: std::collections::HashMap::new(),
            next_resource_id: 1,
        }
    }

    /// Create a replay log from previously recorded events.
    ///
    /// Recomputes `chain_head` incrementally during replay so callers can
    /// verify `replayed.verify_head(&expected_head)` after execution.
    pub fn replay(bytecode_hash: u64, events: Vec<CrossroadsEvent>) -> Self {
        Self::replay_with_authority(bytecode_hash, None, events)
    }

    /// Create a replay log bound to an optional Àṣẹ `cert_chain` SHA-256 digest.
    pub fn replay_with_authority(
        bytecode_hash: u64,
        cert_chain_hash: Option<[u8; 32]>,
        events: Vec<CrossroadsEvent>,
    ) -> Self {
        let mut base = Self::record_with_authority(bytecode_hash, cert_chain_hash);
        base.events = events;
        base.mode = WitnessMode::Replay(0);
        base
    }

    fn map_resource_for_record(&mut self, raw_id: u64) -> u64 {
        if let Some(&mapped) = self.resource_map.get(&raw_id) {
            mapped
        } else {
            let mapped = self.next_resource_id;
            self.next_resource_id = self.next_resource_id.saturating_add(1);
            self.resource_map.insert(raw_id, mapped);
            mapped
        }
    }

    fn normalize_shared_resources(
        &mut self,
        val: &IfaShared,
        is_replay_arg: bool,
    ) -> IfaResult<IfaShared> {
        match val {
            IfaShared::Resource(tok) => {
                let id = if is_replay_arg {
                    *self.resource_map.get(&tok.0).ok_or_else(|| {
                        IfaError::Runtime(format!(
                            "Witness replay error: unwitnessed ResourceToken({}) passed to crossroads",
                            tok.0
                        ))
                    })?
                } else {
                    self.map_resource_for_record(tok.0)
                };
                Ok(IfaShared::Resource(ifa_types::ResourceToken(id)))
            }
            IfaShared::List(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.normalize_shared_resources(item, is_replay_arg)?);
                }
                Ok(IfaShared::List(out))
            }
            IfaShared::Map(map) => {
                let mut out = indexmap::IndexMap::with_capacity(map.len());
                for (k, v) in map {
                    out.insert(
                        k.clone(),
                        self.normalize_shared_resources(v, is_replay_arg)?,
                    );
                }
                Ok(IfaShared::Map(out))
            }
            other => Ok(other.clone()),
        }
    }

    fn register_replay_resources(&mut self, val: &IfaShared) {
        match val {
            IfaShared::Resource(tok) => {
                self.resource_map.insert(tok.0, tok.0);
            }
            IfaShared::List(items) => {
                for item in items {
                    self.register_replay_resources(item);
                }
            }
            IfaShared::Map(map) => {
                for v in map.values() {
                    self.register_replay_resources(v);
                }
            }
            _ => {}
        }
    }

    fn digest_args_normalized(
        &mut self,
        args: &[IfaValue],
        is_replay: bool,
    ) -> IfaResult<[u8; 32]> {
        let mut hasher = Sha256::new();
        hasher.update((args.len() as u64).to_le_bytes());
        for arg in args {
            let frozen = canonicalize_shared(&arg.freeze()?);
            let normalized = self.normalize_shared_resources(&frozen, is_replay)?;
            hash_shared_into(&mut hasher, &normalized);
        }
        Ok(hasher.finalize().into())
    }

    /// Record a host `crossroads` call and advance `chain_head`.
    ///
    /// Secret-producing calls (`Irete` keygen/signing/HMAC/encryption, `Owonrin` random bytes)
    /// record a cryptographic commitment (`__REDACTED__:<sha256>`) rather than plaintext secret bytes.
    pub fn record_event(
        &mut self,
        tick: usize,
        domain_id: u8,
        method: &str,
        args: &[IfaValue],
        result: &IfaValue,
    ) -> IfaResult<()> {
        self.record_event_with_redaction(tick, domain_id, method, args, result, false)
    }

    /// Record a host `crossroads` call, forcing secret redaction when `force_redact` is `true`
    /// (e.g. for host bridge functions registered with `is_secret = true`).
    pub fn record_event_with_redaction(
        &mut self,
        tick: usize,
        domain_id: u8,
        method: &str,
        args: &[IfaValue],
        result: &IfaValue,
        force_redact: bool,
    ) -> IfaResult<()> {
        let args_digest = self.digest_args_normalized(args, false)?;
        let raw_frozen = canonicalize_shared(&result.freeze()?);
        let normalized_result = self.normalize_shared_resources(&raw_frozen, false)?;
        let frozen_result = if force_redact || is_sensitive_crossroads_call(domain_id, method) {
            redact_shared(&normalized_result)?
        } else {
            normalized_result
        };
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
        let actual_digest = self.digest_args_normalized(args, true)?;
        let event = self.events.get(idx).ok_or_else(|| {
            IfaError::Runtime(format!(
                "Witness replay exhausted at event {idx} (unexpected call {domain_id}.{method})"
            ))
        })?;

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
        if let IfaShared::Str(s) = &event.result
            && s.starts_with("__REDACTED__:")
        {
            return Err(IfaError::Runtime(format!(
                "Cannot replay redacted secret-producing call {domain_id}.{method} without live host"
            )));
        }
        let cloned = event.result.clone();
        self.register_replay_resources(&cloned);
        Ok(cloned.thaw())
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

    /// Compare two witness logs and return the first divergence, if any.
    pub fn diff(&self, other: &WitnessLog) -> Option<WitnessDivergence> {
        if self.bytecode_hash != other.bytecode_hash {
            return Some(WitnessDivergence::BytecodeHashMismatch {
                left: self.bytecode_hash,
                right: other.bytecode_hash,
            });
        }
        if self.cert_chain_hash != other.cert_chain_hash {
            return Some(WitnessDivergence::AuthorityMismatch {
                left: self.cert_chain_hash,
                right: other.cert_chain_hash,
            });
        }
        let common = self.events.len().min(other.events.len());
        for i in 0..common {
            let a = &self.events[i];
            let b = &other.events[i];
            if step_chain_head(&[0u8; 32], a) != step_chain_head(&[0u8; 32], b) {
                return Some(WitnessDivergence::EventMismatch {
                    index: i,
                    left: Box::new(a.clone()),
                    right: Box::new(b.clone()),
                });
            }
        }
        if self.events.len() != other.events.len() {
            return Some(WitnessDivergence::LengthMismatch {
                common_prefix: common,
                left_len: self.events.len(),
                right_len: other.events.len(),
            });
        }
        if self.chain_head != other.chain_head {
            return Some(WitnessDivergence::ChainHeadMismatch {
                left: self.chain_head,
                right: other.chain_head,
            });
        }
        None
    }
}

fn is_sensitive_crossroads_call(domain_id: u8, method: &str) -> bool {
    match domain_id {
        // Owonrin (Randomness)
        5 => matches!(method, "random_bytes" | "rand_bytes" | "bytes"),
        // Irete (Crypto)
        13 => matches!(
            method,
            "ed25519_generate"
                | "ed25519_sign"
                | "hmac"
                | "hmac_sha256"
                | "encrypt"
                | "decrypt"
                | "sign"
        ),
        _ => false,
    }
}

fn redact_shared(val: &IfaShared) -> IfaResult<IfaShared> {
    let bytes = bincode::serialize(val)
        .map_err(|e| IfaError::Runtime(format!("Witness redact serialize failed: {e}")))?;
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    Ok(IfaShared::Str(std::sync::Arc::from(format!(
        "__REDACTED__:{hex}"
    ))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_crossroads_calls_redact_secrets_and_fail_closed_on_replay() {
        let mut rec = WitnessLog::record(0x1234);
        let secret = IfaValue::str("super_secret_private_key_material");
        rec.record_event(1, 13, "ed25519_generate", &[], &secret)
            .expect("record should succeed");

        let logged = match &rec.events[0].result {
            IfaShared::Str(s) => s.as_ref(),
            other => panic!("expected redacted string, got {other:?}"),
        };
        assert!(logged.starts_with("__REDACTED__:"));
        assert!(!logged.contains("super_secret"));

        let mut replay = WitnessLog::replay(0x1234, rec.events.clone());
        let err = replay
            .next_replay_event(1, 13, "ed25519_generate", &[])
            .expect_err("replaying redacted secret must fail closed");
        assert!(err.to_string().contains("redacted"), "{err}");
        assert!(replay.verify_head(&rec.chain_head));
    }

    #[test]
    fn resource_tokens_map_deterministically_across_record_and_replay() {
        let mut rec = WitnessLog::record(0x5678);
        let live_tok = IfaValue::Resource(std::sync::Arc::new(ifa_types::ResourceToken(42)));
        rec.record_event(1, 16, "load", &[IfaValue::str("math.wasm")], &live_tok)
            .expect("record load");

        assert!(
            matches!(
                rec.events[0].result,
                IfaShared::Resource(tok) if tok.0 == 1
            ),
            "live ResourceToken(42) must normalize to deterministic witness ID 1, got {:?}",
            rec.events[0].result
        );

        rec.record_event(
            2,
            16,
            "call",
            std::slice::from_ref(&live_tok),
            &IfaValue::int(7),
        )
        .expect("record call");

        let mut replay = WitnessLog::replay(0x5678, rec.events.clone());
        let replayed_tok = replay
            .next_replay_event(1, 16, "load", &[IfaValue::str("math.wasm")])
            .expect("replay load");
        let call_out = replay
            .next_replay_event(2, 16, "call", &[replayed_tok])
            .expect("replay call using deterministic token");
        assert_eq!(call_out, IfaValue::int(7));
        assert!(replay.verify_head(&rec.chain_head));

        // Passing an unwitnessed handle during replay must fail closed.
        let mut bad_replay = WitnessLog::replay(0x5678, rec.events);
        let _ = bad_replay
            .next_replay_event(1, 16, "load", &[IfaValue::str("math.wasm")])
            .unwrap();
        let forged = IfaValue::Resource(std::sync::Arc::new(ifa_types::ResourceToken(999)));
        let err = bad_replay
            .next_replay_event(2, 16, "call", &[forged])
            .expect_err("forged/unwitnessed ResourceToken must be rejected");
        assert!(
            err.to_string().contains("unwitnessed ResourceToken"),
            "{err}"
        );
    }

    #[test]
    fn cert_chain_hash_binds_witness_chain_head() {
        let cert_a = [0xAAu8; 32];
        let cert_b = [0xBBu8; 32];

        let mut rec = WitnessLog::record_with_authority(0x9999, Some(cert_a));
        rec.record_event(1, 4, "fo", &[IfaValue::str("hello")], &IfaValue::null())
            .expect("record should succeed");

        let mut replay_ok =
            WitnessLog::replay_with_authority(0x9999, Some(cert_a), rec.events.clone());
        let _ = replay_ok
            .next_replay_event(1, 4, "fo", &[IfaValue::str("hello")])
            .expect("matching authority replay should succeed");
        assert!(replay_ok.verify_head(&rec.chain_head));

        let mut replay_none = WitnessLog::replay(0x9999, rec.events.clone());
        let _ = replay_none
            .next_replay_event(1, 4, "fo", &[IfaValue::str("hello")])
            .unwrap();
        assert!(!replay_none.verify_head(&rec.chain_head));

        let mut replay_wrong = WitnessLog::replay_with_authority(0x9999, Some(cert_b), rec.events);
        let _ = replay_wrong
            .next_replay_event(1, 4, "fo", &[IfaValue::str("hello")])
            .unwrap();
        assert!(!replay_wrong.verify_head(&rec.chain_head));
    }

    #[test]
    fn witness_diff_reports_identical_and_first_divergence() {
        let mut a = WitnessLog::record(0x1111);
        a.record_event(1, 5, "yan_laarin", &[IfaValue::Int(1)], &IfaValue::Int(42))
            .unwrap();
        a.record_event(2, 4, "fo", &[IfaValue::str("ok")], &IfaValue::null())
            .unwrap();

        let b = a.clone();
        assert!(a.diff(&b).is_none());

        let mut c = WitnessLog::record(0x1111);
        c.record_event(1, 5, "yan_laarin", &[IfaValue::Int(1)], &IfaValue::Int(99))
            .unwrap();
        c.record_event(2, 4, "fo", &[IfaValue::str("ok")], &IfaValue::null())
            .unwrap();

        match a.diff(&c) {
            Some(WitnessDivergence::EventMismatch { index, left, right }) => {
                assert_eq!(index, 0);
                assert_eq!(left.method, "yan_laarin");
                assert_eq!(right.method, "yan_laarin");
            }
            other => panic!("expected EventMismatch at index 0, got {other:?}"),
        }
    }
}
