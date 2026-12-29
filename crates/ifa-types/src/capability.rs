use std::path::PathBuf;

/// Ọ̀fún Capability Definition
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Hash, Eq, PartialEq)]
pub enum Ofun {
    /// Full, unrestricted superuser capability across all operations
    All,
    /// Read access to filesystem path
    ReadFiles { root: PathBuf },
    /// Write access to filesystem path
    WriteFiles { root: PathBuf },
    /// Network access to specific domains
    Network { domains: Vec<String> },
    /// Execute subprocesses
    Execute { programs: Vec<String> },
    /// Access environment variables
    Environment { keys: Vec<String> },
    /// High-resolution time
    Time,
    /// Random number generation
    Random,
    /// Standard I/O (stdin/stdout/stderr)
    Stdio,
    /// Cryptographic operations (hashing, encryption, etc.)
    Crypto,
    /// Polyglot bridge access (e.g. wasm:math.wasm, python:numpy)
    Bridge { language: String, target: String },
}

impl Ofun {
    /// Machine-readable name of the capability family.
    ///
    /// This is the spelling used by the `[capabilities]` table in `ifa.toml`
    /// and in capability diagnostics, so it must stay stable.
    pub fn family(&self) -> &'static str {
        match self {
            Ofun::All => "all",
            Ofun::ReadFiles { .. } => "read",
            Ofun::WriteFiles { .. } => "write",
            Ofun::Network { .. } => "network",
            Ofun::Execute { .. } => "exec",
            Ofun::Environment { .. } => "env",
            Ofun::Time => "time",
            Ofun::Random => "random",
            Ofun::Stdio => "stdio",
            Ofun::Crypto => "crypto",
            Ofun::Bridge { .. } => "bridge",
        }
    }
}

impl std::fmt::Display for Ofun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Ofun::All => write!(f, "all"),
            Ofun::ReadFiles { root } => write!(f, "read({})", root.display()),
            Ofun::WriteFiles { root } => write!(f, "write({})", root.display()),
            Ofun::Network { domains } => write!(f, "network([{}])", domains.join(", ")),
            Ofun::Execute { programs } => write!(f, "exec([{}])", programs.join(", ")),
            Ofun::Environment { keys } => write!(f, "env([{}])", keys.join(", ")),
            Ofun::Time => write!(f, "time"),
            Ofun::Random => write!(f, "random"),
            Ofun::Stdio => write!(f, "stdio"),
            Ofun::Crypto => write!(f, "crypto"),
            Ofun::Bridge { language, target } => {
                if target == "*" {
                    write!(f, "bridge({language})")
                } else {
                    write!(f, "bridge({language}:{target})")
                }
            }
        }
    }
}

fn covers(granted: &Ofun, required: &Ofun) -> bool {
    if matches!(granted, Ofun::All) {
        return true;
    }
    match (granted, required) {
        (Ofun::ReadFiles { root: g }, Ofun::ReadFiles { root: r }) => {
            if g == std::path::Path::new("*") || g.to_string_lossy() == "*" {
                return true;
            }
            let r_canon = canonicalize_safe(r);
            let g_canon = canonicalize_safe(g);
            r_canon.starts_with(&g_canon)
        }
        (Ofun::WriteFiles { root: g }, Ofun::WriteFiles { root: r }) => {
            if g == std::path::Path::new("*") || g.to_string_lossy() == "*" {
                return true;
            }
            let r_canon = canonicalize_safe(r);
            let g_canon = canonicalize_safe(g);
            r_canon.starts_with(&g_canon)
        }
        (Ofun::Network { domains: g }, Ofun::Network { domains: r }) => {
            g.iter().any(|d| d == "*") || r.iter().all(|d| g.contains(d))
        }
        (Ofun::Environment { keys: g }, Ofun::Environment { keys: r }) => {
            g.iter().any(|k| k == "*") || r.iter().all(|k| g.contains(k))
        }
        (Ofun::Execute { programs: g }, Ofun::Execute { programs: r }) => {
            g.iter().any(|p| p == "*") || r.iter().all(|p| g.contains(p))
        }
        (Ofun::Time, Ofun::Time) => true,
        (Ofun::Random, Ofun::Random) => true,
        (Ofun::Stdio, Ofun::Stdio) => true,
        (Ofun::Crypto, Ofun::Crypto) => true,
        (
            Ofun::Bridge {
                language: g_lang,
                target: g_tgt,
            },
            Ofun::Bridge {
                language: r_lang,
                target: r_tgt,
            },
        ) => {
            let lang_ok = g_lang == r_lang || g_lang == "*";
            if !lang_ok {
                return false;
            }
            if g_tgt == "*" || g_tgt == r_tgt || r_tgt.starts_with(&format!("{g_tgt}:")) {
                return true;
            }
            // If the granted target is a bare filename (no path separator), allow matching
            // the filename portion of a path target (e.g. `math.wasm` covers `./plugins/math.wasm`
            // and `./plugins/math.wasm:add`), while path-qualified grants stay path-exact.
            if !g_tgt.contains('/') && !g_tgt.contains('\\') {
                let (r_mod, r_fn) = match r_tgt.rsplit_once(':') {
                    Some((m, f)) if !f.contains('/') && !f.contains('\\') => (m, f),
                    _ => (r_tgt.as_str(), ""),
                };
                let r_name = std::path::Path::new(r_mod)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(r_mod);
                if let Some((g_mod, g_fn)) = g_tgt.split_once(':') {
                    r_name == g_mod && r_fn == g_fn
                } else {
                    r_name == g_tgt
                }
            } else {
                false
            }
        }
        _ => false,
    }
}

/// 256-bit Odù capability grid (16 Odù domains × 16 methods = 256 bits = 32 bytes).
///
/// Used as an O(1) L1 permission pre-filter alongside L2 parameterized `Ofun` scopes.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct OduGrid(pub [u64; 4]);

impl OduGrid {
    /// Empty grid: all 256 domain/method bits cleared.
    pub const EMPTY: Self = Self([0; 4]);
    /// Full grid: all 256 domain/method bits set.
    pub const ALL: Self = Self([u64::MAX; 4]);

    /// Map `(domain_id, method_id)` in `0..16 × 0..16` to `(word_idx, bit_mask)`.
    #[inline]
    pub const fn bit_index(domain_id: u8, method_id: u8) -> Option<(usize, u64)> {
        if domain_id < 16 && method_id < 16 {
            let bit = (domain_id as usize) * 16 + (method_id as usize);
            Some((bit / 64, 1u64 << (bit % 64)))
        } else {
            None
        }
    }

    /// Grant a single `(domain_id, method_id)` bit.
    #[inline]
    pub const fn allow(&mut self, domain_id: u8, method_id: u8) {
        if let Some((word, mask)) = Self::bit_index(domain_id, method_id) {
            self.0[word] |= mask;
        }
    }

    /// Grant all 16 method bits for `domain_id < 16`.
    #[inline]
    pub const fn allow_domain(&mut self, domain_id: u8) {
        if domain_id < 16 {
            let word = (domain_id as usize) / 4;
            let shift = ((domain_id as usize) % 4) * 16;
            self.0[word] |= 0xFFFFu64 << shift;
        }
    }

    /// Revoke a single `(domain_id, method_id)` bit.
    #[inline]
    pub const fn revoke(&mut self, domain_id: u8, method_id: u8) {
        if let Some((word, mask)) = Self::bit_index(domain_id, method_id) {
            self.0[word] &= !mask;
        }
    }

    /// Revoke all 16 method bits for `domain_id < 16`.
    #[inline]
    pub const fn revoke_domain(&mut self, domain_id: u8) {
        if domain_id < 16 {
            let word = (domain_id as usize) / 4;
            let shift = ((domain_id as usize) % 4) * 16;
            self.0[word] &= !(0xFFFFu64 << shift);
        }
    }

    /// O(1) check whether `(domain_id, method_id)` is permitted.
    /// Infrastructure/non-principal domains (`>= 16`) are not gated by the 16×16 grid.
    #[inline]
    pub const fn allows(&self, domain_id: u8, method_id: u8) -> bool {
        match Self::bit_index(domain_id, method_id) {
            Some((word, mask)) => (self.0[word] & mask) != 0,
            None => true,
        }
    }

    /// O(1) check whether all bits in `required_mask` are permitted in `domain_id`'s 16-bit lane.
    #[inline]
    pub const fn allows_mask(&self, domain_id: u8, required_mask: u16) -> bool {
        if required_mask == 0 || domain_id >= 16 {
            return true;
        }
        let word = (domain_id as usize) / 4;
        let shift = ((domain_id as usize) % 4) * 16;
        let lane = ((self.0[word] >> shift) & 0xFFFF) as u16;
        (lane & required_mask) == required_mask
    }

    /// O(1) check whether any method in `domain_id` is permitted.
    #[inline]
    pub const fn allows_domain(&self, domain_id: u8) -> bool {
        if domain_id < 16 {
            let word = (domain_id as usize) / 4;
            let shift = ((domain_id as usize) % 4) * 16;
            (self.0[word] & (0xFFFFu64 << shift)) != 0
        } else {
            true
        }
    }

    /// Bitwise attenuation (intersection) with `mask`.
    #[inline]
    pub const fn attenuate(self, mask: Self) -> Self {
        Self([
            self.0[0] & mask.0[0],
            self.0[1] & mask.0[1],
            self.0[2] & mask.0[2],
            self.0[3] & mask.0[3],
        ])
    }

    /// Bitwise union with `other`.
    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self([
            self.0[0] | other.0[0],
            self.0[1] | other.0[1],
            self.0[2] | other.0[2],
            self.0[3] | other.0[3],
        ])
    }

    /// Returns `true` iff every bit set in `self` is also set in `parent`.
    #[inline]
    pub const fn is_subset_of(self, parent: Self) -> bool {
        (self.0[0] & !parent.0[0]) == 0
            && (self.0[1] & !parent.0[1]) == 0
            && (self.0[2] & !parent.0[2]) == 0
            && (self.0[3] & !parent.0[3]) == 0
    }

    /// Serialize to 32 little-endian bytes.
    #[inline]
    pub const fn as_bytes(&self) -> [u8; 32] {
        let w0 = self.0[0].to_le_bytes();
        let w1 = self.0[1].to_le_bytes();
        let w2 = self.0[2].to_le_bytes();
        let w3 = self.0[3].to_le_bytes();
        [
            w0[0], w0[1], w0[2], w0[3], w0[4], w0[5], w0[6], w0[7], w1[0], w1[1], w1[2], w1[3],
            w1[4], w1[5], w1[6], w1[7], w2[0], w2[1], w2[2], w2[3], w2[4], w2[5], w2[6], w2[7],
            w3[0], w3[1], w3[2], w3[3], w3[4], w3[5], w3[6], w3[7],
        ]
    }

    /// Deserialize from 32 little-endian bytes.
    #[inline]
    pub const fn from_bytes(b: [u8; 32]) -> Self {
        Self([
            u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]),
            u64::from_le_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]),
            u64::from_le_bytes([b[16], b[17], b[18], b[19], b[20], b[21], b[22], b[23]]),
            u64::from_le_bytes([b[24], b[25], b[26], b[27], b[28], b[29], b[30], b[31]]),
        ])
    }
}

/// A set of granted capabilities
#[derive(Debug, Clone)]
pub struct CapabilitySet {
    capabilities: Vec<Ofun>,
    violations: Vec<CapabilityViolation>,
    sacrificed: Vec<Ofun>,
    odu_grid: OduGrid,
    deny: OduGrid,
    denied_methods: Vec<(u8, u16)>,
}

impl Default for CapabilitySet {
    fn default() -> Self {
        Self {
            capabilities: Vec::new(),
            violations: Vec::new(),
            sacrificed: Vec::new(),
            odu_grid: OduGrid::ALL,
            deny: OduGrid::EMPTY,
            denied_methods: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CapabilityViolation {
    pub capability: Ofun,
    pub call_site: String,
    pub timestamp: String,
}

impl CapabilitySet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn grant(&mut self, cap: Ofun) {
        // Block the grant if any sacrificed capability covers the target capability
        if self.sacrificed.iter().any(|sac| covers(sac, &cap)) {
            return;
        }
        if !self.capabilities.contains(&cap) {
            self.capabilities.push(cap);
        }
    }

    /// Grant full, unrestricted capability across all operations
    pub fn grant_all(&mut self) {
        self.grant(Ofun::All);
    }

    /// Check if an operation is allowed
    pub fn check(&self, required: &Ofun) -> bool {
        // If the required capability is covered by any sacrificed capability, it is denied
        if self.sacrificed.iter().any(|sac| covers(sac, required)) {
            return false;
        }
        self.capabilities
            .iter()
            .any(|granted| covers(granted, required))
    }

    /// Get all granted capabilities
    pub fn all(&self) -> &[Ofun] {
        &self.capabilities
    }

    /// Get all sacrificed capabilities
    pub fn sacrificed(&self) -> &[Ofun] {
        &self.sacrificed
    }

    /// Get recorded violations (for audit/debugging)
    pub fn violations(&self) -> &[CapabilityViolation] {
        &self.violations
    }

    /// Record a capability violation
    pub fn record_violation(&mut self, cap: Ofun, call_site: &str) {
        self.violations.push(CapabilityViolation {
            capability: cap,
            call_site: call_site.to_string(),
            timestamp: format!("{:?}", std::time::SystemTime::now()),
        });
    }

    /// Revoke a previously granted capability (Sacrifice)
    pub fn revoke(&mut self, cap: &Ofun) {
        self.capabilities.retain(|c| c != cap);
        if !self.sacrificed.contains(cap) {
            self.sacrificed.push(cap.clone());
        }
    }

    /// Revoke capabilities matching a predicate (Sacrifice)
    pub fn remove_matching<F>(&mut self, mut f: F)
    where
        F: FnMut(&Ofun) -> bool,
    {
        let mut removed = Vec::new();
        self.capabilities.retain(|c| {
            if f(c) {
                removed.push(c.clone());
                false
            } else {
                true
            }
        });
        for c in removed {
            if !self.sacrificed.contains(&c) {
                self.sacrificed.push(c);
            }
        }
    }

    /// Inherit capabilities from a parent set
    pub fn inherit_from(&mut self, parent: &CapabilitySet) {
        // Inherit the sacrificed list first to prevent illegal grants
        for cap in &parent.sacrificed {
            if !self.sacrificed.contains(cap) {
                self.sacrificed.push(cap.clone());
            }
        }
        // Remove any existing capabilities that are now covered by newly inherited sacrifices
        self.capabilities
            .retain(|c| !self.sacrificed.iter().any(|sac| covers(sac, c)));

        for cap in &parent.capabilities {
            if !self.capabilities.contains(cap)
                && !self.sacrificed.iter().any(|sac| covers(sac, cap))
            {
                self.capabilities.push(cap.clone());
            }
        }
        self.odu_grid = self.odu_grid.attenuate(parent.odu_grid);
        self.deny = self.deny.union(parent.deny);
        for &(d, m) in &parent.denied_methods {
            if !self.denied_methods.contains(&(d, m)) {
                self.denied_methods.push((d, m));
            }
        }
    }

    /// Return the intersection (`self ∩ ceiling`) of two capability sets.
    ///
    /// Used when a manifest (`ifa.toml`) acts as a ceiling over CLI `--allow-*` grants:
    /// neither side can grant authority the other forbids.
    pub fn intersect(&self, ceiling: &CapabilitySet) -> CapabilitySet {
        let mut denied_methods = self.denied_methods.clone();
        for &(d, m) in &ceiling.denied_methods {
            if !denied_methods.contains(&(d, m)) {
                denied_methods.push((d, m));
            }
        }
        let mut out = CapabilitySet {
            capabilities: Vec::new(),
            violations: Vec::new(),
            sacrificed: Vec::new(),
            odu_grid: self.odu_grid.attenuate(ceiling.odu_grid),
            deny: self.deny.union(ceiling.deny),
            denied_methods,
        };

        for cap in &self.sacrificed {
            out.sacrificed.push(cap.clone());
        }
        for cap in &ceiling.sacrificed {
            if !out.sacrificed.contains(cap) {
                out.sacrificed.push(cap.clone());
            }
        }

        for cap in &self.capabilities {
            if ceiling.check(cap) {
                out.grant(cap.clone());
            }
        }
        for cap in &ceiling.capabilities {
            if self.check(cap) {
                out.grant(cap.clone());
            }
        }

        out
    }

    /// Return the 256-bit L1 Odù capability grid.
    #[inline]
    pub fn odu_grid(&self) -> OduGrid {
        self.odu_grid
    }

    /// Return the monotonic 256-bit Odù deny mask.
    #[inline]
    pub fn denied_grid(&self) -> OduGrid {
        self.deny
    }

    /// Attenuate the 256-bit L1 Odù capability grid via bitwise AND.
    #[inline]
    pub fn attenuate_odu(&mut self, mask: OduGrid) {
        self.odu_grid = self.odu_grid.attenuate(mask);
    }

    /// Revoke a single `(domain_id, method_id)` without altering `OduGrid` effect bits.
    #[inline]
    pub fn revoke_odu(&mut self, domain_id: u8, method_id: u8) {
        self.deny_odu_method(domain_id, method_id as u16);
    }

    /// Revoke all methods for `domain_id` in the L1 Odù grid.
    #[inline]
    pub fn revoke_odu_domain(&mut self, domain_id: u8) {
        self.odu_grid.revoke_domain(domain_id);
        self.deny.allow_domain(domain_id);
    }

    /// Explicitly prohibit `(domain_id, method_id)` without colliding with `OduGrid` effect bits.
    #[inline]
    pub fn deny_odu(&mut self, domain_id: u8, method_id: u8) {
        self.deny_odu_method(domain_id, method_id as u16);
    }

    /// Explicitly prohibit `(domain_id, method_id)` (16-bit or low-byte normalized).
    pub fn deny_odu_method(&mut self, domain_id: u8, method_id: u16) {
        let low = method_id & 0x00FF;
        if !self.denied_methods.contains(&(domain_id, low)) {
            self.denied_methods.push((domain_id, low));
        }
    }

    /// Check whether `(domain_id, method_id)` is not explicitly denied.
    #[inline]
    pub fn allows_odu_method(&self, domain_id: u8, method_id: u16) -> bool {
        let low = method_id & 0x00FF;
        !self.denied_methods.contains(&(domain_id, low))
    }

    /// Explicitly prohibit all methods for `domain_id` in the monotonic deny mask.
    #[inline]
    pub fn deny_odu_domain(&mut self, domain_id: u8) {
        self.deny.allow_domain(domain_id);
    }

    /// O(1) L1 check whether `(domain_id, method_id)` is allowed.
    #[inline]
    pub fn allows_odu(&self, domain_id: u8, method_id: u8) -> bool {
        if domain_id < 16 && method_id < 16 {
            self.odu_grid.allows(domain_id, method_id)
                && !self.deny.allows(domain_id, method_id)
                && self.allows_odu_method(domain_id, method_id as u16)
        } else if domain_id < 16 {
            self.allows_odu_domain(domain_id) && self.allows_odu_method(domain_id, method_id as u16)
        } else {
            true
        }
    }

    /// O(1) L1 check whether all effect-class bits in `required_mask` are permitted in `domain_id`'s lane.
    #[inline]
    pub fn allows_odu_mask(&self, domain_id: u8, required_mask: u16) -> bool {
        if required_mask == 0 || domain_id >= 16 {
            return true;
        }
        let word = (domain_id as usize) / 4;
        let shift = ((domain_id as usize) % 4) * 16;
        let effective = (((self.odu_grid.0[word] & !self.deny.0[word]) >> shift) & 0xFFFF) as u16;
        (effective & required_mask) == required_mask
    }

    /// O(1) L1 check whether any method in `domain_id` is allowed (`allowed & !denied`).
    #[inline]
    pub fn allows_odu_domain(&self, domain_id: u8) -> bool {
        if domain_id < 16 {
            let word = (domain_id as usize) / 4;
            let shift = ((domain_id as usize) % 4) * 16;
            let effective = self.odu_grid.0[word] & !self.deny.0[word];
            (effective & (0xFFFFu64 << shift)) != 0
        } else {
            true
        }
    }

    /// Check if a specific capability is granted (exact match)
    pub fn has(&self, cap: &Ofun) -> bool {
        self.capabilities.contains(cap) && !self.sacrificed.contains(cap)
    }
}

fn normalize_path(path: &std::path::Path) -> PathBuf {
    let mut stack = Vec::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if stack.len() > 1 {
                    stack.pop();
                }
            }
            std::path::Component::Normal(c) => {
                stack.push(c);
            }
            c => {
                stack.push(c.as_os_str());
            }
        }
    }
    stack.iter().collect()
}

pub fn canonicalize_safe(path: &std::path::Path) -> PathBuf {
    let abs_path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(cwd) => cwd.join(path),
            Err(_) => path.to_path_buf(),
        }
    };

    let mut ancestor = abs_path.clone();
    let mut components = Vec::new();

    while ancestor.symlink_metadata().is_err() && ancestor.parent().is_some() {
        if let Some(file_name) = ancestor.file_name() {
            components.push(file_name.to_owned());
        }
        ancestor.pop();
    }

    let mut resolved = if ancestor.symlink_metadata().is_ok() {
        match ancestor.canonicalize() {
            Ok(canon) => canon,
            Err(_) => ancestor,
        }
    } else {
        ancestor
    };

    for comp in components.into_iter().rev() {
        resolved.push(comp);
    }

    normalize_path(&resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_capability_wildcards_across_all_variants() {
        // ReadFiles wildcard
        assert!(covers(
            &Ofun::ReadFiles {
                root: PathBuf::from("*")
            },
            &Ofun::ReadFiles {
                root: PathBuf::from("/etc/passwd")
            }
        ));

        // WriteFiles wildcard
        assert!(covers(
            &Ofun::WriteFiles {
                root: PathBuf::from("*")
            },
            &Ofun::WriteFiles {
                root: PathBuf::from("/var/log/syslog")
            }
        ));

        // Network wildcard
        assert!(covers(
            &Ofun::Network {
                domains: vec!["*".to_string()]
            },
            &Ofun::Network {
                domains: vec!["api.github.com".to_string(), "crates.io".to_string()]
            }
        ));

        // Environment wildcard
        assert!(covers(
            &Ofun::Environment {
                keys: vec!["*".to_string()]
            },
            &Ofun::Environment {
                keys: vec!["PATH".to_string(), "HOME".to_string()]
            }
        ));

        // Execute wildcard
        assert!(covers(
            &Ofun::Execute {
                programs: vec!["*".to_string()]
            },
            &Ofun::Execute {
                programs: vec!["git".to_string(), "cargo".to_string()]
            }
        ));

        // Bridge wildcard and target scoping
        assert!(covers(
            &Ofun::Bridge {
                language: "*".to_string(),
                target: "*".to_string(),
            },
            &Ofun::Bridge {
                language: "python".to_string(),
                target: "numpy".to_string(),
            }
        ));
        assert!(covers(
            &Ofun::Bridge {
                language: "wasm".to_string(),
                target: "math.wasm".to_string(),
            },
            &Ofun::Bridge {
                language: "wasm".to_string(),
                target: "math.wasm:add".to_string(),
            }
        ));
        assert!(!covers(
            &Ofun::Bridge {
                language: "wasm".to_string(),
                target: "math.wasm".to_string(),
            },
            &Ofun::Bridge {
                language: "wasm".to_string(),
                target: "other.wasm".to_string(),
            }
        ));

        // Typed superuser capability
        assert!(covers(
            &Ofun::All,
            &Ofun::ReadFiles {
                root: PathBuf::from("/etc/shadow")
            }
        ));
        assert!(covers(
            &Ofun::All,
            &Ofun::Execute {
                programs: vec!["reboot".to_string()]
            }
        ));
    }

    #[test]
    fn test_odu_grid_attenuation_and_subset() {
        let mut parent_grid = OduGrid::EMPTY;
        parent_grid.allow_domain(3); // Odi
        parent_grid.allow(4, 1); // Irosu.fo
        assert!(parent_grid.allows(3, 0));
        assert!(parent_grid.allows(3, 15));
        assert!(parent_grid.allows(4, 1));
        assert!(!parent_grid.allows(4, 2));

        let mut mask = OduGrid::EMPTY;
        mask.allow(4, 1);
        mask.allow(12, 0); // Otura — not in parent!

        let child_grid = parent_grid.attenuate(mask);
        assert!(child_grid.allows(4, 1));
        assert!(!child_grid.allows(12, 0));
        assert!(child_grid.is_subset_of(parent_grid));
        assert!(!mask.is_subset_of(parent_grid));

        // 32-byte serialization roundtrip
        let roundtrip = OduGrid::from_bytes(parent_grid.as_bytes());
        assert_eq!(roundtrip, parent_grid);

        // CapabilitySet::inherit_from intersects OduGrid
        let mut parent_caps = CapabilitySet::new();
        parent_caps.revoke_odu(4, 2);
        let mut child_caps = CapabilitySet::new();
        child_caps.inherit_from(&parent_caps);
        assert!(child_caps.odu_grid().is_subset_of(parent_caps.odu_grid()));
        assert!(!child_caps.allows_odu(4, 2));
        assert!(child_caps.allows_odu(4, 1));
    }

    #[test]
    fn test_capability_set_intersect_acts_as_ceiling() {
        let mut cli = CapabilitySet::new();
        cli.grant(Ofun::Stdio);
        cli.grant(Ofun::Time);
        cli.grant(Ofun::ReadFiles {
            root: PathBuf::from("/workspace"),
        });

        let mut manifest = CapabilitySet::new();
        manifest.grant(Ofun::Stdio);
        manifest.grant(Ofun::ReadFiles {
            root: PathBuf::from("/workspace/sub"),
        });
        manifest.grant(Ofun::Network {
            domains: vec!["example.com".to_string()],
        });

        let effective = cli.intersect(&manifest);
        assert!(effective.check(&Ofun::Stdio));
        assert!(!effective.check(&Ofun::Time));
        assert!(!effective.check(&Ofun::Network {
            domains: vec!["example.com".to_string()],
        }));
        assert!(effective.check(&Ofun::ReadFiles {
            root: PathBuf::from("/workspace/sub/a.txt"),
        }));
        assert!(!effective.check(&Ofun::ReadFiles {
            root: PathBuf::from("/workspace/other.txt"),
        }));

        let mut all = CapabilitySet::new();
        all.grant_all();
        let capped = all.intersect(&manifest);
        assert!(!capped.check(&Ofun::Time));
        assert!(capped.check(&Ofun::Network {
            domains: vec!["example.com".to_string()],
        }));
    }
}
