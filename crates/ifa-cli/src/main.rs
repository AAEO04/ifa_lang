//! # Ifá-Lang CLI
//!
//! Command-line interface for Ifá-Lang - The Yoruba Programming Language.

mod cache;
mod debug_adapter;
mod deploy;
mod docgen;
mod lsp;
mod oja;

use clap::{CommandFactory, Parser, Subcommand};
use eyre::{Result, WrapErr};
use ifa_parser::parse;
use ifa_types::ast::Program;
use ifa_vm::IfaValue;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "ifa")]
#[command(author = "Ifá-Lang Contributors")]
#[command(version)]
#[command(about = "Ifá-Lang - The Yoruba Programming Language", long_about = None)]
#[command(propagate_version = true)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run an Ifá-Lang program
    Run {
        /// Path to .ifa source file
        file: PathBuf,
        /// Arguments to pass to the program
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,

        /// Allow all permissions (insecure)
        #[arg(long)]
        allow_all: bool,

        /// Allow read access to specific paths
        #[arg(long)]
        allow_read: Vec<PathBuf>,

        /// Allow write access to specific paths
        #[arg(long)]
        allow_write: Vec<PathBuf>,

        /// Allow network access to specific domains
        #[arg(long)]
        allow_net: Vec<String>,

        /// Allow environment variable access
        #[arg(long)]
        allow_env: Vec<String>,

        /// Allow executing external programs (Ogunda.sise / run)
        #[arg(long)]
        allow_exec: Vec<String>,

        /// Allow execution of time functions
        #[arg(long)]
        allow_time: bool,
        /// Allow cryptographic operations (Irete)
        #[arg(long)]
        allow_crypto: bool,

        /// Allow random number generation (on by default unless --cert-chain is used)
        #[arg(long)]
        allow_random: Option<bool>,

        /// Allow Polyglot FFI for JavaScript
        #[arg(long)]
        allow_js: bool,

        /// Allow Polyglot FFI for Python
        #[arg(long)]
        allow_python: bool,

        /// Allow Wasm/Coop bridge target (e.g. --allow-wasm math.wasm or --allow-wasm *)
        #[arg(long = "allow-wasm")]
        allow_wasm: Vec<String>,

        /// Sandbox mode: wasm (OmniBox WASM sandbox), native (Igbale OS sandbox), none (no sandbox)
        #[arg(long, default_value = "none")]
        sandbox: String,

        /// Execution fuel budget (Ẹbọ conserved ticks; halts with FuelExhausted when spent)
        #[arg(long)]
        fuel: Option<u64>,

        /// Deterministic cooperative scheduler task quantum (ticks per slice)
        #[arg(long)]
        quantum: Option<usize>,

        /// Record all crossroads host calls and SHA-256 chain head to a witness file (JSON)
        #[arg(long)]
        witness: Option<PathBuf>,

        /// Sign the recorded witness `chain_head` with Ed25519 (via Irete)
        #[arg(long, requires = "witness")]
        sign_witness: bool,

        /// External Ed25519 PKCS#8 private key file to sign the witness (implies --sign-witness)
        #[arg(long, requires = "witness")]
        sign_key: Option<PathBuf>,

        /// Replay a witnessed run from a witness file (bypasses host OduRegistry and verifies chain head)
        #[arg(long, conflicts_with = "witness")]
        replay: Option<PathBuf>,

        /// Trusted external Ed25519 public key file to verify the witness signature during --replay
        #[arg(long, requires = "replay")]
        verify_key: Option<PathBuf>,
    },

    /// Compile to bytecode (.ifab)
    Bytecode {
        /// Path to .ifa source file
        file: PathBuf,
        /// Output path
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Target profile: native (default 64-bit .ifab) or embedded (32-bit MCU bytecode)
        #[arg(long, default_value = "native")]
        target: String,
    },

    /// Disassemble .ifa or .ifab bytecode instructions
    Disasm {
        /// Path to .ifa source or .ifab bytecode file
        file: PathBuf,
    },

    /// Diff two recorded `.witness` files and report the first divergence
    WitnessDiff {
        /// First `.witness` file
        left: PathBuf,
        /// Second `.witness` file
        right: PathBuf,
    },

    /// Run compiled bytecode
    Runb {
        /// Path to .ifab bytecode file
        file: PathBuf,
        /// Arguments to pass to the program
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,

        /// Bypass Babalawo static analysis check and source file verification
        #[arg(short, long)]
        force: bool,

        /// Allow all permissions (insecure)
        #[arg(long)]
        allow_all: bool,

        /// Allow read access to specific paths
        #[arg(long)]
        allow_read: Vec<PathBuf>,

        /// Allow write access to specific paths
        #[arg(long)]
        allow_write: Vec<PathBuf>,

        /// Allow network access to specific domains
        #[arg(long)]
        allow_net: Vec<String>,

        /// Allow environment variable access
        #[arg(long)]
        allow_env: Vec<String>,

        /// Allow executing external programs (Ogunda.sise / run)
        #[arg(long)]
        allow_exec: Vec<String>,

        /// Allow execution of time functions
        #[arg(long)]
        allow_time: bool,
        /// Allow cryptographic operations (Irete)
        #[arg(long)]
        allow_crypto: bool,

        /// Allow random number generation (on by default unless --cert-chain is used)
        #[arg(long)]
        allow_random: Option<bool>,

        /// Allow Polyglot FFI for JavaScript
        #[arg(long)]
        allow_js: bool,

        /// Allow Polyglot FFI for Python
        #[arg(long)]
        allow_python: bool,

        /// Allow Wasm/Coop bridge target (e.g. --allow-wasm math.wasm or --allow-wasm *)
        #[arg(long = "allow-wasm")]
        allow_wasm: Vec<String>,

        /// Execution fuel budget (Ẹbọ conserved ticks; halts with FuelExhausted when spent)
        #[arg(long)]
        fuel: Option<u64>,

        /// Deterministic cooperative scheduler task quantum (ticks per slice)
        #[arg(long)]
        quantum: Option<usize>,

        /// Record all crossroads host calls and SHA-256 chain head to a witness file (JSON)
        #[arg(long)]
        witness: Option<PathBuf>,

        /// Sign the recorded witness `chain_head` with Ed25519 (via Irete)
        #[arg(long, requires = "witness")]
        sign_witness: bool,

        /// External Ed25519 PKCS#8 private key file to sign the witness (implies --sign-witness)
        #[arg(long, requires = "witness")]
        sign_key: Option<PathBuf>,

        /// Replay a witnessed run from a witness file (bypasses host OduRegistry and verifies chain head)
        #[arg(long, conflicts_with = "witness")]
        replay: Option<PathBuf>,

        /// Trusted external Ed25519 public key file to verify the witness signature during --replay
        #[arg(long, requires = "replay")]
        verify_key: Option<PathBuf>,
    },

    /// [Experimental, ungoverned] Transpile to Rust native executable (use 'ifa pack' for full VM parity & governance)
    Build {
        /// Path to .ifa source file
        file: PathBuf,
        /// Output path
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Target triple (e.g., x86_64-unknown-linux-gnu)
        #[arg(long)]
        target: Option<String>,

        /// Output as reusable Cargo project (instead of building executable)
        #[arg(long)]
        project: bool,

        /// Run cargo build in offline mode
        #[arg(long)]
        offline: bool,
    },

    /// Pack .ifa into a self-contained governed VM executable (runtime + .ifab + baked policy)
    Pack {
        /// Path to .ifa source file
        file: PathBuf,
        /// Output executable path
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Allow all permissions (still capped by ifa.toml if present)
        #[arg(long)]
        allow_all: bool,
        /// Allow read access to specific paths
        #[arg(long)]
        allow_read: Vec<PathBuf>,
        /// Allow write access to specific paths
        #[arg(long)]
        allow_write: Vec<PathBuf>,
        /// Allow network access to specific domains
        #[arg(long)]
        allow_net: Vec<String>,
        /// Allow environment variable access
        #[arg(long)]
        allow_env: Vec<String>,
        /// Allow executing external programs (Ogunda.sise / run)
        #[arg(long)]
        allow_exec: Vec<String>,
        /// Allow execution of time functions
        #[arg(long)]
        allow_time: bool,
        /// Allow cryptographic operations (Irete)
        #[arg(long)]
        allow_crypto: bool,
        /// Allow random number generation (on by default unless --cert-chain is used)
        #[arg(long)]
        allow_random: Option<bool>,
        /// Allow Polyglot FFI for JavaScript
        #[arg(long)]
        allow_js: bool,
        /// Allow Polyglot FFI for Python
        #[arg(long)]
        allow_python: bool,
        /// Allow Wasm/Coop bridge target
        #[arg(long = "allow-wasm")]
        allow_wasm: Vec<String>,
        /// Execution fuel budget (Ẹbọ conserved ticks)
        #[arg(long)]
        fuel: Option<u64>,
        /// Deterministic cooperative scheduler task quantum (ticks per slice)
        #[arg(long)]
        quantum: Option<usize>,
        /// Sign the packed manifest with Ed25519 (verified on startup)
        #[arg(long)]
        sign: bool,
        /// Optional Ed25519 PKCS#8 private key file for signing the packed manifest
        #[arg(long)]
        sign_key: Option<PathBuf>,
        /// Optional path to write the Ed25519 public key for external verification
        #[arg(long)]
        emit_pub: Option<PathBuf>,
        /// Optional Àṣẹ capability certificate chain JSON file (attenuated delegation chain)
        #[arg(long)]
        cert_chain: Option<PathBuf>,
        /// Optional runtime binary stub to pack onto (defaults to sibling ifa-runner or current executable; enables cross-OS packing)
        #[arg(long)]
        runtime: Option<PathBuf>,
    },

    /// Inspect or verify an IFAPACK governed executable (verifies signature when --trust-key or IFA_PACK_TRUST_KEY is provided)
    PackVerify {
        /// Path to packed executable
        file: PathBuf,
        /// Trusted Ed25519 public key file (or set IFA_PACK_TRUST_KEY); omit to inspect manifest policy
        #[arg(long)]
        trust_key: Option<PathBuf>,
    },

    /// Explain a Babalawo diagnostic rule code (or list all documented rules)
    Explain {
        /// Diagnostic rule code (e.g. EXPLICIT_MOVE_REQUIRED, UNUSED_FUTURE)
        code: Option<String>,
        /// List all documented diagnostic rule codes
        #[arg(long)]
        list: bool,
    },

    /// Manage Àṣẹ capability delegation certificates (mint, delegate, verify)
    Cert {
        #[command(subcommand)]
        command: CertCommands,
    },

    /// Flash to embedded device
    Flash {
        /// Path to .ifa source file
        file: PathBuf,
        /// Target device (e.g., esp32, stm32f4)
        #[arg(long)]
        target: String,
        /// Serial port
        #[arg(long)]
        port: Option<String>,
    },

    /// Run in sandbox
    Sandbox {
        #[command(subcommand)]
        command: SandboxCommands,
    },

    /// Package management (Ọjà)
    Oja {
        #[command(subcommand)]
        command: OjaCommands,
    },

    /// Check syntax without running
    Check {
        /// Path to .ifa source file
        file: PathBuf,
        /// Target tier used to pick diagnostic severity
        ///
        /// `native` (default) warns about undeclared capabilities because the
        /// runtime still fails closed. `embedded` errors instead: there is no
        /// runtime check on that tier, so an undeclared capability is a build
        /// defect.
        #[arg(long, default_value = "native", value_parser = ["native", "embedded"])]
        target: String,
        /// Print inferred static capability/effect manifest
        #[arg(long)]
        effects: bool,
    },

    /// Verify a witness log against an .ifa source file (signature + deterministic replay)
    Verify {
        /// Path to witness JSON file
        witness: PathBuf,
        /// Path to .ifa source file
        file: PathBuf,
        /// Trusted external Ed25519 public key file (DER)
        #[arg(long)]
        verify_key: Option<PathBuf>,
    },

    /// Format source code
    Fmt {
        /// Path to .ifa source file
        file: PathBuf,
        /// Check only, don't modify
        #[arg(long)]
        check: bool,
        /// Acknowledge that the formatter is not yet release-stable
        #[arg(long)]
        unstable: bool,
    },

    /// Start Language Server (LSP)
    Lsp,

    /// Interactive REPL
    Repl,

    /// Show version info
    Version,

    /// Run the Babalawo linter/type checker
    Babalawo {
        /// Path to .ifa file or directory
        path: PathBuf,
        /// Strict mode (warnings become errors)
        #[arg(long)]
        strict: bool,
        /// Output format: minimal, compact, json, verbose
        #[arg(long, default_value = "minimal")]
        format: String,
        /// Fast mode (skip proverbs/wisdom for performance)
        #[arg(long)]
        fast: bool,
        /// Custom taboos to enforce (e.g., frontend:db)
        #[arg(long = "taboo")]
        taboos: Vec<String>,
    },

    /// Generate documentation
    Doc {
        /// Input directory containing .ifa files
        input: PathBuf,
        /// Output directory for HTML docs
        #[arg(short, long, default_value = "docs")]
        output: PathBuf,
    },

    /// Run tests (Idanwo)
    Test {
        /// Path to test file or directory
        path: Option<PathBuf>,
        /// Verbose output
        #[arg(short, long)]
        verbose: bool,
        /// Collect and report line execution coverage
        #[arg(long)]
        coverage: bool,
    },

    /// Zero-Config Deployment scanner
    Deploy {
        /// Project directory
        #[arg(default_value = ".")]
        path: PathBuf,
    },

    /// Start Debug Adapter (DAP)
    Debug {
        /// File to debug
        #[arg(long)]
        file: Option<PathBuf>,
    },

    /// Update Ifá-Lang toolchain to the latest version
    SelfUpdate,
}

#[derive(Subcommand)]
enum SandboxCommands {
    /// Run script in sandbox
    Run {
        file: PathBuf,
        #[arg(long, default_value = "30")]
        timeout: u64,
    },
    /// Demo sandbox features
    Demo,
    /// List active containers
    List,
}

#[derive(Subcommand)]
enum OjaCommands {
    /// Initialize new project
    Init {
        /// Project name (default: current directory name)
        #[arg(default_value = "ifa-project")]
        name: String,

        /// Project Domain Template (basic, fullstack, game, ml, iot)
        #[arg(long, default_value = "basic")]
        domain: String,
    },
    /// Add dependency
    Add {
        /// Git URL or package path
        url: String,
        /// Optional alias for the dependency
        #[arg(long)]
        alias: Option<String>,
    },
    /// Remove dependency
    Remove {
        /// Dependency name
        name: String,
    },
    /// Build project
    Build {
        /// Build in release mode
        #[arg(long)]
        release: bool,
    },
    /// Run project
    Run {
        /// Arguments to pass
        #[arg(trailing_var_arg = true)]
        args: Vec<String>,
    },
    /// Run tests
    Test,
    /// Install dependencies
    Install,
    /// List dependencies
    List,
    /// Update dependencies (re-resolve and regenerate oja.lock)
    Update,
    /// Show full dependency tree
    Tree,
    /// Search registry for packages
    Search {
        /// Search query
        query: String,
    },
    /// Audit installed dependencies for vulnerabilities
    Audit,
    /// Sign `oja.lock` packages with an Ed25519 key
    Sign {
        /// Optional path to PKCS#8 Ed25519 private key (generates one if omitted)
        #[arg(long)]
        key: Option<PathBuf>,
    },
    /// Upgrade Ifá-Lang CLI to latest version
    Upgrade,
    /// Publish package to registry (Git Tag)
    Publish,
}

#[derive(Subcommand)]
enum CertCommands {
    /// Generate an Ed25519 PKCS#8 private key and raw public key pair
    Keygen {
        /// Output path for PKCS#8 Ed25519 private key
        #[arg(long)]
        out_priv: PathBuf,
        /// Output path for raw Ed25519 public key
        #[arg(long)]
        out_pub: PathBuf,
    },
    /// Mint a root Àṣẹ capability certificate (writes a 1-element chain JSON)
    Mint {
        /// Issuer Ed25519 PKCS#8 private key file (root authority)
        #[arg(long)]
        issuer_key: PathBuf,
        /// Subject raw Ed25519 public key file
        #[arg(long)]
        subject_pub: PathBuf,
        /// Output JSON path for the certificate chain
        #[arg(short, long)]
        out: PathBuf,
        #[command(flatten)]
        caps: CertCapArgs,
        /// Fuel budget ceiling for this certificate
        #[arg(long)]
        fuel: Option<u64>,
        /// Time-to-live in seconds from now
        #[arg(long, conflicts_with = "expires_at")]
        ttl_secs: Option<u64>,
        /// Explicit Unix timestamp (seconds) when this certificate expires
        #[arg(long)]
        expires_at: Option<u64>,
    },
    /// Delegate an attenuated child Àṣẹ certificate from an existing chain
    Delegate {
        /// Input parent certificate chain JSON file
        #[arg(long)]
        parent_chain: PathBuf,
        /// Issuer Ed25519 PKCS#8 private key file (must match parent leaf subject_key)
        #[arg(long)]
        issuer_key: PathBuf,
        /// Child subject raw Ed25519 public key file
        #[arg(long)]
        subject_pub: PathBuf,
        /// Output JSON path for the extended certificate chain
        #[arg(short, long)]
        out: PathBuf,
        #[command(flatten)]
        caps: CertCapArgs,
        /// Attenuated fuel budget ceiling (must be <= parent fuel_slice)
        #[arg(long)]
        fuel: Option<u64>,
        /// Time-to-live in seconds from now (must be <= parent expiry)
        #[arg(long, conflicts_with = "expires_at")]
        ttl_secs: Option<u64>,
        /// Explicit Unix timestamp (seconds) when this certificate expires
        #[arg(long)]
        expires_at: Option<u64>,
    },
    /// Verify and inspect an Àṣẹ certificate chain JSON file
    Verify {
        /// Path to Àṣẹ certificate chain JSON file
        file: PathBuf,
        /// Trusted root Ed25519 public key file (or set IFA_PACK_TRUST_KEY)
        #[arg(long)]
        trust_key: Option<PathBuf>,
    },
}

#[derive(clap::Args, Clone)]
struct CertCapArgs {
    /// Allow all capabilities
    #[arg(long)]
    allow_all: bool,
    /// Allow read access to specific paths
    #[arg(long)]
    allow_read: Vec<PathBuf>,
    /// Allow write access to specific paths
    #[arg(long)]
    allow_write: Vec<PathBuf>,
    /// Allow network access to specific domains
    #[arg(long)]
    allow_net: Vec<String>,
    /// Allow environment variable access
    #[arg(long)]
    allow_env: Vec<String>,
    /// Allow executing external programs
    #[arg(long)]
    allow_exec: Vec<String>,
    /// Allow time functions
    #[arg(long)]
    allow_time: bool,
    /// Allow cryptographic operations (Irete)
    #[arg(long)]
    allow_crypto: bool,
    /// Allow random number generation
    #[arg(long)]
    allow_random: bool,
    /// Allow Polyglot FFI for JavaScript
    #[arg(long)]
    allow_js: bool,
    /// Allow Polyglot FFI for Python
    #[arg(long)]
    allow_python: bool,
    /// Allow Wasm/Coop bridge targets
    #[arg(long = "allow-wasm")]
    allow_wasm: Vec<String>,
    /// Deny an entire Odù domain (e.g., otura, ogunda, odi, irete, or domain id 0-15)
    #[arg(long = "deny-odu")]
    deny_odu: Vec<String>,
}

fn parse_odu_domain_id(name: &str) -> Result<u8> {
    if let Ok(id) = name.trim().parse::<u8>()
        && id < 16
    {
        return Ok(id);
    }
    match name.trim().to_ascii_lowercase().as_str() {
        "ogbe" => Ok(0),
        "oyeku" => Ok(1),
        "iwori" => Ok(2),
        "odi" => Ok(3),
        "irosu" => Ok(4),
        "owonrin" => Ok(5),
        "obara" => Ok(6),
        "okanran" => Ok(7),
        "ogunda" => Ok(8),
        "osa" => Ok(9),
        "ika" => Ok(10),
        "oturupon" => Ok(11),
        "otura" => Ok(12),
        "irete" => Ok(13),
        "ose" => Ok(14),
        "ofun" => Ok(15),
        other => Err(color_eyre::eyre::eyre!(
            "Unknown Odù domain '{other}' (expected name like otura/ogunda or id 0..15)"
        )),
    }
}

#[allow(clippy::too_many_arguments)]
fn grant_capability_flags(
    caps: &mut ifa_sandbox::CapabilitySet,
    allow_all: bool,
    allow_read: &[PathBuf],
    allow_write: &[PathBuf],
    allow_net: &[String],
    allow_env: &[String],
    allow_exec: &[String],
    allow_time: bool,
    allow_crypto: bool,
    allow_random: bool,
    allow_js: bool,
    allow_python: bool,
    allow_wasm: &[String],
) {
    use ifa_sandbox::Ofun;
    if allow_all {
        caps.grant_all();
        return;
    }
    caps.grant(Ofun::Stdio);
    for path in allow_read {
        caps.grant(Ofun::ReadFiles { root: path.clone() });
    }
    for path in allow_write {
        caps.grant(Ofun::WriteFiles { root: path.clone() });
    }
    if !allow_net.is_empty() {
        caps.grant(Ofun::Network {
            domains: allow_net.to_vec(),
        });
    }
    if !allow_env.is_empty() {
        caps.grant(Ofun::Environment {
            keys: allow_env.to_vec(),
        });
    }
    if !allow_exec.is_empty() {
        caps.grant(Ofun::Execute {
            programs: allow_exec.to_vec(),
        });
    }
    if allow_time {
        caps.grant(Ofun::Time);
    }
    if allow_crypto {
        caps.grant(Ofun::Crypto);
    }
    if allow_random {
        caps.grant(Ofun::Random);
    }
    if allow_js {
        caps.grant(Ofun::Bridge {
            language: "js".into(),
            target: "*".into(),
        });
    }
    if allow_python {
        caps.grant(Ofun::Bridge {
            language: "python".into(),
            target: "*".into(),
        });
    }
    for target in allow_wasm {
        caps.grant(Ofun::Bridge {
            language: "wasm".into(),
            target: target.clone(),
        });
    }
}

impl CertCapArgs {
    fn to_capability_set(&self) -> Result<ifa_sandbox::CapabilitySet> {
        let mut caps = ifa_sandbox::CapabilitySet::new();
        grant_capability_flags(
            &mut caps,
            self.allow_all,
            &self.allow_read,
            &self.allow_write,
            &self.allow_net,
            &self.allow_env,
            &self.allow_exec,
            self.allow_time,
            self.allow_crypto,
            self.allow_random,
            self.allow_js,
            self.allow_python,
            &self.allow_wasm,
        );
        for dom_name in &self.deny_odu {
            let dom = parse_odu_domain_id(dom_name)?;
            for m in 0..16u8 {
                caps.deny_odu(dom, m);
            }
        }
        Ok(caps)
    }
}

fn load_ed25519_keypair(path: &Path) -> Result<(Vec<u8>, Vec<u8>)> {
    let raw_priv = std::fs::read(path).map_err(|e| {
        color_eyre::eyre::eyre!("Failed to read Ed25519 key '{}': {}", path.display(), e)
    })?;
    let kp = ring::signature::Ed25519KeyPair::from_pkcs8(&raw_priv).map_err(|e| {
        color_eyre::eyre::eyre!("Invalid Ed25519 PKCS#8 key '{}': {}", path.display(), e)
    })?;
    use ring::signature::KeyPair;
    Ok((raw_priv, kp.public_key().as_ref().to_vec()))
}

fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn handle_cert_command(command: CertCommands) -> Result<()> {
    use ifa_sandbox::{CapabilitySet, Ofun};
    let mut crypto_caps = CapabilitySet::new();
    crypto_caps.grant(Ofun::Crypto);
    let irete = ifa_std::odu::irete::Irete::new(ifa_std::esu::Esu::new(crypto_caps));

    match command {
        CertCommands::Keygen { out_priv, out_pub } => {
            let (priv_key, pub_key) = irete
                .ed25519_generate()
                .map_err(|e| color_eyre::eyre::eyre!("Ed25519 keygen failed: {}", e))?;
            if let Some(parent) = out_priv.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            if let Some(parent) = out_pub.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out_priv, &priv_key)?;
            std::fs::write(&out_pub, &pub_key)?;
            println!(
                "🔑 Generated Ed25519 keypair (pubkey sha256:{})",
                format_hex_bytes(&sha256_bytes(&pub_key))
            );
            Ok(())
        }
        CertCommands::Mint {
            issuer_key,
            subject_pub,
            out,
            caps,
            fuel,
            ttl_secs,
            expires_at,
        } => {
            let (priv_key, issuer_pub) = load_ed25519_keypair(&issuer_key)?;
            let subject_key = std::fs::read(&subject_pub).map_err(|e| {
                color_eyre::eyre::eyre!(
                    "Failed to read subject public key '{}': {}",
                    subject_pub.display(),
                    e
                )
            })?;
            let now = now_unix_secs();
            let expiry_unix_secs = expires_at.or_else(|| ttl_secs.map(|t| now.saturating_add(t)));
            let cap_set = caps.to_capability_set()?;

            let mut cert = ifa_types::pack::AseCert {
                issuer_key: issuer_pub.clone(),
                subject_key,
                capabilities: cap_set.all().to_vec(),
                odu_grid: cap_set.odu_grid().as_bytes(),
                deny_grid: cap_set.denied_grid().as_bytes(),
                fuel_slice: fuel,
                expiry_unix_secs,
                parent_hash: None,
                signature: Vec::new(),
            };
            let payload = ifa_types::pack::ase_cert_signing_payload(&cert)
                .map_err(|e| color_eyre::eyre::eyre!(e))?;
            cert.signature = irete
                .ed25519_sign(&priv_key, &payload)
                .map_err(|e| color_eyre::eyre::eyre!("Failed to sign Àṣẹ cert: {}", e))?;

            let chain = vec![cert];
            let verify_fn =
                |pk: &[u8], payload: &[u8], sig: &[u8]| -> std::result::Result<bool, String> {
                    irete
                        .ed25519_verify(pk, payload, sig)
                        .map_err(|e| format!("Àṣẹ certificate verify error: {e}"))
                };
            ifa_types::pack::verify_ase_chain(
                &chain,
                Some(&issuer_pub),
                now,
                &sha256_bytes,
                &verify_fn,
            )
            .map_err(|e| color_eyre::eyre::eyre!(e))?;

            let json = serde_json::to_vec_pretty(&chain)?;
            std::fs::write(&out, json)?;
            println!("📜 Minted root Àṣẹ certificate: {}", out.display());
            Ok(())
        }
        CertCommands::Delegate {
            parent_chain,
            issuer_key,
            subject_pub,
            out,
            caps,
            fuel,
            ttl_secs,
            expires_at,
        } => {
            let raw_parent = std::fs::read(&parent_chain).map_err(|e| {
                color_eyre::eyre::eyre!(
                    "Failed to read parent chain '{}': {}",
                    parent_chain.display(),
                    e
                )
            })?;
            let mut chain: Vec<ifa_types::pack::AseCert> = serde_json::from_slice(&raw_parent)
                .map_err(|e| {
                    color_eyre::eyre::eyre!(
                        "Invalid parent chain JSON '{}': {}",
                        parent_chain.display(),
                        e
                    )
                })?;
            let parent = chain
                .last()
                .ok_or_else(|| color_eyre::eyre::eyre!("Parent Àṣẹ certificate chain is empty"))?;
            let (priv_key, issuer_pub) = load_ed25519_keypair(&issuer_key)?;
            let subject_key = std::fs::read(&subject_pub).map_err(|e| {
                color_eyre::eyre::eyre!(
                    "Failed to read subject public key '{}': {}",
                    subject_pub.display(),
                    e
                )
            })?;
            let now = now_unix_secs();
            let parent_payload = ifa_types::pack::ase_cert_signing_payload(parent)
                .map_err(|e| color_eyre::eyre::eyre!(e))?;
            let parent_hash = Some(sha256_bytes(&parent_payload));
            let expiry_unix_secs = expires_at
                .or_else(|| ttl_secs.map(|t| now.saturating_add(t)))
                .or(parent.expiry_unix_secs);
            let fuel_slice = fuel.or(parent.fuel_slice);
            let cap_set = caps.to_capability_set()?;
            let mut deny_grid = cap_set.denied_grid().as_bytes();
            for (b, p) in deny_grid.iter_mut().zip(parent.deny_grid.iter()) {
                *b |= *p;
            }

            let mut child = ifa_types::pack::AseCert {
                issuer_key: issuer_pub,
                subject_key,
                capabilities: cap_set.all().to_vec(),
                odu_grid: cap_set.odu_grid().as_bytes(),
                deny_grid,
                fuel_slice,
                expiry_unix_secs,
                parent_hash,
                signature: Vec::new(),
            };
            let payload = ifa_types::pack::ase_cert_signing_payload(&child)
                .map_err(|e| color_eyre::eyre::eyre!(e))?;
            child.signature = irete
                .ed25519_sign(&priv_key, &payload)
                .map_err(|e| color_eyre::eyre::eyre!("Failed to sign child Àṣẹ cert: {}", e))?;

            chain.push(child);
            let verify_fn =
                |pk: &[u8], payload: &[u8], sig: &[u8]| -> std::result::Result<bool, String> {
                    irete
                        .ed25519_verify(pk, payload, sig)
                        .map_err(|e| format!("Àṣẹ certificate verify error: {e}"))
                };
            ifa_types::pack::verify_ase_chain(&chain, None, now, &sha256_bytes, &verify_fn)
                .map_err(|e| color_eyre::eyre::eyre!(e))?;

            let json = serde_json::to_vec_pretty(&chain)?;
            std::fs::write(&out, json)?;
            println!(
                "📜 Delegated Àṣẹ certificate (depth {}): {}",
                chain.len(),
                out.display()
            );
            Ok(())
        }
        CertCommands::Verify { file, trust_key } => {
            let trusted_pk = if let Some(ref path) = trust_key {
                Some(std::fs::read(path).map_err(|e| {
                    color_eyre::eyre::eyre!(
                        "Failed to read trusted key '{}': {}",
                        path.display(),
                        e
                    )
                })?)
            } else {
                resolve_env_pack_trust_key()?
            };
            let raw = std::fs::read(&file)?;
            let chain: Vec<ifa_types::pack::AseCert> = serde_json::from_slice(&raw)?;
            let verify_fn =
                |pk: &[u8], payload: &[u8], sig: &[u8]| -> std::result::Result<bool, String> {
                    irete
                        .ed25519_verify(pk, payload, sig)
                        .map_err(|e| format!("Àṣẹ certificate verify error: {e}"))
                };
            ifa_types::pack::verify_ase_chain(
                &chain,
                trusted_pk.as_deref(),
                now_unix_secs(),
                &sha256_bytes,
                &verify_fn,
            )
            .map_err(|e| color_eyre::eyre::eyre!(e))?;

            let root = &chain[0];
            let leaf = chain.last().unwrap();
            if trusted_pk.is_some() {
                println!(
                    "📜 Àṣẹ chain VERIFIED (pinned root): {} cert(s)",
                    chain.len()
                );
            } else {
                println!(
                    "⚠️  Àṣẹ chain UNPINNED (self-consistent only, no --trust-key / IFA_PACK_TRUST_KEY): {} cert(s)",
                    chain.len()
                );
            }
            println!(
                "   Root issuer : sha256:{}",
                format_hex_bytes(&sha256_bytes(&root.issuer_key))
            );
            println!(
                "   Leaf subject: sha256:{}",
                format_hex_bytes(&sha256_bytes(&leaf.subject_key))
            );
            println!("   Fuel slice  : {:?}", leaf.fuel_slice);
            println!("   Expires at  : {:?}", leaf.expiry_unix_secs);
            Ok(())
        }
    }
}

fn run_babalawo(
    program: &Program,
    filepath: &std::path::Path,
) -> Option<ifa_babalawo::LintContext> {
    run_babalawo_with_target(
        program,
        filepath,
        None,
        ifa_babalawo::Severity::Warning,
        ifa_types::target::Target::Native,
    )
}

/// Run Babalawo, optionally adding declared-versus-used capability findings and target constraints.
#[allow(dead_code)]
fn run_babalawo_with(
    program: &Program,
    filepath: &std::path::Path,
    declared: Option<&ifa_types::capability::CapabilitySet>,
    capability_severity: ifa_babalawo::Severity,
) -> Option<ifa_babalawo::LintContext> {
    run_babalawo_with_target(
        program,
        filepath,
        declared,
        capability_severity,
        ifa_types::target::Target::Native,
    )
}

fn analyze_imported_modules(
    imports: &std::collections::HashSet<String>,
    resolver: &ifa_vm::module_resolver::ModuleResolver,
    declared: Option<&ifa_types::capability::CapabilitySet>,
    capability_severity: ifa_babalawo::Severity,
    config: &ifa_babalawo::BabalawoConfig,
    visited: &mut std::collections::HashSet<std::path::PathBuf>,
) -> bool {
    let mut ok = true;
    for imp in imports {
        if ifa_vm::module_resolver::ModuleResolver::is_std(imp) {
            continue;
        }
        let Ok(resolved) = resolver.resolve(imp) else {
            continue;
        };
        if resolved.is_binary {
            continue;
        }
        let canonical = resolved
            .path
            .canonicalize()
            .unwrap_or_else(|_| resolved.path.clone());
        if !visited.insert(canonical) {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(&resolved.path) else {
            continue;
        };
        let sub_name = resolved.path.display().to_string();
        let sub_prog = match parse(&src) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("❌ Parse error in imported module {}: {}", sub_name, e);
                ok = false;
                continue;
            }
        };
        let (mut sub_baba, sub_ctx) =
            ifa_babalawo::analyze_program(&sub_prog, &sub_name, config.clone());
        if let Some(declared) = declared {
            let sub_dir = resolved
                .path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| std::path::Path::new("."));
            let reqs = ifa_babalawo::infer_requirements_in(&sub_prog, sub_dir);
            ifa_babalawo::report_undeclared(
                &mut sub_baba,
                &reqs,
                declared,
                &sub_name,
                capability_severity,
            );
        }
        if sub_baba.error_count() > 0 || sub_baba.warning_count() > 0 {
            eprintln!("{}", sub_baba.format());
        }
        if sub_baba.error_count() > 0 {
            eprintln!(
                "❌ Babalawo rejected {}: {} error(s) found. Ìdájọ́ (Judgment) invoked. Àṣẹ!",
                sub_name,
                sub_baba.error_count()
            );
            ok = false;
        }
        let sub_resolver = ifa_vm::module_resolver::ModuleResolver::from_entry_file(&resolved.path);
        if !analyze_imported_modules(
            &sub_ctx.imports,
            &sub_resolver,
            declared,
            capability_severity,
            config,
            visited,
        ) {
            ok = false;
        }
    }
    ok
}

fn run_babalawo_with_target(
    program: &Program,
    filepath: &std::path::Path,
    declared: Option<&ifa_types::capability::CapabilitySet>,
    capability_severity: ifa_babalawo::Severity,
    target: ifa_types::target::Target,
) -> Option<ifa_babalawo::LintContext> {
    let filename = filepath.display().to_string();
    let config = ifa_babalawo::BabalawoConfig {
        target,
        include_wisdom: true,
        taboos: Vec::new(),
    };
    let (mut baba, ctx) = ifa_babalawo::analyze_program(program, &filename, config.clone());

    if let Some(declared) = declared {
        let base_dir = filepath
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        let requirements = ifa_babalawo::infer_requirements_in(program, base_dir);
        ifa_babalawo::report_undeclared(
            &mut baba,
            &requirements,
            declared,
            &filename,
            capability_severity,
        );
    }

    if baba.error_count() > 0 || baba.warning_count() > 0 {
        eprintln!("{}", baba.format());
    }
    if baba.error_count() > 0 {
        eprintln!(
            "❌ Babalawo rejected {}: {} error(s) found. Ìdájọ́ (Judgment) invoked. Àṣẹ!",
            filename,
            baba.error_count()
        );
        return None;
    }

    let mut visited = std::collections::HashSet::new();
    visited.insert(
        filepath
            .canonicalize()
            .unwrap_or_else(|_| filepath.to_path_buf()),
    );
    let resolver = ifa_vm::module_resolver::ModuleResolver::from_entry_file(filepath);
    if !analyze_imported_modules(
        &ctx.imports,
        &resolver,
        declared,
        capability_severity,
        &config,
        &mut visited,
    ) {
        return None;
    }

    Some(ctx)
}

/// Walk up from `file` looking for `ifa.toml` (or legacy `Iwe.toml`).
///
/// A malformed manifest is an error, not a silent "nothing declared": quietly
/// disabling the capability check would be fail-open.
fn find_manifest(filepath: &std::path::Path) -> Result<Option<oja::IfaManifest>> {
    let mut dir = match filepath.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => std::path::Path::new("."),
    };

    loop {
        for name in ["ifa.toml", "Iwe.toml"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                let text = std::fs::read_to_string(&candidate)
                    .wrap_err_with(|| format!("Failed to read {}", candidate.display()))?;
                let manifest = toml::from_str(&text)
                    .wrap_err_with(|| format!("Failed to parse {}", candidate.display()))?;
                return Ok(Some(manifest));
            }
        }
        dir = match dir.parent() {
            Some(parent) => parent,
            None => return Ok(None),
        };
    }
}

/// The authority declared by the nearest manifest, plus the runtime defaults.
pub(crate) fn declared_capabilities(
    filepath: &std::path::Path,
) -> Result<Option<ifa_types::capability::CapabilitySet>> {
    let Some(manifest) = find_manifest(filepath)? else {
        return Ok(None);
    };
    let Some(ref declared) = manifest.capabilities else {
        return Ok(None);
    };

    let mut caps = declared.to_capability_set();
    // `ifa run` grants stdio unconditionally, so it can never be the reason a
    // program is refused. Treating it as declared keeps the diagnostic about
    // authority the runtime would actually deny.
    caps.grant(ifa_types::capability::Ofun::Stdio);
    Ok(Some(caps))
}

/// Capabilities for commands without `--allow-*` flags (`test`, `repl`, `oja run`):
/// uses `[capabilities]` from the nearest `ifa.toml` (with `Stdio`), or `Stdio`-only.
pub(crate) fn manifest_or_stdio_caps(
    filepath: &std::path::Path,
) -> Result<ifa_types::capability::CapabilitySet> {
    if let Some(caps) = declared_capabilities(filepath)? {
        return Ok(caps);
    }
    let mut caps = ifa_types::capability::CapabilitySet::new();
    caps.grant(ifa_types::capability::Ofun::Stdio);
    Ok(caps)
}

fn cli_args_value(args: Vec<String>) -> IfaValue {
    IfaValue::list(args.into_iter().map(IfaValue::str).collect())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct WitnessFile {
    bytecode_format_version: u16,
    bytecode_hash: u64,
    #[serde(default)]
    cert_chain_hash: Option<[u8; 32]>,
    chain_head: [u8; 32],
    events_bincode: Vec<u8>,
    #[serde(default)]
    algorithm: Option<String>,
    #[serde(default)]
    public_key: Option<Vec<u8>>,
    #[serde(default)]
    signature: Option<Vec<u8>>,
}

fn witness_signing_payload(
    bytecode_format_version: u16,
    bytecode_hash: u64,
    chain_head: &[u8; 32],
) -> Vec<u8> {
    let mut msg = Vec::with_capacity(2 + 8 + 32);
    msg.extend_from_slice(&bytecode_format_version.to_le_bytes());
    msg.extend_from_slice(&bytecode_hash.to_le_bytes());
    msg.extend_from_slice(chain_head);
    msg
}

fn load_verified_witness(
    bytecode: &ifa_vm::Bytecode,
    replay_path: &Path,
    verify_key: Option<&Path>,
) -> Result<(ifa_vm::witness::WitnessLog, [u8; 32])> {
    let raw = std::fs::read_to_string(replay_path).map_err(|e| {
        color_eyre::eyre::eyre!(
            "Failed to read witness file '{}': {}",
            replay_path.display(),
            e
        )
    })?;
    let wf: WitnessFile = serde_json::from_str(&raw).map_err(|e| {
        color_eyre::eyre::eyre!("Invalid witness file '{}': {}", replay_path.display(), e)
    })?;
    if wf.bytecode_format_version != ifa_bytecode::format::VERSION {
        return Err(color_eyre::eyre::eyre!(
            "Witness bytecode format version mismatch: expected v{}, got v{}",
            ifa_bytecode::format::VERSION,
            wf.bytecode_format_version
        ));
    }
    let actual_hash = bytecode.hash();
    if wf.bytecode_hash != actual_hash {
        return Err(color_eyre::eyre::eyre!(
            "Witness bytecode hash mismatch: expected {:#x}, got {:#x}",
            wf.bytecode_hash,
            actual_hash
        ));
    }
    if let Some(verify_path) = verify_key {
        let trusted_pub = std::fs::read(verify_path).map_err(|e| {
            color_eyre::eyre::eyre!(
                "Failed to read trusted public key '{}': {}",
                verify_path.display(),
                e
            )
        })?;
        let sig = wf.signature.as_ref().ok_or_else(|| {
            color_eyre::eyre::eyre!(
                "Witness '{}' is unsigned, but --verify-key was provided",
                replay_path.display()
            )
        })?;
        if let Some(ref alg) = wf.algorithm
            && alg != "ed25519"
        {
            return Err(color_eyre::eyre::eyre!(
                "Unsupported witness signature algorithm '{}'",
                alg
            ));
        }
        let mut crypto_caps = ifa_sandbox::CapabilitySet::new();
        crypto_caps.grant(ifa_sandbox::Ofun::Crypto);
        let irete = ifa_std::odu::irete::Irete::new(ifa_std::esu::Esu::new(crypto_caps));
        let payload =
            witness_signing_payload(wf.bytecode_format_version, wf.bytecode_hash, &wf.chain_head);
        let ok = irete
            .ed25519_verify(&trusted_pub, &payload, sig)
            .map_err(|e| color_eyre::eyre::eyre!("Witness signature check error: {}", e))?;
        if !ok {
            return Err(color_eyre::eyre::eyre!(
                "Witness Ed25519 signature verification failed against '{}'",
                verify_path.display()
            ));
        }
    } else if let (Some(pub_key), Some(sig)) = (&wf.public_key, &wf.signature) {
        let mut crypto_caps = ifa_sandbox::CapabilitySet::new();
        crypto_caps.grant(ifa_sandbox::Ofun::Crypto);
        let irete = ifa_std::odu::irete::Irete::new(ifa_std::esu::Esu::new(crypto_caps));
        let payload =
            witness_signing_payload(wf.bytecode_format_version, wf.bytecode_hash, &wf.chain_head);
        let ok = irete
            .ed25519_verify(pub_key, &payload, sig)
            .map_err(|e| color_eyre::eyre::eyre!("Witness signature check error: {}", e))?;
        if !ok {
            return Err(color_eyre::eyre::eyre!(
                "Witness Ed25519 signature verification failed for '{}'",
                replay_path.display()
            ));
        }
    }
    let events = ifa_vm::witness::WitnessLog::decode_events(&wf.events_bincode)
        .map_err(|e| color_eyre::eyre::eyre!("Invalid witness event payload: {}", e))?;
    let log = ifa_vm::witness::WitnessLog::replay_with_authority(
        wf.bytecode_hash,
        wf.cert_chain_hash,
        events,
    );
    Ok((log, wf.chain_head))
}

fn persist_witness_file(
    log: &ifa_vm::witness::WitnessLog,
    witness_path: &Path,
    sign_witness: bool,
    sign_key: Option<&Path>,
) -> Result<()> {
    let (public_key, signature) = if let Some(key_path) = sign_key {
        let priv_key = std::fs::read(key_path).map_err(|e| {
            color_eyre::eyre::eyre!("Failed to read signing key '{}': {}", key_path.display(), e)
        })?;
        let mut crypto_caps = ifa_sandbox::CapabilitySet::new();
        crypto_caps.grant(ifa_sandbox::Ofun::Crypto);
        let irete = ifa_std::odu::irete::Irete::new(ifa_std::esu::Esu::new(crypto_caps));
        let payload = witness_signing_payload(
            ifa_bytecode::format::VERSION,
            log.bytecode_hash,
            &log.chain_head,
        );
        let sig = irete
            .ed25519_sign(&priv_key, &payload)
            .map_err(|e| color_eyre::eyre::eyre!("Witness signing failed: {}", e))?;
        (None, Some(sig))
    } else if sign_witness {
        let mut crypto_caps = ifa_sandbox::CapabilitySet::new();
        crypto_caps.grant(ifa_sandbox::Ofun::Crypto);
        let irete = ifa_std::odu::irete::Irete::new(ifa_std::esu::Esu::new(crypto_caps));
        let (priv_key, pub_key) = irete
            .ed25519_generate()
            .map_err(|e| color_eyre::eyre::eyre!("Witness keygen failed: {}", e))?;
        let payload = witness_signing_payload(
            ifa_bytecode::format::VERSION,
            log.bytecode_hash,
            &log.chain_head,
        );
        let sig = irete
            .ed25519_sign(&priv_key, &payload)
            .map_err(|e| color_eyre::eyre::eyre!("Witness signing failed: {}", e))?;
        (Some(pub_key), Some(sig))
    } else {
        (None, None)
    };

    let events_bincode = log
        .encode_events()
        .map_err(|e| color_eyre::eyre::eyre!("Failed to encode witness events: {}", e))?;
    let algorithm = if signature.is_some() {
        Some("ed25519".to_string())
    } else {
        None
    };
    let wf = WitnessFile {
        bytecode_format_version: ifa_bytecode::format::VERSION,
        bytecode_hash: log.bytecode_hash,
        cert_chain_hash: log.cert_chain_hash,
        chain_head: log.chain_head,
        events_bincode,
        algorithm,
        public_key,
        signature,
    };
    let json = serde_json::to_string_pretty(&wf)?;
    std::fs::write(witness_path, json).map_err(|e| {
        color_eyre::eyre::eyre!(
            "Failed to write witness file '{}': {}",
            witness_path.display(),
            e
        )
    })?;
    Ok(())
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn execute_vm_with_options(
    bytecode: &ifa_vm::Bytecode,
    entry_file: Option<&std::path::Path>,
    caps: ifa_sandbox::CapabilitySet,
    args: Vec<String>,
    fuel: Option<u64>,
    quantum: Option<usize>,
    witness: Option<&std::path::Path>,
    sign_witness: bool,
    sign_key: Option<&std::path::Path>,
    replay: Option<&std::path::Path>,
    verify_key: Option<&std::path::Path>,
) -> Result<std::result::Result<Option<String>, (Option<i32>, String)>> {
    execute_vm_with_options_authority(
        bytecode,
        entry_file,
        caps,
        args,
        fuel,
        quantum,
        witness,
        sign_witness,
        sign_key,
        replay,
        verify_key,
        None,
    )
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn execute_vm_with_options_authority(
    bytecode: &ifa_vm::Bytecode,
    entry_file: Option<&std::path::Path>,
    caps: ifa_sandbox::CapabilitySet,
    args: Vec<String>,
    fuel: Option<u64>,
    quantum: Option<usize>,
    witness: Option<&std::path::Path>,
    sign_witness: bool,
    sign_key: Option<&std::path::Path>,
    replay: Option<&std::path::Path>,
    verify_key: Option<&std::path::Path>,
    cert_chain_hash: Option<[u8; 32]>,
) -> Result<std::result::Result<Option<String>, (Option<i32>, String)>> {
    let mut vm = match entry_file {
        Some(path) => ifa_vm::IfaVM::with_file(path),
        None => ifa_vm::IfaVM::new(),
    };
    if let Some(f) = fuel {
        vm.set_fuel(f);
    }
    if let Some(q) = quantum {
        vm = vm.with_task_quantum(q);
    }

    let expected_replay_head = if let Some(replay_path) = replay {
        let (log, head) = load_verified_witness(bytecode, replay_path, verify_key)?;
        vm = vm.with_witness_replay(log);
        Some(head)
    } else {
        let mut registry = ifa_std::vm_registry::StdRegistry::new();
        registry.set_capabilities(caps);
        registry.set_args(args.clone());
        vm = vm.with_registry(Box::new(registry));
        if witness.is_some() {
            vm = vm.with_witness_record_with_authority(bytecode, cert_chain_hash);
        }
        None
    };

    vm.set_global("sys.args", cli_args_value(args));
    let exec_outcome: std::result::Result<Option<String>, (Option<i32>, String)> =
        match vm.execute_to_completion(bytecode) {
            Ok(v) => {
                if let Some(expected_head) = expected_replay_head {
                    let verified = vm
                        .witness_log()
                        .map(|log| log.verify_head(&expected_head))
                        .unwrap_or(false);
                    if !verified {
                        Err((
                            None,
                            "Witness replay verification failed: chain_head mismatch".into(),
                        ))
                    } else if !matches!(v, ifa_types::IfaValue::Null) {
                        Ok(Some(v.to_string()))
                    } else {
                        Ok(None)
                    }
                } else if !matches!(v, ifa_types::IfaValue::Null) {
                    Ok(Some(v.to_string()))
                } else {
                    Ok(None)
                }
            }
            Err(ifa_types::IfaError::Exit(code)) => Err((Some(code), String::new())),
            Err(e) => {
                let bt = vm.format_backtrace(bytecode);
                if bt.is_empty() {
                    Err((None, e.to_string()))
                } else {
                    Err((None, format!("{e}\nBacktrace:\n{bt}")))
                }
            }
        };

    if let Some(witness_path) = witness
        && let Some(log) = vm.witness_log()
    {
        persist_witness_file(log, witness_path, sign_witness, sign_key)?;
    }

    Ok(exec_outcome)
}

fn main() -> Result<()> {
    // The parser, the Babalawo analyzer and the compiler are all recursive
    // descent. A call expression in value position (`ayanmo x = f(1);`,
    // `pada a.get();`) nests every precedence level per argument, which blows
    // the ~1 MiB main-thread stack Windows gives a process. Run the CLI on a
    // worker thread with a stack sized for the deepest legitimate tree.
    //
    // `IFA_STACK_SIZE` overrides it for unusual inputs; 64 MiB is virtual
    // address space, not resident memory.
    let stack_size = std::env::var("IFA_STACK_SIZE")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(64 * 1024 * 1024);

    let worker = std::thread::Builder::new()
        .name("ifa-cli".to_string())
        .stack_size(stack_size)
        .spawn(run_cli)
        .expect("failed to spawn the CLI worker thread");

    match worker.join() {
        Ok(result) => result,
        // A panic on the worker must still exit non-zero, but the panic
        // message was already printed by the default hook.
        Err(_) => std::process::exit(101),
    }
}

#[cfg(has_wasm_guest)]
#[allow(clippy::too_many_arguments)]
fn execute_wasm_omnibox(
    bytecode: &ifa_vm::Bytecode,
    caps: ifa_sandbox::CapabilitySet,
    fuel: u64,
    quantum: u64,
    witness: Option<&Path>,
    replay: Option<&Path>,
    sign_witness: bool,
    sign_key: Option<&Path>,
    verify_key: Option<&Path>,
) -> Result<Option<String>> {
    use ifa_vm::native::{OduRegistry, VmContext};
    use std::sync::{Arc, Mutex};

    #[derive(serde::Deserialize)]
    struct WasmGuestRunResult {
        ok: Option<String>,
        error: Option<String>,
        #[allow(dead_code)]
        witness_head: Option<String>,
    }

    const GUEST_WASM: &[u8] = include_bytes!(env!("IFA_WASM_GUEST_WASM"));

    let (initial_log, expected_replay_head) = if let Some(replay_path) = replay {
        let (log, head) = load_verified_witness(bytecode, replay_path, verify_key)?;
        (Some(log), Some(head))
    } else if witness.is_some() {
        (
            Some(ifa_vm::witness::WitnessLog::record(bytecode.hash())),
            None,
        )
    } else {
        (None, None)
    };
    let witness_state = Arc::new(Mutex::new(initial_log));

    let mut config = ifa_sandbox::SandboxConfig::new(ifa_sandbox::SecurityProfile::Standard);
    config.capabilities = caps.clone();

    let omnibox = ifa_sandbox::OmniBox::new(config)
        .map_err(|e| color_eyre::eyre::eyre!("Failed to initialize OmniBox: {e}"))?;
    let module = omnibox
        .compile_module(GUEST_WASM)
        .map_err(|e| color_eyre::eyre::eyre!("Failed to compile headless VM guest: {e}"))?;

    let mut registry = ifa_std::vm_registry::StdRegistry::new();
    registry.set_capabilities(caps);
    let registry = Arc::new(registry);
    struct SendSyncHostVm(Mutex<ifa_vm::IfaVM>);
    // SAFETY: `host_vm` is confined behind `Mutex` and only accessed during synchronous
    // `run_crossroads_module` host callbacks.
    unsafe impl Send for SendSyncHostVm {}
    unsafe impl Sync for SendSyncHostVm {}

    let host_vm = Arc::new(SendSyncHostVm(Mutex::new(ifa_vm::IfaVM::new())));
    let bc_arc = Arc::new(bytecode.clone());
    let witness_handler_state = Arc::clone(&witness_state);

    let handler: ifa_sandbox::CrossroadsHandler = Arc::new(move |domain_id, method, args_bytes| {
        if method == "__check_effect__" {
            let res: std::result::Result<(), String> = if expected_replay_head.is_some() {
                Ok(())
            } else {
                registry
                    .check_effect(domain_id as u8)
                    .map_err(|e| e.to_string())
            };
            return bincode::serialize(&res).map_err(|e| e.to_string());
        }
        if method == "__register_taboo__" {
            if let Some(&target_domain) = args_bytes.first() {
                registry.register_taboo(domain_id as u8, target_domain);
            }
            let res: std::result::Result<(), String> = Ok(());
            return bincode::serialize(&res).map_err(|e| e.to_string());
        }

        let (tick_u64, args): (u64, Vec<ifa_types::IfaValue>) =
            bincode::deserialize(args_bytes).map_err(|e| format!("Bad crossroads args: {e}"))?;
        let tick = tick_u64 as usize;

        if expected_replay_head.is_some() {
            let mut w_guard = witness_handler_state
                .lock()
                .map_err(|_| "Witness lock poisoned".to_string())?;
            if let Some(ref mut log) = *w_guard {
                let call_res = match log.next_replay_event(tick, domain_id as u8, method, &args) {
                    Ok(ifa_types::IfaValue::Result(ref payload)) => match &**payload {
                        ifa_types::value_union::ResultPayload::Ibi(ifa_types::IfaValue::Str(s))
                            if s.starts_with("__ERR__:") =>
                        {
                            Err(s.trim_start_matches("__ERR__:").to_string())
                        }
                        _ => Ok(ifa_types::IfaValue::Result(payload.clone())),
                    },
                    Ok(v) => Ok(v),
                    Err(e) => Err(e.to_string()),
                };
                return bincode::serialize(&call_res).map_err(|e| e.to_string());
            }
        }

        let args_for_witness = if witness_handler_state
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|l| l.mode))
            == Some(ifa_vm::witness::WitnessMode::Record)
        {
            Some(args.clone())
        } else {
            None
        };

        let mut vm_guard = host_vm
            .0
            .lock()
            .map_err(|_| "Host VM lock poisoned".to_string())?;
        let mut ctx = VmContext {
            vm: &mut vm_guard,
            bytecode: &bc_arc,
        };
        let call_res: std::result::Result<ifa_types::IfaValue, String> = registry
            .call(domain_id as u8, method, args, &mut ctx)
            .map_err(|e| e.to_string());

        if let Some(recorded_args) = args_for_witness {
            let mut w_guard = witness_handler_state
                .lock()
                .map_err(|_| "Witness lock poisoned".to_string())?;
            if let Some(ref mut log) = *w_guard {
                match &call_res {
                    Ok(val) => {
                        log.record_event(tick, domain_id as u8, method, &recorded_args, val)
                            .map_err(|e| e.to_string())?;
                    }
                    Err(err_msg) => {
                        let err_val = ifa_types::IfaValue::ibi(ifa_types::IfaValue::str(format!(
                            "__ERR__:{err_msg}"
                        )));
                        log.record_event(tick, domain_id as u8, method, &recorded_args, &err_val)
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
        }

        bincode::serialize(&call_res).map_err(|e| e.to_string())
    });

    let bc_bytes = bincode::serialize(bytecode)
        .map_err(|e| color_eyre::eyre::eyre!("Failed to serialize bytecode for OmniBox: {e}"))?;
    let out_bytes = omnibox
        .run_crossroads_module(&module, &bc_bytes, fuel, quantum, handler)
        .map_err(|e| color_eyre::eyre::eyre!("OmniBox execution failed: {e}"))?;
    let res: WasmGuestRunResult = serde_json::from_slice(&out_bytes)
        .map_err(|e| color_eyre::eyre::eyre!("Invalid OmniBox guest output: {e}"))?;

    let w_guard = witness_state
        .lock()
        .map_err(|_| color_eyre::eyre::eyre!("Witness lock poisoned"))?;
    if let (Some(expected_head), Some(log)) = (expected_replay_head, w_guard.as_ref())
        && !log.verify_head(&expected_head)
    {
        return Err(color_eyre::eyre::eyre!(
            "OmniBox witness replay verification failed: chain_head mismatch"
        ));
    }
    if let (Some(witness_path), Some(log)) = (witness, w_guard.as_ref()) {
        persist_witness_file(log, witness_path, sign_witness, sign_key)?;
    }

    if let Some(err) = res.error {
        return Err(color_eyre::eyre::eyre!("WASM VM error: {err}"));
    }
    Ok(res.ok)
}

#[cfg(not(has_wasm_guest))]
#[allow(clippy::too_many_arguments)]
fn execute_wasm_omnibox(
    _bytecode: &ifa_vm::Bytecode,
    _caps: ifa_sandbox::CapabilitySet,
    _fuel: u64,
    _quantum: u64,
    _witness: Option<&Path>,
    _replay: Option<&Path>,
    _sign_witness: bool,
    _sign_key: Option<&Path>,
    _verify_key: Option<&Path>,
) -> Result<Option<String>> {
    Err(color_eyre::eyre::eyre!(
        "WASM sandbox (`--sandbox wasm`) requires the headless guest artifact `ifa_wasm_guest.wasm` \
         (install `wasm32-unknown-unknown` via `rustup target add wasm32-unknown-unknown` and build \
         `ifa-wasm-guest --release`). Refusing to run untrusted code on the host VM."
    ))
}

fn is_known_subcommand(arg: &str) -> bool {
    if arg == "help" {
        return true;
    }
    let cmd = Cli::command();
    cmd.get_subcommands()
        .any(|sub| sub.get_name() == arg || sub.get_all_aliases().any(|alias| alias == arg))
}

use ifa_types::pack::{
    PACK_MAGIC, PackManifest, denied_cell_count, format_hex_bytes, pack_signing_payload,
    read_pack_manifest_from_path as read_pack_manifest_raw,
};

fn read_pack_manifest_from_path(exe_path: &Path) -> Result<Option<PackManifest>> {
    read_pack_manifest_raw(exe_path).map_err(|e| color_eyre::eyre::eyre!("{e}"))
}

fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    use ring::digest::{Context, SHA256};
    let mut ctx = Context::new(&SHA256);
    ctx.update(data);
    let digest = ctx.finish();
    let mut out = [0u8; 32];
    out.copy_from_slice(digest.as_ref());
    out
}

fn resolve_env_pack_trust_key() -> Result<Option<Vec<u8>>> {
    let Some(path) = std::env::var_os("IFA_PACK_TRUST_KEY") else {
        return Ok(None);
    };
    if path.is_empty() {
        return Ok(None);
    }
    let path = PathBuf::from(path);
    let pk = std::fs::read(&path).map_err(|e| {
        color_eyre::eyre::eyre!(
            "Failed to read IFA_PACK_TRUST_KEY '{}': {}",
            path.display(),
            e
        )
    })?;
    Ok(Some(pk))
}

fn verify_ed25519_manifest(manifest: &PackManifest, pk: &[u8], sig: &[u8]) -> Result<()> {
    let alg = manifest.algorithm.as_deref().unwrap_or("ed25519");
    if alg != "ed25519" {
        return Err(color_eyre::eyre::eyre!(
            "IFAPACK unsupported signature algorithm '{}'",
            alg
        ));
    }
    let payload = pack_signing_payload(manifest).map_err(|e| color_eyre::eyre::eyre!("{e}"))?;
    let mut crypto_caps = ifa_sandbox::CapabilitySet::new();
    crypto_caps.grant(ifa_sandbox::Ofun::Crypto);
    let irete = ifa_std::odu::irete::Irete::new(ifa_std::esu::Esu::new(crypto_caps));
    let ok = irete
        .ed25519_verify(pk, &payload, sig)
        .map_err(|e| color_eyre::eyre::eyre!("IFAPACK signature verify error: {}", e))?;
    if !ok {
        return Err(color_eyre::eyre::eyre!(
            "IFAPACK signature verification failed: manifest was tampered with"
        ));
    }
    Ok(())
}

fn verify_pack_manifest(manifest: &PackManifest, trust_key: Option<&[u8]>) -> Result<()> {
    if !manifest.cert_chain.is_empty() {
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut crypto_caps = ifa_sandbox::CapabilitySet::new();
        crypto_caps.grant(ifa_sandbox::Ofun::Crypto);
        let irete = ifa_std::odu::irete::Irete::new(ifa_std::esu::Esu::new(crypto_caps));
        let verify_fn =
            |pk: &[u8], payload: &[u8], sig: &[u8]| -> std::result::Result<bool, String> {
                irete
                    .ed25519_verify(pk, payload, sig)
                    .map_err(|e| format!("Àṣẹ certificate verify error: {e}"))
            };
        ifa_types::pack::verify_ase_chain(
            &manifest.cert_chain,
            trust_key,
            now_unix,
            &sha256_bytes,
            &verify_fn,
        )
        .map_err(|e| color_eyre::eyre::eyre!(e))?;
        let leaf = manifest.cert_chain.last().unwrap();
        ifa_types::pack::verify_manifest_against_leaf_cert(manifest, leaf)
            .map_err(|e| color_eyre::eyre::eyre!(e))?;
        let sig = manifest.signature.as_ref().ok_or_else(|| {
            color_eyre::eyre::eyre!(
                "IFAPACK bundle with Àṣẹ cert_chain must be signed by leaf subject_key"
            )
        })?;
        return verify_ed25519_manifest(manifest, &leaf.subject_key, sig);
    }

    if let Some(trusted_pk) = trust_key {
        let sig = manifest.signature.as_ref().ok_or_else(|| {
            color_eyre::eyre::eyre!(
                "IFAPACK bundle is unsigned; trust policy requires an Ed25519 signature"
            )
        })?;
        if let Some(ref embedded_pk) = manifest.public_key
            && embedded_pk.as_slice() != trusted_pk
        {
            return Err(color_eyre::eyre::eyre!(
                "IFAPACK signature verification failed: manifest public_key does not match trusted key"
            ));
        }
        return verify_ed25519_manifest(manifest, trusted_pk, sig);
    }

    if let Some(ref sig) = manifest.signature {
        let pk = manifest.public_key.as_ref().ok_or_else(|| {
            color_eyre::eyre::eyre!("IFAPACK manifest has signature without public_key")
        })?;
        verify_ed25519_manifest(manifest, pk, sig)?;
    }
    Ok(())
}

fn check_aot_expr(expr: &ifa_types::ast::Expression) -> Result<()> {
    use ifa_types::ast::ExprKind;
    use ifa_types::domain::OduDomain;
    match &expr.kind {
        ExprKind::OduCall(call)
            if call.domain == OduDomain::Osa
                && matches!(
                    call.method.as_str(),
                    "egbe"
                        | "ẹgbẹ"
                        | "spawn_actor"
                        | "ran"
                        | "send"
                        | "oju_ona"
                        | "fi_sinu"
                        | "gba_lati"
                ) =>
        {
            return Err(color_eyre::eyre::eyre!(
                "'ifa build' does not support Osa actor/channel primitives ('Osa.{}'); use 'ifa pack' instead.",
                call.method
            ));
        }
        ExprKind::OduCall(call) => {
            for a in &call.args {
                check_aot_expr(a)?;
            }
        }
        ExprKind::Call { args, .. } => {
            for a in args {
                check_aot_expr(a)?;
            }
        }
        ExprKind::BinaryOp { left, right, .. } => {
            check_aot_expr(left)?;
            check_aot_expr(right)?;
        }
        ExprKind::UnaryOp { expr, .. } => check_aot_expr(expr)?,
        ExprKind::List(items) | ExprKind::Set(items) => {
            for item in items {
                check_aot_expr(item)?;
            }
        }
        ExprKind::Map(pairs) => {
            for (k, v) in pairs {
                check_aot_expr(k)?;
                check_aot_expr(v)?;
            }
        }
        ExprKind::Index { object, index, .. } => {
            check_aot_expr(object)?;
            check_aot_expr(index)?;
        }
        ExprKind::Lambda { body, .. } => check_aot_stmts(body, false)?,
        ExprKind::Await(inner) | ExprKind::MoveExpr(inner) | ExprKind::Iso(inner) => {
            check_aot_expr(inner)?;
        }
        _ => {}
    }
    Ok(())
}

fn check_aot_stmts(stmts: &[ifa_types::ast::Statement], in_try: bool) -> Result<()> {
    use ifa_types::ast::Statement;
    for stmt in stmts {
        match stmt {
            Statement::Taboo { .. } => {
                return Err(color_eyre::eyre::eyre!(
                    "'ifa build' does not enforce 'taboo:' directives; use 'ifa pack' instead."
                ));
            }
            Statement::Defer { .. } if in_try => {
                return Err(color_eyre::eyre::eyre!(
                    "'ifa build' does not support 'defer' inside 'gbiyanju' blocks; use 'ifa pack' instead."
                ));
            }
            Statement::Defer { body, .. } | Statement::Ailewu { body, .. } => {
                check_aot_stmts(body, in_try)?
            }
            Statement::Ebo {
                body: Some(body), ..
            } => check_aot_stmts(body, in_try)?,
            Statement::VarDecl { value, .. }
            | Statement::Const { value, .. }
            | Statement::Assignment { value, .. } => check_aot_expr(value)?,
            Statement::Expr { expr, .. } => check_aot_expr(expr)?,
            Statement::Return { value: Some(v), .. } => check_aot_expr(v)?,
            Statement::If {
                condition,
                then_body,
                else_body,
                ..
            } => {
                check_aot_expr(condition)?;
                check_aot_stmts(then_body, in_try)?;
                if let Some(eb) = else_body {
                    check_aot_stmts(eb, in_try)?;
                }
            }
            Statement::While {
                condition, body, ..
            } => {
                check_aot_expr(condition)?;
                check_aot_stmts(body, in_try)?;
            }
            Statement::For { iterable, body, .. } => {
                check_aot_expr(iterable)?;
                check_aot_stmts(body, in_try)?;
            }
            Statement::EseDef { body, .. } => check_aot_stmts(body, false)?,
            Statement::Try {
                try_body,
                catch_body,
                finally_body,
                ..
            } => {
                check_aot_stmts(try_body, true)?;
                check_aot_stmts(catch_body, in_try)?;
                if let Some(fb) = finally_body {
                    check_aot_stmts(fb, in_try)?;
                }
            }
            Statement::Match {
                condition, arms, ..
            } => {
                check_aot_expr(condition)?;
                for arm in arms {
                    check_aot_stmts(&arm.body, in_try)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_aot_supported_subset(program: &ifa_types::ast::Program) -> Result<()> {
    check_aot_stmts(&program.statements, false)
}

fn print_pack_manifest_summary(path: &Path, manifest: &PackManifest, trusted: bool) {
    let sig_status = match (&manifest.signature, &manifest.public_key) {
        (Some(_), Some(pk)) => {
            let fp = format_hex_bytes(&sha256_bytes(pk));
            if trusted {
                format!("VERIFIED (ed25519 pubkey sha256:{fp})")
            } else {
                format!("SIGNED (unpinned ed25519 pubkey sha256:{fp})")
            }
        }
        _ => "UNSIGNED".to_string(),
    };
    let denied_cells = denied_cell_count(manifest);

    println!("📦 IFAPACK manifest: {}", path.display());
    println!("   VM version   : {}", manifest.vm_version);
    println!(
        "   Source SHA256: {}",
        format_hex_bytes(&manifest.source_hash)
    );
    println!("   Signature    : {sig_status}");
    if !manifest.cert_chain.is_empty() {
        println!("   Àṣẹ chain    : {} cert(s)", manifest.cert_chain.len());
    }
    println!("   Fuel budget  : {:?}", manifest.fuel);
    println!("   Task quantum : {:?}", manifest.quantum);
    println!("   Denied cells : {denied_cells}");
    if manifest.capabilities.is_empty() {
        println!("   Capabilities : (none - pure compute)");
    } else {
        println!("   Capabilities : {} granted", manifest.capabilities.len());
        for cap in &manifest.capabilities {
            println!("     - {cap:?}");
        }
    }
}

fn try_run_packed_binary() -> Result<bool> {
    let exe_path = std::env::current_exe()?;
    let Some(manifest) = read_pack_manifest_from_path(&exe_path)? else {
        return Ok(false);
    };

    let inspect_only = std::env::var_os("IFA_PACK_INSPECT")
        .is_some_and(|v| !v.is_empty() && v != "0")
        || std::env::args().nth(1).as_deref() == Some("--ifa-pack-inspect");

    if !inspect_only && manifest.vm_version != env!("CARGO_PKG_VERSION") {
        return Err(color_eyre::eyre::eyre!(
            "IFAPACK VM version mismatch: bundle built for {}, runtime is {}",
            manifest.vm_version,
            env!("CARGO_PKG_VERSION")
        ));
    }
    if !inspect_only && manifest.bytecode_format_version != ifa_bytecode::format::VERSION {
        return Err(color_eyre::eyre::eyre!(
            "IFAPACK bytecode format version mismatch: bundle built for v{}, runtime expects v{}",
            manifest.bytecode_format_version,
            ifa_bytecode::format::VERSION
        ));
    }

    let env_trust_key = resolve_env_pack_trust_key()?;
    verify_pack_manifest(&manifest, env_trust_key.as_deref())?;

    let bytecode = ifa_vm::Bytecode::from_bytes(&manifest.bytecode_bytes)
        .map_err(|e| color_eyre::eyre::eyre!("Invalid bundled bytecode: {}", e))?;

    if bytecode.source_hash != Some(manifest.source_hash) {
        return Err(color_eyre::eyre::eyre!(
            "IFAPACK integrity error: bundled bytecode source_hash mismatch"
        ));
    }

    if inspect_only {
        print_pack_manifest_summary(&exe_path, &manifest, env_trust_key.is_some());
        return Ok(true);
    }

    let cert_chain_hash = if manifest.cert_chain.is_empty() {
        None
    } else {
        let chain_bytes = bincode::serialize(&manifest.cert_chain)
            .map_err(|e| color_eyre::eyre::eyre!("Failed to serialize Àṣẹ cert_chain: {e}"))?;
        Some(sha256_bytes(&chain_bytes))
    };
    let pack_witness = std::env::var_os("IFA_PACK_WITNESS")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let pack_replay = std::env::var_os("IFA_PACK_REPLAY")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);

    let mut caps = ifa_sandbox::CapabilitySet::new();
    for c in manifest.capabilities {
        caps.grant(c);
    }
    let baked_grid = ifa_types::capability::OduGrid::from_bytes(manifest.odu_grid);
    caps.attenuate_odu(baked_grid);
    let deny_grid = ifa_types::capability::OduGrid::from_bytes(manifest.deny_grid);
    for dom in 0..16u8 {
        for m in 0..16u8 {
            if deny_grid.allows(dom, m) {
                caps.deny_odu(dom, m);
            }
        }
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    match execute_vm_with_options_authority(
        &bytecode,
        None,
        caps,
        args,
        manifest.fuel,
        manifest.quantum,
        pack_witness.as_deref(),
        false,
        None,
        pack_replay.as_deref(),
        None,
        cert_chain_hash,
    )? {
        Ok(Some(s)) => {
            println!("{s}");
            Ok(true)
        }
        Ok(None) => Ok(true),
        Err((Some(code), _)) => std::process::exit(code),
        Err((None, e)) => {
            eprintln!("Runtime error: {e}");
            std::process::exit(1);
        }
    }
}

fn run_cli() -> Result<()> {
    color_eyre::install()?;

    if try_run_packed_binary()? {
        return Ok(());
    }

    // Intercept arguments to support implicit 'run' subcommand for `ifa <file>`
    let mut args: Vec<String> = std::env::args().collect();
    if args.len() >= 2 && !args[1].starts_with('-') {
        let first_arg = args[1].as_str();
        if !is_known_subcommand(first_arg) {
            args.insert(1, "run".to_string());
        }
    }

    let cli = Cli::parse_from(args);

    match cli.command {
        Commands::Run {
            file,
            args,
            allow_all,
            allow_read,
            allow_write,
            allow_net,
            allow_env,
            allow_exec,
            allow_time,
            allow_crypto,
            allow_random,
            allow_js,
            allow_python,
            allow_wasm,
            sandbox,
            fuel,
            quantum,
            witness,
            sign_witness,
            sign_key,
            replay,
            verify_key,
        } => {
            use ifa_sandbox::{CapabilitySet, Ofun};

            eprintln!("Ifa-Lang Interpreter v{}", env!("CARGO_PKG_VERSION"));
            eprintln!();
            eprintln!("Running: {}", file.display());

            // Configure Capabilities
            let mut caps = CapabilitySet::new();

            if allow_all {
                eprintln!("Warning: Running with all permissions allowed!");
                caps.grant_all();
            } else {
                // Configurable permissions
                caps.grant(Ofun::Stdio); // Default allow stdio for now
                // Module imports resolve relative to the program, so grant read
                // access to its directory only — never the whole filesystem.
                let program_dir = file
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| std::path::Path::new("."));
                caps.grant(Ofun::ReadFiles {
                    root: program_dir.to_path_buf(),
                });
                for path in allow_read {
                    caps.grant(Ofun::ReadFiles { root: path });
                }
                for path in allow_write {
                    caps.grant(Ofun::WriteFiles { root: path });
                }
                if !allow_net.is_empty() {
                    caps.grant(Ofun::Network { domains: allow_net });
                }
                if !allow_env.is_empty() {
                    caps.grant(Ofun::Environment { keys: allow_env });
                }
                if !allow_exec.is_empty() {
                    caps.grant(Ofun::Execute {
                        programs: allow_exec,
                    });
                }
                if allow_time || sandbox == "none" {
                    caps.grant(Ofun::Time);
                }
                if allow_crypto {
                    caps.grant(Ofun::Crypto);
                }
                if allow_random.unwrap_or(true) || sandbox == "none" {
                    caps.grant(Ofun::Random);
                }
                if allow_js {
                    caps.grant(Ofun::Bridge {
                        language: "js".into(),
                        target: "*".into(),
                    });
                }
                if allow_python {
                    caps.grant(Ofun::Bridge {
                        language: "python".into(),
                        target: "*".into(),
                    });
                }
                for target in allow_wasm {
                    caps.grant(Ofun::Bridge {
                        language: "wasm".into(),
                        target,
                    });
                }

                // Always allow reading the script itself and its directory (for imports)
                if let Ok(abs_path) = file.canonicalize() {
                    caps.grant(Ofun::ReadFiles { root: abs_path });
                    if let Some(parent) = file.parent()
                        && let Ok(abs_parent) = parent.canonicalize()
                    {
                        caps.grant(Ofun::ReadFiles { root: abs_parent });
                    }
                }
            }

            if let Some(manifest_caps) = declared_capabilities(&file)? {
                caps = caps.intersect(&manifest_caps);
            }

            eprintln!();

            // Read source file
            let source = std::fs::read_to_string(&file)
                .map_err(|e| color_eyre::eyre::eyre!("Failed to read file: {}", e))?;

            // Parse
            let program =
                parse(&source).map_err(|e| color_eyre::eyre::eyre!("Parse error: {}", e))?;

            eprintln!("Parsed {} statements", program.statements.len());
            eprintln!("---");
            eprintln!();

            // Run Babalawo Static Analysis and Compiler in parallel
            let (babalawo_res, compile_res) = std::thread::scope(|s| {
                let babalawo_handle = s.spawn(|| run_babalawo(&program, &file));
                let compile_handle = s.spawn(|| {
                    let compiler = ifa_vm::Compiler::new(&file.display().to_string());
                    compiler.compile(&program)
                });
                (
                    babalawo_handle.join().unwrap(),
                    compile_handle.join().unwrap(),
                )
            });

            // 5-Layer Integrity Defence (Babalawo Static Analysis)
            if babalawo_res.is_none() {
                std::process::exit(1);
            }

            let bytecode =
                compile_res.map_err(|e| color_eyre::eyre::eyre!("Compilation error: {}", e))?;

            // Handle sandbox modes
            match sandbox.as_str() {
                "wasm" => {
                    if !args.is_empty() {
                        return Err(color_eyre::eyre::eyre!(
                            "`--sandbox wasm` does not yet support script arguments."
                        ));
                    }
                    let val = execute_wasm_omnibox(
                        &bytecode,
                        caps,
                        fuel.unwrap_or(0),
                        quantum.unwrap_or(0) as u64,
                        witness.as_deref(),
                        replay.as_deref(),
                        sign_witness,
                        sign_key.as_deref(),
                        verify_key.as_deref(),
                    )?;
                    if let Some(s) = val {
                        println!("{}", s);
                    }
                    eprintln!();
                    eprintln!("---");
                    eprintln!("Program completed successfully");
                    return Ok(());
                }
                "native" => {
                    println!("Running in Igbale (native OS) sandbox...");
                    // Native sandbox uses OS-level isolation (Linux namespaces, etc.)
                }
                "none" => {
                    // No sandbox - just use capability checks
                }
                _ => {
                    println!("Warning: Unknown sandbox mode '{}', using 'none'", sandbox);
                }
            }

            let exec_outcome = execute_vm_with_options(
                &bytecode,
                Some(&file),
                caps,
                args,
                fuel,
                quantum,
                witness.as_deref(),
                sign_witness,
                sign_key.as_deref(),
                replay.as_deref(),
                verify_key.as_deref(),
            )?;

            match exec_outcome {
                Ok(val) => {
                    if let Some(s) = val {
                        println!("{}", s);
                    }
                    eprintln!();
                    eprintln!("---");
                    eprintln!("Program completed successfully");
                }
                Err((Some(code), _)) => {
                    std::process::exit(code);
                }
                Err((None, e)) => {
                    eprintln!();
                    eprintln!("---");
                    eprintln!("Runtime error: {}", e);
                    std::process::exit(1);
                }
            }

            Ok(())
        }

        Commands::Bytecode {
            file,
            output,
            target,
        } => {
            let is_embedded = target.eq_ignore_ascii_case("embedded");
            let default_ext = if is_embedded { "bin" } else { "ifab" };
            let out = output.unwrap_or_else(|| file.with_extension(default_ext));
            println!(
                "📦 Compiling to bytecode ({} profile): {} -> {}",
                if is_embedded {
                    "embedded 32-bit"
                } else {
                    "native 64-bit"
                },
                file.display(),
                out.display()
            );

            // Read source
            let source = std::fs::read_to_string(&file)
                .map_err(|e| color_eyre::eyre::eyre!("Failed to read file: {}", e))?;

            // Compile to bytecode
            let program = ifa_vm::parse(&source)
                .map_err(|e| color_eyre::eyre::eyre!("Parse error: {}", e))?;

            if is_embedded {
                // Static analysis under embedded target profile
                let target_kind = ifa_types::target::Target::EmbeddedTier0;
                let declared = declared_capabilities(&file)?;
                if run_babalawo_with_target(
                    &program,
                    &file,
                    declared.as_ref(),
                    ifa_babalawo::Severity::Error,
                    target_kind.clone(),
                )
                .is_none()
                {
                    std::process::exit(1);
                }

                // Compile using EmbeddedCodegen
                let codegen = ifa_compiler::embedded::EmbeddedCodegen::new(target_kind);
                let raw_bytes = codegen
                    .compile(&program)
                    .map_err(|e| color_eyre::eyre::eyre!("Embedded codegen error: {}", e))?;

                std::fs::write(&out, &raw_bytes).map_err(|e| {
                    color_eyre::eyre::eyre!("Failed to write embedded bytecode: {}", e)
                })?;

                println!(
                    "Compiled {} bytes of embedded bytecode to {}",
                    raw_bytes.len(),
                    out.display()
                );
                return Ok(());
            }

            // Run Babalawo Static Analysis and Compiler in parallel
            let (babalawo_res, compile_res) = std::thread::scope(|s| {
                let babalawo_handle = s.spawn(|| run_babalawo(&program, &file));
                let compile_handle = s.spawn(|| {
                    let compiler = ifa_vm::Compiler::new(&file.display().to_string());
                    compiler.compile(&program)
                });
                (
                    babalawo_handle.join().unwrap(),
                    compile_handle.join().unwrap(),
                )
            });

            // 5-Layer Integrity Defence (Babalawo Static Analysis)
            if babalawo_res.is_none() {
                std::process::exit(1);
            }

            let mut bytecode =
                compile_res.map_err(|e| color_eyre::eyre::eyre!("Compilation error: {}", e))?;
            bytecode.source_hash = Some(sha256_bytes(source.as_bytes()));
            bytecode.vm_version = Some(env!("CARGO_PKG_VERSION").to_string());

            // Write .ifab file
            let bytes = bytecode.to_bytes();
            std::fs::write(&out, bytes)
                .map_err(|e| color_eyre::eyre::eyre!("Failed to write bytecode: {}", e))?;

            println!(
                "Compiled {} bytes to {}",
                bytecode.code.len(),
                out.display()
            );
            Ok(())
        }

        Commands::Disasm { file } => {
            let bytecode = if file.extension().and_then(|s| s.to_str()) == Some("ifab") {
                let bytes = std::fs::read(&file)
                    .map_err(|e| color_eyre::eyre::eyre!("Failed to read bytecode: {}", e))?;
                ifa_vm::Bytecode::from_bytes(&bytes)
                    .map_err(|e| color_eyre::eyre::eyre!("Invalid bytecode: {}", e))?
            } else {
                let source = std::fs::read_to_string(&file)
                    .map_err(|e| color_eyre::eyre::eyre!("Failed to read source: {}", e))?;
                let program =
                    parse(&source).map_err(|e| color_eyre::eyre::eyre!("Parse error: {}", e))?;
                let compiler = ifa_vm::Compiler::new(&file.display().to_string());
                compiler
                    .compile(&program)
                    .map_err(|e| color_eyre::eyre::eyre!("Compilation error: {}", e))?
            };
            print!("{}", bytecode.disassemble());
            Ok(())
        }

        Commands::WitnessDiff { left, right } => {
            let load_raw = |p: &Path| -> Result<(u16, ifa_vm::witness::WitnessLog)> {
                let raw = std::fs::read_to_string(p).map_err(|e| {
                    color_eyre::eyre::eyre!("Failed to read witness '{}': {}", p.display(), e)
                })?;
                let wf: WitnessFile = serde_json::from_str(&raw).map_err(|e| {
                    color_eyre::eyre::eyre!("Invalid witness '{}': {}", p.display(), e)
                })?;
                let events = ifa_vm::witness::WitnessLog::decode_events(&wf.events_bincode)
                    .map_err(|e| {
                        color_eyre::eyre::eyre!("Invalid witness events '{}': {}", p.display(), e)
                    })?;
                let mut log = ifa_vm::witness::WitnessLog::replay_with_authority(
                    wf.bytecode_hash,
                    wf.cert_chain_hash,
                    events,
                );
                log.chain_head = wf.chain_head;
                Ok((wf.bytecode_format_version, log))
            };
            let (v_left, log_left) = load_raw(&left)?;
            let (v_right, log_right) = load_raw(&right)?;
            if v_left != v_right {
                return Err(color_eyre::eyre::eyre!(
                    "Bytecode format version mismatch: left=v{}, right=v{}",
                    v_left,
                    v_right
                ));
            }
            match log_left.diff(&log_right) {
                None => {
                    let head: String = log_left
                        .chain_head
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect();
                    println!(
                        "Witness logs match (events={}, chain_head={})",
                        log_left.events.len(),
                        head
                    );
                    Ok(())
                }
                Some(ifa_vm::witness::WitnessDivergence::BytecodeHashMismatch { left, right }) => {
                    Err(color_eyre::eyre::eyre!(
                        "Bytecode hash mismatch: left={:#x}, right={:#x}",
                        left,
                        right
                    ))
                }
                Some(ifa_vm::witness::WitnessDivergence::AuthorityMismatch { left, right }) => {
                    Err(color_eyre::eyre::eyre!(
                        "Authority (cert_chain_hash) mismatch: left={:?}, right={:?}",
                        left,
                        right
                    ))
                }
                Some(ifa_vm::witness::WitnessDivergence::EventMismatch { index, left, right }) => {
                    Err(color_eyre::eyre::eyre!(
                        "Event mismatch at index {}: left=(tick={}, domain={}, method={}), right=(tick={}, domain={}, method={})",
                        index,
                        left.tick,
                        left.domain_id,
                        left.method,
                        right.tick,
                        right.domain_id,
                        right.method
                    ))
                }
                Some(ifa_vm::witness::WitnessDivergence::LengthMismatch {
                    common_prefix,
                    left_len,
                    right_len,
                }) => Err(color_eyre::eyre::eyre!(
                    "Event length mismatch after {} matching events: left={}, right={}",
                    common_prefix,
                    left_len,
                    right_len
                )),
                Some(ifa_vm::witness::WitnessDivergence::ChainHeadMismatch { left, right }) => {
                    Err(color_eyre::eyre::eyre!(
                        "Chain head mismatch: left={:?}, right={:?}",
                        left,
                        right
                    ))
                }
            }
        }

        Commands::Runb {
            file,
            args,
            force,
            allow_all,
            allow_read,
            allow_write,
            allow_net,
            allow_env,
            allow_exec,
            allow_time,
            allow_crypto,
            allow_random,
            allow_js,
            allow_python,
            allow_wasm,
            fuel,
            quantum,
            witness,
            sign_witness,
            sign_key,
            replay,
            verify_key,
        } => {
            use ifa_sandbox::{CapabilitySet, Ofun};
            eprintln!("⚡ Running bytecode: {}", file.display());

            let mut verified_source_hash: Option<[u8; 32]> = None;

            // Security gate: bytecode must remain coupled to a verifiable source file unless forced.
            if !force {
                let source_candidate = file.with_extension("ifa");
                if !source_candidate.exists() {
                    return Err(color_eyre::eyre::eyre!(
                        "Refusing to run unverified bytecode '{}': expected matching source '{}' for Babalawo verification. Use --force to bypass this check.",
                        file.display(),
                        source_candidate.display()
                    ));
                }

                let source = std::fs::read_to_string(&source_candidate).map_err(|e| {
                    color_eyre::eyre::eyre!("Failed to read source for verification: {}", e)
                })?;
                verified_source_hash = Some(sha256_bytes(source.as_bytes()));
                let program = ifa_vm::parse(&source).map_err(|e| {
                    color_eyre::eyre::eyre!("Failed to parse source for verification: {}", e)
                })?;
                let _lint_ctx = run_babalawo(&program, &source_candidate).unwrap_or_else(|| {
                    std::process::exit(1);
                });
            } else {
                eprintln!("⚠️ Bypassing Babalawo source verification due to --force flag");
            }

            // Configure Capabilities
            let mut caps = CapabilitySet::new();

            if allow_all {
                eprintln!("Warning: Running bytecode with all permissions allowed!");
                caps.grant_all();
            } else {
                caps.grant(Ofun::Stdio); // Default allow stdio
                // Imports resolve relative to the module, so grant read access
                // to its directory only — never the whole filesystem.
                let program_dir = file
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| std::path::Path::new("."));
                caps.grant(Ofun::ReadFiles {
                    root: program_dir.to_path_buf(),
                });
                for path in allow_read {
                    caps.grant(Ofun::ReadFiles { root: path });
                }
                for path in allow_write {
                    caps.grant(Ofun::WriteFiles { root: path });
                }
                if !allow_net.is_empty() {
                    caps.grant(Ofun::Network { domains: allow_net });
                }
                if !allow_env.is_empty() {
                    caps.grant(Ofun::Environment { keys: allow_env });
                }
                if !allow_exec.is_empty() {
                    caps.grant(Ofun::Execute {
                        programs: allow_exec,
                    });
                }
                if allow_time {
                    caps.grant(Ofun::Time);
                }
                if allow_crypto {
                    caps.grant(Ofun::Crypto);
                }
                if allow_random.unwrap_or(true) {
                    caps.grant(Ofun::Random);
                }
                if allow_js {
                    caps.grant(Ofun::Bridge {
                        language: "js".into(),
                        target: "*".into(),
                    });
                }
                if allow_python {
                    caps.grant(Ofun::Bridge {
                        language: "python".into(),
                        target: "*".into(),
                    });
                }
                for target in allow_wasm {
                    caps.grant(Ofun::Bridge {
                        language: "wasm".into(),
                        target,
                    });
                }
            }

            if let Some(manifest_caps) = declared_capabilities(&file)? {
                caps = caps.intersect(&manifest_caps);
            }

            // Read bytecode
            let bytes = std::fs::read(&file)
                .map_err(|e| color_eyre::eyre::eyre!("Failed to read bytecode: {}", e))?;

            // Deserialize
            let bytecode = ifa_vm::Bytecode::from_bytes(&bytes)
                .map_err(|e| color_eyre::eyre::eyre!("Invalid bytecode: {}", e))?;

            if !force {
                if let Some(ref ver) = bytecode.vm_version
                    && ver != env!("CARGO_PKG_VERSION")
                {
                    return Err(color_eyre::eyre::eyre!(
                        "Refusing to run bytecode '{}': built for VM {}, current VM is {}. Recompile or pass --force.",
                        file.display(),
                        ver,
                        env!("CARGO_PKG_VERSION")
                    ));
                }
                if let (Some(expected_hash), Some(actual_hash)) =
                    (bytecode.source_hash, verified_source_hash)
                    && expected_hash != actual_hash
                {
                    return Err(color_eyre::eyre::eyre!(
                        "Refusing to run stale bytecode '{}': source_hash mismatch against '{}'. Recompile with `ifa bytecode` or pass --force.",
                        file.display(),
                        file.with_extension("ifa").display()
                    ));
                }
            }

            // Execute in VM with standard library (and optional fuel/quantum/witness/replay)
            let exec_outcome = execute_vm_with_options(
                &bytecode,
                Some(&file),
                caps,
                args,
                fuel,
                quantum,
                witness.as_deref(),
                sign_witness,
                sign_key.as_deref(),
                replay.as_deref(),
                verify_key.as_deref(),
            )?;
            match exec_outcome {
                Ok(Some(result)) => {
                    println!("{}", result);
                }
                Ok(None) => {}
                Err((Some(code), _)) => {
                    std::process::exit(code);
                }
                Err((None, e)) => {
                    println!("Runtime error: {}", e);
                    std::process::exit(1);
                }
            }

            Ok(())
        }

        Commands::Pack {
            file,
            output,
            allow_all,
            allow_read,
            allow_write,
            allow_net,
            allow_env,
            allow_exec,
            allow_time,
            allow_crypto,
            allow_random,
            allow_js,
            allow_python,
            allow_wasm,
            fuel,
            quantum,
            sign,
            sign_key,
            emit_pub,
            cert_chain,
            runtime,
        } => {
            use ifa_sandbox::{CapabilitySet, Ofun};
            use std::io::Write;

            let source = std::fs::read_to_string(&file)
                .map_err(|e| color_eyre::eyre::eyre!("Failed to read source: {}", e))?;
            let program =
                parse(&source).map_err(|e| color_eyre::eyre::eyre!("Parse error: {}", e))?;

            let Some(_lint_ctx) = run_babalawo(&program, &file) else {
                std::process::exit(1);
            };

            let effective_allow_random = allow_random.unwrap_or(cert_chain.is_none());
            let mut caps = CapabilitySet::new();
            grant_capability_flags(
                &mut caps,
                allow_all,
                &allow_read,
                &allow_write,
                &allow_net,
                &allow_env,
                &allow_exec,
                allow_time,
                allow_crypto,
                effective_allow_random,
                allow_js,
                allow_python,
                &allow_wasm,
            );
            if let Some(manifest_caps) = declared_capabilities(&file)? {
                caps = caps.intersect(&manifest_caps);
            }

            let compiler = ifa_vm::Compiler::new(&file.display().to_string());
            let mut bytecode = compiler
                .compile(&program)
                .map_err(|e| color_eyre::eyre::eyre!("Compilation error: {}", e))?;
            let source_hash = sha256_bytes(source.as_bytes());
            let vm_version = env!("CARGO_PKG_VERSION").to_string();
            bytecode.source_hash = Some(source_hash);
            bytecode.vm_version = Some(vm_version.clone());

            let mut manifest = PackManifest {
                vm_version,
                bytecode_format_version: ifa_bytecode::format::VERSION,
                source_hash,
                bytecode_bytes: bytecode.to_bytes(),
                capabilities: caps.all().to_vec(),
                odu_grid: caps.odu_grid().as_bytes(),
                deny_grid: caps.denied_grid().as_bytes(),
                fuel,
                quantum,
                algorithm: None,
                public_key: None,
                signature: None,
                cert_chain: Vec::new(),
            };
            let loaded_sign_key = if let Some(ref key_path) = sign_key {
                Some(load_ed25519_keypair(key_path)?)
            } else {
                None
            };
            if let Some(ref chain_path) = cert_chain {
                let raw_chain = std::fs::read(chain_path).map_err(|e| {
                    color_eyre::eyre::eyre!(
                        "Failed to read Àṣẹ cert chain '{}': {}",
                        chain_path.display(),
                        e
                    )
                })?;
                let certs: Vec<ifa_types::pack::AseCert> = serde_json::from_slice(&raw_chain)
                    .map_err(|e| {
                        color_eyre::eyre::eyre!(
                            "Invalid Àṣẹ cert chain JSON '{}': {}",
                            chain_path.display(),
                            e
                        )
                    })?;
                let now_unix = now_unix_secs();
                let mut crypto_caps = CapabilitySet::new();
                crypto_caps.grant(Ofun::Crypto);
                let irete = ifa_std::odu::irete::Irete::new(ifa_std::esu::Esu::new(crypto_caps));
                let verify_fn =
                    |pk: &[u8], payload: &[u8], sig: &[u8]| -> std::result::Result<bool, String> {
                        irete
                            .ed25519_verify(pk, payload, sig)
                            .map_err(|e| format!("Àṣẹ certificate verify error: {e}"))
                    };
                ifa_types::pack::verify_ase_chain(
                    &certs,
                    None,
                    now_unix,
                    &sha256_bytes,
                    &verify_fn,
                )
                .map_err(|e| color_eyre::eyre::eyre!(e))?;
                let leaf = certs.last().unwrap();
                manifest.cert_chain = certs.clone();
                for (b, l) in manifest.odu_grid.iter_mut().zip(leaf.odu_grid.iter()) {
                    *b &= *l;
                }
                for (b, l) in manifest.deny_grid.iter_mut().zip(leaf.deny_grid.iter()) {
                    *b |= *l;
                }
                let (_, sign_pub) = loaded_sign_key.as_ref().ok_or_else(|| {
                    color_eyre::eyre::eyre!(
                        "--cert-chain requires --sign-key matching the leaf Àṣẹ certificate subject_key"
                    )
                })?;
                if sign_pub.as_slice() != leaf.subject_key.as_slice() {
                    return Err(color_eyre::eyre::eyre!(
                        "--sign-key public key does not match leaf Àṣẹ certificate subject_key"
                    ));
                }
                manifest.public_key = Some(leaf.subject_key.clone());
                ifa_types::pack::verify_manifest_against_leaf_cert(&manifest, leaf)
                    .map_err(|e| color_eyre::eyre::eyre!(e))?;
            }
            if sign || loaded_sign_key.is_some() {
                let mut crypto_caps = CapabilitySet::new();
                crypto_caps.grant(Ofun::Crypto);
                let irete = ifa_std::odu::irete::Irete::new(ifa_std::esu::Esu::new(crypto_caps));
                let (priv_key, pub_key) = if let Some((raw_priv, pub_k)) = loaded_sign_key {
                    (raw_priv, pub_k)
                } else {
                    irete
                        .ed25519_generate()
                        .map_err(|e| color_eyre::eyre::eyre!("Ed25519 keygen failed: {}", e))?
                };
                if sign_key.is_none() && emit_pub.is_none() {
                    eprintln!(
                        "⚠️  Signed with ephemeral Ed25519 key (pubkey sha256:{}); pass --sign-key or --emit-pub for external trust verification",
                        format_hex_bytes(&sha256_bytes(&pub_key))
                    );
                }
                let payload =
                    pack_signing_payload(&manifest).map_err(|e| color_eyre::eyre::eyre!("{e}"))?;
                let sig = irete
                    .ed25519_sign(&priv_key, &payload)
                    .map_err(|e| color_eyre::eyre::eyre!("Ed25519 sign failed: {}", e))?;
                manifest.algorithm = Some("ed25519".to_string());
                manifest.public_key = Some(pub_key.clone());
                manifest.signature = Some(sig);
                if let Some(ref pub_path) = emit_pub {
                    std::fs::write(pub_path, &pub_key).map_err(|e| {
                        color_eyre::eyre::eyre!(
                            "Failed to write public key '{}': {}",
                            pub_path.display(),
                            e
                        )
                    })?;
                }
            } else if emit_pub.is_some() {
                return Err(color_eyre::eyre::eyre!(
                    "--emit-pub requires --sign or --sign-key"
                ));
            }
            let manifest_bytes = bincode::serialize(&manifest)
                .map_err(|e| color_eyre::eyre::eyre!("Failed to serialize pack manifest: {}", e))?;

            let mut out = output.unwrap_or_else(|| {
                let stem = file.file_stem().unwrap_or_default();
                PathBuf::from(stem)
            });
            if cfg!(windows) && out.extension().is_none() {
                out.set_extension("exe");
            }

            let stub_path = if let Some(rt) = runtime {
                if !rt.is_file() {
                    return Err(color_eyre::eyre::eyre!(
                        "Runtime stub '{}' does not exist or is not a file",
                        rt.display()
                    ));
                }
                if read_pack_manifest_from_path(&rt)?.is_some() {
                    return Err(color_eyre::eyre::eyre!(
                        "Runtime stub '{}' already contains an IFAPACK trailer; pass a clean runtime binary",
                        rt.display()
                    ));
                }
                rt
            } else {
                let base_dir = file
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| std::path::Path::new("."));
                let inferred_reqs = ifa_babalawo::infer_requirements_in(&program, base_dir);
                let needs_heavy_stub = inferred_reqs.iter().any(|req| match &req.capability {
                    Ofun::Network { .. } | Ofun::Execute { .. } => true,
                    Ofun::Bridge { language, .. } => language == "wasm",
                    _ => false,
                }) || ["Osa.", "Ọ̀sá.", "Ose.", "Ọ̀ṣẹ́.", "db_", "sqlite"]
                    .iter()
                    .any(|kw| source.contains(kw));
                let exe_path = std::env::current_exe()?;
                let suffix = if cfg!(windows) { ".exe" } else { "" };
                let candidates: [&str; 2] = if needs_heavy_stub {
                    ["ifa-runner-full", "ifa-runner"]
                } else {
                    ["ifa-runner-core", "ifa-runner"]
                };
                exe_path
                    .parent()
                    .and_then(|dir| {
                        candidates
                            .iter()
                            .map(|name| dir.join(format!("{name}{suffix}")))
                            .find(|p| p.is_file())
                    })
                    .unwrap_or(exe_path)
            };
            std::fs::copy(&stub_path, &out)?;
            let mut f = std::fs::OpenOptions::new().append(true).open(&out)?;
            f.write_all(&manifest_bytes)?;
            f.write_all(&(manifest_bytes.len() as u64).to_le_bytes())?;
            f.write_all(PACK_MAGIC)?;

            println!("📦 Packed governed executable: {}", out.display());
            Ok(())
        }

        Commands::PackVerify { file, trust_key } => {
            let trusted_pk = if let Some(ref path) = trust_key {
                Some(std::fs::read(path).map_err(|e| {
                    color_eyre::eyre::eyre!(
                        "Failed to read trusted key '{}': {}",
                        path.display(),
                        e
                    )
                })?)
            } else {
                resolve_env_pack_trust_key()?
            };

            let manifest = read_pack_manifest_from_path(&file)?.ok_or_else(|| {
                color_eyre::eyre::eyre!("'{}' is not an IFAPACK executable", file.display())
            })?;
            if manifest.bytecode_format_version != ifa_bytecode::format::VERSION {
                return Err(color_eyre::eyre::eyre!(
                    "IFAPACK bytecode format version mismatch: bundle built for v{}, runtime expects v{}",
                    manifest.bytecode_format_version,
                    ifa_bytecode::format::VERSION
                ));
            }
            verify_pack_manifest(&manifest, trusted_pk.as_deref())?;
            let bytecode = ifa_vm::Bytecode::from_bytes(&manifest.bytecode_bytes)
                .map_err(|e| color_eyre::eyre::eyre!("Invalid bundled bytecode: {}", e))?;
            if bytecode.source_hash != Some(manifest.source_hash) {
                return Err(color_eyre::eyre::eyre!(
                    "IFAPACK integrity error: bundled bytecode source_hash mismatch"
                ));
            }

            print_pack_manifest_summary(&file, &manifest, trusted_pk.is_some());
            Ok(())
        }

        Commands::Cert { command } => handle_cert_command(command),

        Commands::Build {
            file,
            output,
            target,
            project,
            offline,
        } => {
            use std::process::Command;

            let out = output.unwrap_or_else(|| {
                let stem = file.file_stem().unwrap_or_default();
                PathBuf::from(stem)
            });
            println!("🔨 Building: {} -> {}", file.display(), out.display());
            eprintln!(
                "Note: 'ifa build' is an experimental, ungoverned AOT path; use 'ifa pack' for full VM parity and capability/fuel/witness governance."
            );

            // Check if rustc is available
            let rustc_check = Command::new("rustc").arg("--version").output();
            if rustc_check.is_err() {
                println!("Error: Rust toolchain not installed.");
                println!("   Native compilation requires Rust. Install via:");
                println!("   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh");
                return Err(color_eyre::eyre::eyre!(
                    "Rust toolchain required for native builds"
                ));
            }

            // Read source file
            let source = std::fs::read_to_string(&file)
                .map_err(|e| color_eyre::eyre::eyre!("Failed to read source: {}", e))?;

            // Parse and transpile to Rust
            println!("   📝 Parsing Ifá source...");
            let program = ifa_vm::parse(&source)
                .map_err(|e| color_eyre::eyre::eyre!("Parse error: {}", e))?;

            // 5-Layer Integrity Defence
            let lint_ctx = match run_babalawo(&program, &file) {
                Some(ctx) => ctx,
                None => std::process::exit(1),
            };
            check_aot_supported_subset(&program)?;

            println!("   🔄 Transpiling to Rust...");

            // If --project flag, use generate_project to create reusable Cargo project
            if project {
                let project_name = out
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                let project_dir = if out.extension().is_some() {
                    out.with_extension("")
                } else {
                    out.clone()
                };

                println!("   📁 Generating Cargo project: {}", project_dir.display());

                let base_path = if let Some(parent) = file.parent() {
                    if parent.as_os_str().is_empty() {
                        Some(std::env::current_dir()?)
                    } else {
                        Some(parent.to_path_buf())
                    }
                } else {
                    Some(std::env::current_dir()?)
                };

                let config = ifa_vm::generate_project_with_types(
                    &program,
                    &project_name,
                    &project_dir,
                    lint_ctx.var_types.clone(),
                    base_path,
                )
                .map_err(|e| color_eyre::eyre::eyre!("Failed to generate project: {}", e))?;

                println!();
                println!("✅ Created Cargo project at: {}", project_dir.display());
                println!();
                println!("Detected dependencies:");
                if config.needs_tokio {
                    println!("   • tokio (async runtime)");
                }
                if config.needs_reqwest {
                    println!("   • reqwest (HTTP client)");
                }
                if config.needs_rand {
                    println!("   • rand (random number generation)");
                }
                if !config.needs_tokio && !config.needs_reqwest && !config.needs_rand {
                    println!("   • (none - pure Rust)");
                }
                println!();
                println!("To build:");
                println!("   cd {}", project_dir.display());
                println!("   cargo build --release");
                println!();
                println!("To run:");
                println!("   cargo run --release");

                return Ok(());
            }

            let mut transpiler = ifa_vm::RustTranspiler::new().with_type_env(lint_ctx.var_types);
            if let Some(parent) = file.parent() {
                if parent.as_os_str().is_empty() {
                    transpiler = transpiler.with_base_path(std::env::current_dir()?);
                } else {
                    transpiler = transpiler.with_base_path(parent.to_path_buf());
                }
            } else {
                transpiler = transpiler.with_base_path(std::env::current_dir()?);
            }

            let rust_code = transpiler.transpile_program(&program);

            // Create temp Cargo project
            let temp_dir = std::env::temp_dir().join(format!("ifa_build_{}", std::process::id()));
            std::fs::create_dir_all(&temp_dir)?;

            let src_dir = temp_dir.join("src");
            std::fs::create_dir_all(&src_dir)?;

            // Write main.rs
            std::fs::write(src_dir.join("main.rs"), &rust_code)?;

            // Write external modules
            for (name, content) in transpiler.external_modules.iter() {
                std::fs::write(src_dir.join(name), content)?;
            }

            // Determine features
            let features: Vec<&str> = Vec::new();

            let features_str = features
                .iter()
                .map(|f| format!("\"{}\"", f))
                .collect::<Vec<_>>()
                .join(", ");
            let default_features = "true";

            // Resolve workspace root from current_exe safely
            let exe_path = std::env::current_exe()?;
            let exe_dir = exe_path.parent().unwrap_or(&exe_path);

            let workspace_root = if exe_dir.ends_with("deps") {
                exe_dir
                    .parent()
                    .and_then(|p| p.parent())
                    .and_then(|p| p.parent())
                    .unwrap_or(exe_dir)
                    .to_path_buf()
            } else if exe_dir.ends_with("debug") || exe_dir.ends_with("release") {
                exe_dir
                    .parent()
                    .and_then(|p| p.parent())
                    .unwrap_or(exe_dir)
                    .to_path_buf()
            } else {
                std::env::current_dir()?
            };

            // Write Cargo.toml
            let cargo_toml = format!(
                r#"[package]
name = "{}"
version = "0.1.0"
edition = "2021"

[dependencies]
ifa-vm = {{ path = "{}", default-features = false }}
ifa-std = {{ path = "{}", features = [{}], default-features = {} }}

[profile.release]
opt-level = 3
lto = true
"#,
                out.file_stem().unwrap_or_default().to_string_lossy(),
                workspace_root
                    .join("crates/ifa-vm")
                    .display()
                    .to_string()
                    .replace("\\", "/"),
                workspace_root
                    .join("crates/ifa-std")
                    .display()
                    .to_string()
                    .replace("\\", "/"),
                features_str,
                default_features
            );
            std::fs::write(temp_dir.join("Cargo.toml"), cargo_toml)?;
            let root_lock = workspace_root.join("Cargo.lock");
            if root_lock.exists() {
                let _ = std::fs::copy(&root_lock, temp_dir.join("Cargo.lock"));
            }

            // Build with cargo
            println!("   Compiling (this may take a moment)...");

            let global_target_dir = std::env::temp_dir().join("ifa_build_cache");
            let _ = std::fs::create_dir_all(&global_target_dir);

            let mut cmd = Command::new("cargo");
            cmd.arg("build").arg("--release").current_dir(&temp_dir);
            cmd.env("CARGO_TARGET_DIR", &global_target_dir);

            let is_offline = offline
                || std::env::var("CARGO_NET_OFFLINE")
                    .map(|v| v == "true" || v == "1")
                    .unwrap_or(false);
            if is_offline {
                cmd.arg("--offline");
            }

            if let Some(ref t) = target {
                cmd.arg("--target").arg(t);
                println!("   🎯 Target: {}", t);
            }

            let build_output = cmd.output()?;

            if !build_output.status.success() {
                let stderr = String::from_utf8_lossy(&build_output.stderr);
                println!("Build failed:\n{}", stderr);
                return Err(color_eyre::eyre::eyre!("Cargo build failed"));
            }

            // Copy binary to output location
            let binary_name = if cfg!(windows) {
                format!(
                    "{}.exe",
                    out.file_stem().unwrap_or_default().to_string_lossy()
                )
            } else {
                out.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
            };

            let built_binary = if let Some(ref t) = target {
                global_target_dir.join(t).join("release").join(&binary_name)
            } else {
                global_target_dir.join("release").join(&binary_name)
            };

            // Ensure output path has .exe on Windows
            let final_output = if cfg!(windows) && !out.to_string_lossy().ends_with(".exe") {
                PathBuf::from(format!("{}.exe", out.display()))
            } else {
                out.clone()
            };

            std::fs::copy(&built_binary, &final_output)?;

            // Cleanup temp directory
            let _ = std::fs::remove_dir_all(&temp_dir);

            let file_size = std::fs::metadata(&final_output)?.len();
            println!("Built: {} ({} bytes)", final_output.display(), file_size);
            println!(
                "   Run with: .\\{}",
                final_output
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            );

            Ok(())
        }

        Commands::Flash { file, target, port } => {
            println!("🔌 Compiling and flashing to: {}", target);
            println!("   Source: {}", file.display());
            if let Some(ref p) = port {
                println!("   Port: {}", p);
            }

            // 1. Validate target family upfront before spending time building
            let target_lower = target.to_lowercase();
            let (rust_triple, cargo_feature, vendor_family) = if target_lower.contains("stm32") {
                ("thumbv7em-none-eabihf", "stm32", "stm32")
            } else if target_lower.contains("rp2040") || target_lower.contains("pico") {
                ("thumbv6m-none-eabi", "rp2040", "rp2040")
            } else if target_lower.contains("esp32c3")
                || target_lower.contains("esp32-c3")
                || target_lower.contains("esp32c6")
                || target_lower.contains("esp32-c6")
            {
                ("riscv32imc-unknown-none-elf", "esp32", "esp32c3")
            } else if target_lower.starts_with("esp32") {
                return Err(color_eyre::eyre::eyre!(
                    "Target '{}' uses an Xtensa CPU (`xtensa-esp32-none-elf`), which is not part of mainline rustup.\n\
                     For RISC-V Espressif chips (ESP32-C3 / ESP32-C6), pass `--target esp32c3`.",
                    target
                ));
            } else {
                return Err(color_eyre::eyre::eyre!(
                    "Unsupported flash target '{}'. Supported MCU targets: stm32, rp2040, esp32c3",
                    target
                ));
            };

            // 2. Read & parse source
            let source = std::fs::read_to_string(&file)
                .map_err(|e| color_eyre::eyre::eyre!("Failed to read source file: {}", e))?;
            let program = ifa_vm::parse(&source)
                .map_err(|e| color_eyre::eyre::eyre!("Parse error: {}", e))?;

            // 3. Validate under Embedded target rules
            let target_kind = ifa_types::target::Target::EmbeddedTier0;
            let declared = declared_capabilities(&file)?;
            if run_babalawo_with_target(
                &program,
                &file,
                declared.as_ref(),
                ifa_babalawo::Severity::Error,
                target_kind.clone(),
            )
            .is_none()
            {
                std::process::exit(1);
            }

            // 4. Compile embedded image (IFAE header + Flash Ikin string pool + 32-bit bytecode)
            let codegen = ifa_compiler::embedded::EmbeddedCodegen::new(target_kind);
            let bytecode_bytes = codegen
                .compile(&program)
                .map_err(|e| color_eyre::eyre::eyre!("Embedded codegen error: {}", e))?;

            let temp_dir = std::env::temp_dir().join(format!("ifa_flash_{}", std::process::id()));
            std::fs::create_dir_all(&temp_dir)?;
            let bin_path = temp_dir.join("payload.bin");
            std::fs::write(&bin_path, &bytecode_bytes)?;
            println!(
                "   📦 Compiled embedded IFAE image: {} bytes",
                bytecode_bytes.len()
            );

            // 5. Locate `crates/ifa-firmware-template` and copy payload + build ELF container
            let template_dir = if let Ok(dir) = std::env::var("IFA_FIRMWARE_TEMPLATE_DIR") {
                std::path::PathBuf::from(dir)
            } else {
                let exe_path = std::env::current_exe()?;
                let exe_dir = exe_path.parent().unwrap_or(&exe_path);
                let ws_root = if exe_dir.ends_with("deps") {
                    exe_dir
                        .parent()
                        .and_then(|p| p.parent())
                        .and_then(|p| p.parent())
                        .unwrap_or(exe_dir)
                        .to_path_buf()
                } else {
                    exe_dir
                        .parent()
                        .and_then(|p| p.parent())
                        .unwrap_or(exe_dir)
                        .to_path_buf()
                };
                let candidate = ws_root.join("crates").join("ifa-firmware-template");
                if candidate.join("Cargo.toml").is_file() {
                    candidate
                } else {
                    std::env::current_dir()?
                        .join("crates")
                        .join("ifa-firmware-template")
                }
            };

            let manifest_path = template_dir.join("Cargo.toml");
            if !manifest_path.is_file() {
                let _ = std::fs::remove_dir_all(&temp_dir);
                return Err(color_eyre::eyre::eyre!(
                    "Firmware container template not found at '{}'. Set IFA_FIRMWARE_TEMPLATE_DIR to its path.",
                    manifest_path.display()
                ));
            }

            let build_target_dir = temp_dir.join("firmware_target");
            println!(
                "   🛠️  Building firmware container ELF for '{}' (feature: {})...",
                rust_triple, cargo_feature
            );

            // Pass compiled payload strictly via IFA_BYTECODE_PATH + isolated --target-dir
            // so the workspace source checkout is never mutated.
            let cargo_out = std::process::Command::new("cargo")
                .arg("build")
                .arg("--manifest-path")
                .arg(&manifest_path)
                .arg("--target")
                .arg(rust_triple)
                .arg("--release")
                .arg("--features")
                .arg(format!("embedded_payload,{}", cargo_feature))
                .arg("--target-dir")
                .arg(&build_target_dir)
                .env("IFA_BYTECODE_PATH", &bin_path)
                .output()
                .map_err(|e| {
                    let _ = std::fs::remove_dir_all(&temp_dir);
                    color_eyre::eyre::eyre!(
                        "Failed to invoke cargo to build firmware container: {}",
                        e
                    )
                })?;

            if !cargo_out.status.success() {
                let stderr = String::from_utf8_lossy(&cargo_out.stderr);
                let _ = std::fs::remove_dir_all(&temp_dir);
                if stderr.contains("can't find crate for `core`")
                    || stderr.contains("may not be installed")
                {
                    return Err(color_eyre::eyre::eyre!(
                        "Rust cross-compilation target '{}' is not installed.\n\
                         Install it via: rustup target add {}\n\nCargo stderr:\n{}",
                        rust_triple,
                        rust_triple,
                        stderr.trim()
                    ));
                }
                return Err(color_eyre::eyre::eyre!(
                    "Firmware container build failed for target '{}':\n{}",
                    rust_triple,
                    stderr.trim()
                ));
            }

            let elf_path = build_target_dir
                .join(rust_triple)
                .join("release")
                .join("ifa-firmware-template");
            if !elf_path.is_file() {
                let _ = std::fs::remove_dir_all(&temp_dir);
                return Err(color_eyre::eyre::eyre!(
                    "Expected firmware ELF was not produced at '{}'",
                    elf_path.display()
                ));
            }
            println!("   ✅ Built bare-metal ELF: {}", elf_path.display());

            // 6. Hand generated ELF / image to the appropriate vendor flasher
            let flash_result: color_eyre::Result<()> = match vendor_family {
                "stm32" => {
                    let chip = if target_lower == "stm32" {
                        "STM32F411CEUx"
                    } else {
                        target.as_str()
                    };
                    let mut cmd = std::process::Command::new("probe-rs");
                    cmd.arg("download").arg("--chip").arg(chip).arg(&elf_path);
                    println!("   🚀 Flashing ELF via probe-rs: {:?}", cmd);
                    match cmd.status() {
                        Ok(s) if s.success() => Ok(()),
                        Ok(s) => Err(color_eyre::eyre::eyre!(
                            "probe-rs exited with failure status: {}",
                            s
                        )),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                            Err(color_eyre::eyre::eyre!(
                                "Vendor flashing tool 'probe-rs' not found in PATH (install via `cargo install probe-rs-tools`)."
                            ))
                        }
                        Err(e) => Err(color_eyre::eyre::eyre!("Failed to execute probe-rs: {}", e)),
                    }
                }
                "rp2040" => {
                    let mut cmd = std::process::Command::new("picotool");
                    cmd.arg("load")
                        .arg("-f")
                        .arg("-x")
                        .arg("-t")
                        .arg("elf")
                        .arg(&elf_path);
                    println!("   🚀 Flashing ELF via picotool: {:?}", cmd);
                    match cmd.status() {
                        Ok(s) if s.success() => Ok(()),
                        Ok(s) => Err(color_eyre::eyre::eyre!(
                            "picotool exited with failure status: {}",
                            s
                        )),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                            Err(color_eyre::eyre::eyre!(
                                "Vendor flashing tool 'picotool' not found in PATH (install via Raspberry Pi Pico SDK)."
                            ))
                        }
                        Err(e) => Err(color_eyre::eyre::eyre!("Failed to execute picotool: {}", e)),
                    }
                }
                _ => {
                    // ESP32-C3 / ESP32: convert ELF -> Espressif 0xE9 image via `esptool.py elf2image`, then `write_flash`
                    let esp_chip = if target_lower.contains("c3") || target_lower == "esp32" {
                        "esp32c3"
                    } else {
                        target_lower.as_str()
                    };
                    let esp_img_path = temp_dir.join("firmware.esp.bin");
                    let mut elf2img = std::process::Command::new("esptool.py");
                    elf2img
                        .arg("--chip")
                        .arg(esp_chip)
                        .arg("elf2image")
                        .arg(&elf_path)
                        .arg("-o")
                        .arg(&esp_img_path);
                    println!("   🔧 Converting ELF to Espressif image: {:?}", elf2img);
                    match elf2img.status() {
                        Ok(s) if s.success() => {
                            let mut flash_cmd = std::process::Command::new("esptool.py");
                            flash_cmd.arg("--chip").arg(esp_chip);
                            if let Some(ref p) = port {
                                flash_cmd.arg("--port").arg(p);
                            }
                            flash_cmd.arg("write_flash").arg("0x0").arg(&esp_img_path);
                            println!("   🚀 Flashing image via esptool.py: {:?}", flash_cmd);
                            match flash_cmd.status() {
                                Ok(fs) if fs.success() => Ok(()),
                                Ok(fs) => Err(color_eyre::eyre::eyre!(
                                    "esptool.py write_flash exited with failure status: {}",
                                    fs
                                )),
                                Err(e) => Err(color_eyre::eyre::eyre!(
                                    "Failed to execute esptool.py write_flash: {}",
                                    e
                                )),
                            }
                        }
                        Ok(s) => Err(color_eyre::eyre::eyre!(
                            "esptool.py elf2image exited with failure status: {}",
                            s
                        )),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                            Err(color_eyre::eyre::eyre!(
                                "Vendor flashing tool 'esptool.py' not found in PATH (install via `pip install esptool`)."
                            ))
                        }
                        Err(e) => Err(color_eyre::eyre::eyre!(
                            "Failed to execute esptool.py: {}",
                            e
                        )),
                    }
                }
            };

            let _ = std::fs::remove_dir_all(&temp_dir);
            flash_result?;
            println!("   ✅ Firmware container flashed successfully.");
            Ok(())
        }

        Commands::Sandbox { command } => {
            match command {
                SandboxCommands::Run { file, timeout } => {
                    use std::time::Duration;
                    let mut config =
                        ifa_sandbox::SandboxConfig::new(ifa_sandbox::SecurityProfile::Standard);
                    config.limits.max_execution_time = Duration::from_secs(timeout);

                    let sb = ifa_sandbox::Igbale::new(config);
                    let result = sb.run(&file)?;

                    println!("{}", result.stdout);
                    if !result.stderr.is_empty() {
                        eprintln!("{}", result.stderr);
                    }

                    if result.timed_out {
                        println!("Execution timed out");
                    }
                }
                SandboxCommands::Demo => {
                    ifa_sandbox::igbale_demo();
                }
                SandboxCommands::List => {
                    println!("📋 No active sandbox containers");
                }
            }
            Ok(())
        }

        Commands::Oja { command } => {
            let project_root = std::env::current_dir()?;
            let oja_manager = oja::Oja::new(&project_root);

            match command {
                OjaCommands::Init { name, domain } => {
                    oja_manager.init(&name, &domain)?;
                }
                OjaCommands::Add { url, alias } => {
                    oja_manager.add(&url, alias.as_deref())?;
                }
                OjaCommands::Remove { name } => {
                    oja_manager.remove(&name)?;
                }
                OjaCommands::Build { release } => {
                    oja_manager.build(release)?;
                }
                OjaCommands::Run { args } => {
                    oja_manager.run(&args)?;
                }
                OjaCommands::Test => {
                    oja_manager.test()?;
                }
                OjaCommands::Install => {
                    oja_manager.install()?;
                }
                OjaCommands::List => {
                    oja_manager.list()?;
                }
                OjaCommands::Update => {
                    oja_manager.update()?;
                }
                OjaCommands::Tree => {
                    oja_manager.tree()?;
                }
                OjaCommands::Search { query } => {
                    oja_manager.search(&query)?;
                }
                OjaCommands::Audit => {
                    oja_manager.audit()?;
                }
                OjaCommands::Sign { key } => {
                    oja_manager.sign_lockfile(key.as_deref())?;
                }
                OjaCommands::Upgrade => {
                    oja::update_cli()?;
                }
                OjaCommands::Publish => {
                    oja_manager.publish()?;
                }
            }
            Ok(())
        }

        Commands::Check {
            file,
            target,
            effects,
        } => {
            println!("🔍 Checking syntax of {}...", file.display());
            let cache_manager = cache::CacheManager::new();
            let embedded = target.eq_ignore_ascii_case("embedded");

            // The cache key is the source file: it cannot notice an edit to
            // `ifa.toml`, and it cannot tell a `native` verdict from an
            // `embedded` one. So (a) fail closed for `embedded` before the
            // cache is consulted, and (b) only cache the hosted tier with no
            // manifest to consult.
            let declared = declared_capabilities(&file)?;

            if !embedded
                && !effects
                && declared.is_none()
                && let Some(true) = cache_manager.check_cache("check", &file)
            {
                println!(
                    "✅ No syntax or static analysis errors found in {} (cached)",
                    file.display()
                );
                return Ok(());
            }

            let severity = if embedded {
                ifa_babalawo::Severity::Error
            } else {
                ifa_babalawo::Severity::Warning
            };

            let target_kind = if embedded {
                ifa_types::target::Target::EmbeddedTier0
            } else {
                ifa_types::target::Target::Native
            };

            let source = std::fs::read_to_string(&file).wrap_err("Failed to read file")?;
            match ifa_vm::parse(&source) {
                Ok(program) => {
                    if effects {
                        let base_dir = file.parent().unwrap_or_else(|| Path::new("."));
                        let reqs = ifa_babalawo::infer::infer_requirements_in(&program, base_dir);
                        println!("Inferred effects/capabilities:");
                        if reqs.is_empty() {
                            println!("  (none — pure)");
                        } else {
                            let mut seen = std::collections::BTreeSet::new();
                            for req in &reqs {
                                let label = if req.over_approximated {
                                    format!("{} (over-approximated)", req.capability)
                                } else {
                                    req.capability.to_string()
                                };
                                if seen.insert(label.clone()) {
                                    println!("  - {}", label);
                                }
                            }
                        }
                    }
                    if run_babalawo_with_target(
                        &program,
                        &file,
                        declared.as_ref(),
                        severity,
                        target_kind,
                    )
                    .is_some()
                    {
                        println!(
                            "✅ No syntax or static analysis errors found in {}",
                            file.display()
                        );
                        cache_manager.update_cache("check", &file, true);
                    } else {
                        cache_manager.update_cache("check", &file, false);
                        std::process::exit(1);
                    }
                }
                Err(e) => {
                    cache_manager.update_cache("check", &file, false);
                    eprintln!("❌ Syntax Error: {}", e);
                    std::process::exit(1);
                }
            }
            Ok(())
        }

        Commands::Explain { code, list } => {
            if list || code.is_none() {
                println!("Documented Babalawo diagnostic rules:");
                for rule in ifa_babalawo::all_rule_docs() {
                    println!("  {:<24} {}", rule.code, rule.title);
                }
                if !list && code.is_none() {
                    println!("\nRun 'ifa explain <CODE>' for details and examples.");
                }
                return Ok(());
            }

            let target = code.as_deref().unwrap_or_default();
            let Some(exp) = ifa_babalawo::explain_rule(target) else {
                eprintln!(
                    "Unknown diagnostic rule '{}'. Run 'ifa explain --list' to see available codes.",
                    target
                );
                std::process::exit(1);
            };

            println!("{} — {}", exp.doc.code, exp.doc.title);
            println!("Odù       : {}", exp.odu);
            if let Some(mit) = exp.mitigation {
                println!("Mitigation: {:?}", mit);
            }
            println!("\n{}\n", exp.doc.summary);
            println!("Remedy:\n  {}\n", exp.doc.remedy);
            if let Some(w) = exp.wisdom {
                println!("Wisdom:\n  {}\n", w);
            }
            println!("Example (fails):\n{}\n", exp.doc.example_bad);
            println!("Example (fixed):\n{}", exp.doc.example_good);
            Ok(())
        }

        Commands::Verify {
            witness,
            file,
            verify_key,
        } => {
            let source = std::fs::read_to_string(&file).wrap_err("Failed to read file")?;
            let program = ifa_vm::parse(&source)
                .map_err(|e| color_eyre::eyre::eyre!("Parse error: {}", e))?;
            let bytecode = ifa_vm::Compiler::new(&file.display().to_string())
                .compile(&program)
                .map_err(|e| color_eyre::eyre::eyre!("Compilation error: {}", e))?;
            let (log, expected_head) =
                load_verified_witness(&bytecode, &witness, verify_key.as_deref())?;
            let mut vm = ifa_vm::IfaVM::new().with_witness_replay(log);
            let _ = vm
                .execute_to_completion(&bytecode)
                .map_err(|e| color_eyre::eyre::eyre!("Witness replay error: {}", e))?;
            let verified = vm
                .witness_log()
                .map(|w| w.verify_head(&expected_head))
                .unwrap_or(false);
            if !verified {
                color_eyre::eyre::bail!("Witness verification failed: chain_head mismatch");
            }
            let head_hex: String = expected_head.iter().map(|b| format!("{b:02x}")).collect();
            println!(
                "Verified witness '{}' against '{}' (chain_head={})",
                witness.display(),
                file.display(),
                head_hex
            );
            Ok(())
        }

        Commands::Fmt {
            file,
            check,
            unstable: _,
        } => {
            let source = std::fs::read_to_string(&file).wrap_err("Failed to read file")?;

            use ifa_fmt::{FormatterConfig, format};
            let config = FormatterConfig::default();
            let formatted = format(&source, config);

            if check {
                if source == formatted {
                    println!("✅ Perfect alignment in {}", file.display());
                } else {
                    println!("⚠️ Misaligned lines in {}", file.display());
                    std::process::exit(1);
                }
            } else if source != formatted {
                std::fs::write(&file, formatted).wrap_err("Failed to write formatted file")?;
                println!("✨ Syntactic harmony restored in {}", file.display());
            } else {
                println!("✨ Already formatted.");
            }
            Ok(())
        }

        Commands::Debug { file } => {
            debug_adapter::run_debug_session(file)?;
            Ok(())
        }

        Commands::Lsp => {
            println!("🚀 Starting LSP server...");
            if let Err(e) = lsp::run() {
                eprintln!("LSP Error: {}", e);
                std::process::exit(1);
            }
            Ok(())
        }

        Commands::Repl => {
            use std::io::{self, BufRead, Write};

            println!("╔═══════════════════════════════════════════════════════════════╗");
            println!(
                "║  🔮 Ifá-Lang REPL v{:<5} (VM-backed)                         ║",
                env!("CARGO_PKG_VERSION")
            );
            println!("║  The Yoruba Programming Language                              ║");
            println!("╠═══════════════════════════════════════════════════════════════╣");
            println!("║  Type Ifá-Lang code to execute. Commands:                     ║");
            println!("║  .help    - Show help        .clear - Clear VM state          ║");
            println!("║  .quit    - Exit REPL        .vars  - Show variables          ║");
            println!("╚═══════════════════════════════════════════════════════════════╝");
            println!();

            let repl_anchor = std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join("repl.ifa");
            let mut registry = ifa_std::vm_registry::StdRegistry::new();
            registry.set_capabilities(manifest_or_stdio_caps(&repl_anchor)?);
            let mut vm = ifa_vm::IfaVM::with_file(&repl_anchor).with_registry(Box::new(registry));
            let mut repl_constants = std::collections::HashMap::new();

            let stdin = io::stdin();
            let mut multiline_buffer = String::new();
            let mut in_multiline = false;

            loop {
                // Show prompt
                if in_multiline {
                    print!("... ");
                } else {
                    print!("ifá> ");
                }
                io::stdout().flush().ok();

                // Read input
                let mut line = String::new();
                if stdin.lock().read_line(&mut line).is_err() || line.is_empty() {
                    break;
                }
                let line = line.trim();

                // Handle REPL commands
                match line {
                    ".quit" | ".exit" | ".q" => {
                        println!("👋 Ó dà bọ̀! (Goodbye!)");
                        break;
                    }
                    ".help" | ".h" => {
                        println!("📚 Ifá-Lang REPL Help:");
                        println!("  .help, .h    - Show this help");
                        println!("  .clear, .c   - Clear VM state");
                        println!("  .vars, .v    - Show defined variables");
                        println!("  .quit, .q    - Exit REPL");
                        println!("  .odu         - List Odù domains");
                        continue;
                    }
                    ".clear" | ".c" => {
                        let mut registry = ifa_std::vm_registry::StdRegistry::new();
                        registry.set_capabilities(manifest_or_stdio_caps(&repl_anchor)?);
                        vm = ifa_vm::IfaVM::with_file(&repl_anchor)
                            .with_registry(Box::new(registry));
                        repl_constants = std::collections::HashMap::new();
                        println!("🧹 VM state cleared");
                        continue;
                    }
                    ".vars" | ".v" => {
                        println!("📦 Variables:");
                        let globals = vm.globals();
                        let mut count = 0;
                        for (i, name) in globals.names.iter().enumerate() {
                            if let Some(Some(val)) = globals.values.get(i) {
                                println!("  {} = {:?}", name, val);
                                count += 1;
                            }
                        }
                        if count == 0 {
                            println!("  (no variables defined)");
                        }
                        continue;
                    }
                    ".odu" => {
                        println!("🔢 16 Odù Domains:");
                        println!("  Ọ̀gbè (1111)    - System, CLI");
                        println!("  Ọ̀yẹ̀kú (0000)  - Exit, Sleep");
                        println!("  Ìwòrì (0110)  - Time, Iteration");
                        println!("  Ìrosù (1100)  - Console I/O");
                        println!("  Ọ̀bàrà (1000)  - Math Add/Mul");
                        println!("  Òtúúrúpọ̀n (0010) - Math Sub/Div");
                        println!("  Ìká (0100)    - Strings");
                        println!("  Ọ̀wọ́nrín (0011) - Random");
                        println!("  Ọ̀kànràn (0001) - Errors");
                        println!("  Ògúndá (1110) - Arrays");
                        println!("  Òdí (1001)    - Files/DB");
                        println!("  Ìrẹtẹ̀ (1101)  - Crypto");
                        println!("  Ọ̀sá (0111)    - Concurrency");
                        println!("  Òtúrá (1011)  - Networking");
                        println!("  Ọ̀ṣẹ́ (1010)    - Graphics");
                        println!("  Òfún (0101)   - Permissions");
                        continue;
                    }
                    "" => continue,
                    _ => {}
                }

                // Handle multiline input (braces)
                multiline_buffer.push_str(line);
                multiline_buffer.push('\n');

                // Check for balanced braces
                let open_braces = multiline_buffer.matches('{').count();
                let close_braces = multiline_buffer.matches('}').count();

                if open_braces > close_braces {
                    in_multiline = true;
                    continue;
                }

                in_multiline = false;
                let code = std::mem::take(&mut multiline_buffer);

                // Parse and execute
                match ifa_vm::parse(&code) {
                    Ok(program) => {
                        let compiler =
                            ifa_vm::Compiler::new("repl").with_constants(repl_constants.clone());
                        match compiler.compile_repl(&program) {
                            Ok((bytecode, updated_constants)) => {
                                repl_constants = updated_constants;
                                match vm.execute(&bytecode) {
                                    Ok(result) => {
                                        // Don't print Null results for statements
                                        if !matches!(result, ifa_vm::IfaValue::Null) {
                                            println!("=> {:?}", result);
                                        }
                                    }
                                    Err(e) => {
                                        println!("Runtime Error: {}", e);
                                    }
                                }
                            }
                            Err(e) => {
                                println!("Compilation Error: {}", e);
                            }
                        }
                    }
                    Err(e) => {
                        println!("Parse Error: {}", e);
                    }
                }
            }

            Ok(())
        }

        Commands::Version => {
            println!("╔═══════════════════════════════════════════╗");
            println!(
                "║  Ifá-Lang v{:<5}                          ║",
                env!("CARGO_PKG_VERSION")
            );
            println!("║  The Yoruba Programming Language          ║");
            println!("╠═══════════════════════════════════════════╣");
            println!(
                "║  Platform: {} / {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            println!("║  16 Odù Domains Active                    ║");
            println!("╚═══════════════════════════════════════════╝");
            Ok(())
        }

        Commands::Babalawo {
            path,
            strict,
            format,
            fast,
            taboos,
        } => {
            use ifa_babalawo::{BabalawoConfig, check_program_with_config};
            use ifa_vm::parse;

            println!("babalawo: {}", path.display());
            if fast {
                println!("   (Fast mode enabled: Wisdom generation skipped)");
            }
            println!();

            // Collect files to check
            let files: Vec<PathBuf> = if path.is_dir() {
                std::fs::read_dir(&path)?
                    .filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.extension().map(|e| e == "ifa").unwrap_or(false))
                    .collect()
            } else {
                vec![path.clone()]
            };

            let mut total_errors = 0;
            let mut total_warnings = 0;

            for file in &files {
                let source = std::fs::read_to_string(file)?;
                let filename = file.display().to_string();

                match parse(&source) {
                    Ok(program) => {
                        let mut parsed_taboos = Vec::new();
                        for t in &taboos {
                            if let Some((caller, callee)) = t.split_once(':') {
                                parsed_taboos.push((caller.to_string(), callee.to_string()));
                            } else {
                                println!(
                                    "Warning: invalid taboo format '{}'. Expected 'caller:callee'",
                                    t
                                );
                            }
                        }

                        let config = BabalawoConfig {
                            target: ifa_types::target::Target::Native,
                            include_wisdom: !fast,
                            taboos: parsed_taboos,
                        };
                        let baba = check_program_with_config(&program, &filename, config);
                        total_errors += baba.error_count();
                        total_warnings += baba.warning_count();

                        // Output based on format
                        match format.as_str() {
                            "json" => print!("{}", baba.format_json()),
                            "compact" => print!("{}", baba.format_compact()),
                            "verbose" => {
                                let mut v = ifa_babalawo::Babalawo::new().verbose();
                                v.diagnostics = baba.diagnostics.clone();
                                print!("{}", v.format());
                            }
                            _ => print!("{}", baba.format()),
                        }
                    }
                    Err(e) => {
                        println!("error[Parse] {}:1:1", filename);
                        println!("  {}", e);
                        total_errors += 1;
                    }
                }
            }

            if strict && total_warnings > 0 {
                total_errors += total_warnings;
            }

            println!();
            println!(
                "{} error{}, {} warning{}. Àṣẹ!",
                total_errors,
                if total_errors == 1 { "" } else { "s" },
                total_warnings,
                if total_warnings == 1 { "" } else { "s" }
            );

            if total_errors > 0 {
                std::process::exit(1);
            }

            Ok(())
        }

        Commands::Doc { input, output } => {
            println!("📚 Generating documentation...");
            println!("   Input:  {}", input.display());
            println!("   Output: {}", output.display());
            println!();

            docgen::generate_docs(&input, &output)?;

            println!();
            println!("Documentation generated successfully!");
            println!(
                "   Open {}/index.html in a browser to view.",
                output.display()
            );

            Ok(())
        }

        Commands::Test {
            path,
            verbose,
            coverage,
        } => run_tests_command(path, verbose, coverage),

        Commands::Deploy { path } => {
            deploy::scan_and_generate(&path)?;
            Ok(())
        }

        Commands::SelfUpdate => {
            println!("🔄 Checking for updates...");
            let exe_path =
                std::env::current_exe().wrap_err("Failed to get current executable path")?;
            let canonical_exe = std::fs::canonicalize(&exe_path).unwrap_or(exe_path);

            // The executable is typically in <install_dir>/bin/ifa(.exe)
            // We need to pass <install_dir> to the installer core.
            let install_dir = canonical_exe
                .parent() // -> /bin
                .and_then(|p| p.parent()) // -> /install_dir
                .ok_or_else(|| {
                    color_eyre::eyre::eyre!(
                        "Could not determine installation directory from {}",
                        canonical_exe.display()
                    )
                })?;

            match ifa_installer_core::install::self_update(install_dir) {
                Ok(_) => {
                    println!("✅ Update complete.");
                }
                Err(e) => {
                    eprintln!("❌ Update failed: {}", e);
                    std::process::exit(1);
                }
            }
            Ok(())
        }
    }
}

pub(crate) fn run_tests_command(
    path: Option<PathBuf>,
    verbose: bool,
    coverage: bool,
) -> Result<()> {
    use ifa_vm::parse;

    println!("idanwo: Running tests...");
    println!();

    let start_dir = path.unwrap_or_else(|| PathBuf::from("."));
    let test_files: Vec<PathBuf> = walkdir(&start_dir)
        .into_iter()
        .filter(|p| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            (name.ends_with("_test.ifa") || name.starts_with("test_")) && name.ends_with(".ifa")
        })
        .collect();

    if test_files.is_empty() {
        println!("No test files found.");
        return Ok(());
    }

    println!(
        "Found {} test file{}",
        test_files.len(),
        if test_files.len() == 1 { "" } else { "s" }
    );
    println!();

    let mut passed = 0;
    let mut failed = 0;
    let mut total_lines_covered: usize = 0;
    let mut total_lines_all: usize = 0;
    let start = std::time::Instant::now();

    for file in &test_files {
        let name = file.display().to_string();
        print!("  {} ... ", name);

        let source = match std::fs::read_to_string(file) {
            Ok(s) => s,
            Err(e) => {
                println!("FAIL (read error: {})", e);
                failed += 1;
                continue;
            }
        };

        match parse(&source) {
            Ok(program) => {
                // 5-Layer Integrity Defence
                let Some(lint_ctx) = run_babalawo(&program, file) else {
                    println!("FAIL (Babalawo)");
                    failed += 1;
                    continue;
                };

                let compiler = ifa_vm::Compiler::new(&name)
                    .with_moved_spans(lint_ctx.move_tracker.moved_spans().clone());
                match compiler.compile(&program) {
                    Ok(bytecode) => {
                        let mut registry = ifa_std::vm_registry::StdRegistry::new();
                        let caps = match manifest_or_stdio_caps(file) {
                            Ok(c) => c,
                            Err(e) => {
                                println!("FAIL (manifest): {}", e);
                                failed += 1;
                                continue;
                            }
                        };
                        registry.set_capabilities(caps);

                        let expects: Vec<String> = source
                            .lines()
                            .filter_map(|line| {
                                let trimmed = line.trim();
                                trimmed
                                    .strip_prefix("# expect:")
                                    .or_else(|| trimmed.strip_prefix("// # expect:"))
                                    .map(|s| s.trim().to_string())
                            })
                            .collect();

                        let mut vm =
                            ifa_vm::IfaVM::with_file(file).with_registry(Box::new(registry));
                        if coverage {
                            vm.enable_coverage();
                        }
                        let exec_res = vm.execute(&bytecode);
                        if coverage && let Some(cov) = vm.coverage_lines() {
                            let file_lines = source.lines().count().max(1);
                            total_lines_covered += cov.len();
                            total_lines_all += file_lines;
                            if verbose {
                                print!("[{}/{} lines] ", cov.len(), file_lines);
                            }
                        }
                        match exec_res {
                            Ok(_) => {
                                if expects.is_empty() {
                                    println!("ok");
                                    passed += 1;
                                } else {
                                    let captured: Vec<String> = vm
                                        .opon
                                        .get_history()
                                        .into_iter()
                                        .filter(|e| {
                                            e.spirit == "Ìrosù" && e.action.starts_with("fọ̀")
                                        })
                                        .map(|e| e.value)
                                        .collect();
                                    let output = captured.join("\n");
                                    let missing: Vec<&String> = expects
                                        .iter()
                                        .filter(|exp| !output.contains(exp.as_str()))
                                        .collect();
                                    if missing.is_empty() {
                                        println!("ok");
                                        passed += 1;
                                    } else {
                                        println!("FAIL (expectation mismatch)");
                                        if verbose {
                                            println!("    expected: {:?}", missing);
                                            println!("    got:\n{}", output);
                                        }
                                        failed += 1;
                                    }
                                }
                            }
                            Err(e) => {
                                let err_str = e.to_string();
                                if !expects.is_empty()
                                    && expects.iter().all(|exp| err_str.contains(exp.as_str()))
                                {
                                    println!("ok (expected error)");
                                    passed += 1;
                                } else {
                                    println!("FAIL");
                                    if verbose {
                                        println!("    {}", e);
                                    }
                                    failed += 1;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        println!("FAIL (compile)");
                        if verbose {
                            println!("    {}", e);
                        }
                        failed += 1;
                    }
                }
            }
            Err(e) => {
                println!("FAIL (parse)");
                if verbose {
                    println!("    {}", e);
                }
                failed += 1;
            }
        }
    }

    let duration = start.elapsed();
    println!();
    println!("---");
    if failed == 0 {
        println!("{} tests passed in {:.2?}", passed, duration);
    } else {
        println!("✗ {} passed, {} failed in {:.2?}", passed, failed, duration);
    }
    if coverage && total_lines_all > 0 {
        let pct = (total_lines_covered as f64 / total_lines_all as f64) * 100.0;
        println!(
            "Coverage: {}/{} lines executed ({:.1}%)",
            total_lines_covered, total_lines_all, pct
        );
    }

    if failed > 0 {
        return Err(color_eyre::eyre::eyre!("{} test(s) failed", failed));
    }

    Ok(())
}

/// Walk directory recursively
fn walkdir(dir: &PathBuf) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if dir.is_file() {
        files.push(dir.clone());
    } else if dir.is_dir()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.is_dir() {
                files.extend(walkdir(&path));
            } else {
                files.push(path);
            }
        }
    }
    files
}
