//! Volume II — The Language Reference generator & drift test.
//!
//! Generates and verifies `docs/book/vol2/*.html` directly from crate sources:
//! - `crates/ifa-parser/src/grammar.pest` (keywords, operators, sectioned grammar)
//! - `ifa_types::odu_metadata::ODU_METHODS` (16 canonical Odù domains)
//! - `ifa_babalawo::diagnose::all_rule_docs()` + `explain_rule()` (diagnostic index)
//! - `ifa_bytecode::OpCode` (opcodes + stack effects)
//! - `ifa_bytecode::TargetProfile` + `ifa_bytecode::embedded` (profiles & EmbeddedOpCode)
//! - `ifa_types::capability::Ofun` (capabilities) and the `[features]` tables of the crates
//! - `ifa --help` and subcommand `--help` (CLI reference, cross-platform normalized)
//! - `tests/book_examples/vol2/*.ifa`, executed through `ifa run` for real console output
//!
//! Run with `IFA_UPDATE_VOL2=1` to write/update `docs/book/vol2/*.html`.
//! Without it, this test verifies all content invariants and fails on any drift.

use ifa_babalawo::{Mitigation, all_rule_docs, explain_rule};
use ifa_bytecode::OpCode;
use ifa_bytecode::TargetProfile;
use ifa_bytecode::embedded::{
    EMBEDDED_HEADER_LEN, EMBEDDED_MAGIC, EMBEDDED_VERSION, EmbeddedGrant, EmbeddedOpCode,
};
use ifa_types::capability::Ofun;
use ifa_types::domain::OduDomain;
use ifa_types::odu_metadata::{ODU_METHODS, effect_bits, method_effect_mask_by_id};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("workspace root must resolve from crates/ifa-cli")
}

fn ifa_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_ifa"))
}

/// Walk `crates/**/*.rs` and assert that a documented literal (environment
/// variable, manifest file name, …) still appears in the sources.
///
/// This is what keeps Appendix A honest: a name that only exists in this
/// generator — the way `dist.toml` once did — fails the test instead of
/// shipping as a claim.
fn assert_documented_in_crates(literal: &str) {
    fn walk(dir: &Path, needle: &str, found: &mut bool) {
        if *found {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, needle, found);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs")
                && let Ok(text) = fs::read_to_string(&path)
                && text.contains(needle)
            {
                *found = true;
                return;
            }
        }
    }

    let mut found = false;
    walk(&workspace_root().join("crates"), literal, &mut found);
    assert!(
        found,
        "documented literal `{literal}` no longer appears in any crates/**/*.rs — \
         the Vol II page documenting it is stale"
    );
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

/// Pull the program's own stdout out of an `ifa run` capture.
///
/// The banner and the Babalawo report land on stderr, so stdout is normally just
/// the program's output; the `---` guard keeps this correct if that ever changes.
fn program_output(raw: &str) -> String {
    let lines: Vec<&str> = raw.lines().collect();
    let start = match lines.iter().position(|l| l.trim() == "---") {
        Some(i) => i + 1,
        None => return raw.trim().to_string(),
    };
    let end = lines[start..]
        .iter()
        .position(|l| l.trim() == "---")
        .map(|i| i + start)
        .unwrap_or(lines.len());
    lines[start..end].join("\n").trim().to_string()
}

/// Render a chapter example straight from a `tests/book_examples/vol2` fixture:
/// the code block is the file on disk, and the console block is the stdout that
/// `ifa run` produced for it during this test run.
///
/// The fixture's own `# expect:` lines are compared against that stdout, so the
/// page, the fixture and the VM can never disagree.
fn fixture_snippet(fixture: &str, note: &str) -> String {
    let root = workspace_root();
    let rel = format!("tests/book_examples/vol2/{fixture}");
    let path = root.join(&rel);
    let source = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("fixture {rel} must be readable: {e}"))
        .replace("\r\n", "\n");

    let output = Command::new(ifa_binary())
        .arg("run")
        .arg(&rel)
        .current_dir(&root)
        .env("RUST_LOG", "error")
        .output()
        .unwrap_or_else(|e| panic!("failed to spawn `ifa run {rel}`: {e}"));
    assert!(
        output.status.success(),
        "`ifa run {rel}` failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = program_output(&String::from_utf8_lossy(&output.stdout));

    let expected: Vec<&str> = source
        .lines()
        .filter_map(|l| l.trim().strip_prefix("# expect:").map(|s| s.trim()))
        .collect();
    assert!(
        !expected.is_empty(),
        "{rel} must carry # expect: directives"
    );
    assert_eq!(
        expected.join("\n"),
        stdout,
        "{rel}: the # expect: lines must equal `ifa run` stdout"
    );

    format!(
        r#"            <div class="code-example">
                <div class="code-header"><span class="code-title">{fixture}</span></div>
                <pre><code>{}</code></pre>
            </div>
            <div class="output">
                <div class="output-label">$ ifa run {rel} — stdout:</div>
                <code>{}</code>
            </div>
            <p class="source">{}</p>"#,
        escape_html(&source),
        escape_html(&stdout),
        escape_html(note),
    )
}

#[allow(clippy::too_many_arguments)]
fn render_page(
    title: &str,
    description: &str,
    terminal_title: &str,
    heading: &str,
    subtitle: &str,
    body_html: &str,
    prev: Option<(&str, &str)>,
    next: Option<(&str, &str)>,
) -> String {
    let prev_link = match prev {
        Some((href, label)) => format!(r#"<a href="{href}">← {label}</a>"#),
        None => r#"<a href="index.html">← Volume II</a>"#.to_string(),
    };
    let next_link = match next {
        Some((href, label)) => format!(r#"<a href="{href}">{label} →</a>"#),
        None => r#"<a href="../vol3/index.html">Volume III →</a>"#.to_string(),
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="en">

<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>{title} — The Ifá-Lang Book</title>
    <meta name="description" content="{description}">
    <link rel="stylesheet" href="../../js/common.css">
    <style>
        .section-header {{ color: var(--amber); font-size: 1.1rem; margin: 2rem 0 0.5rem; border-bottom: 1px solid var(--border); padding-bottom: 0.3rem; }}
        .maturity {{ display: inline-block; font-size: 0.65rem; padding: 0.08rem 0.45rem; border-radius: 999px; border: 1px solid var(--border); color: var(--text-dim); vertical-align: middle; margin-left: 0.4rem; }}
        .maturity.stable {{ color: var(--green); border-color: var(--green); }}
        .maturity.experimental {{ color: var(--amber); border-color: var(--amber); }}
        .book-meta {{ color: var(--text-dim); font-size: 0.8rem; border-top: 1px solid var(--border); margin-top: 3rem; padding-top: 1rem; }}
        .source {{ color: var(--text-dim); font-size: 0.75rem; }}
        .chapter-nav {{ display: flex; justify-content: space-between; gap: 1rem; margin-top: 2rem; }}
        .chapter-nav a {{ color: var(--green); text-decoration: none; }}
        .field-table {{ width: 100%; border-collapse: collapse; font-size: 0.8rem; margin: 1rem 0; }}
        .field-table th {{ text-align: left; color: var(--green); border-bottom: 1px solid var(--border); padding: 0.4rem 0.6rem; }}
        .field-table td {{ padding: 0.4rem 0.6rem; border-bottom: 1px solid var(--border); vertical-align: top; }}
        .field-table td:first-child {{ color: var(--amber); font-weight: 500; }}
        .banner {{ border-left: 3px solid var(--green); background: var(--bg-code); padding: 0.75rem 1rem; margin: 1rem 0; font-size: 0.85rem; }}
        .diag-card {{ border: 1px solid var(--border); padding: 0.8rem 1rem; margin: 1rem 0; }}
        .diag-card h3 {{ margin: 0 0 0.3rem 0; color: var(--amber); font-size: 0.95rem; }}
        .toc-pills {{ display: flex; flex-wrap: wrap; gap: 0.4rem; margin: 1rem 0; }}
        .toc-pills a {{ font-size: 0.78rem; padding: 0.2rem 0.55rem; border: 1px solid var(--border); color: var(--green); text-decoration: none; border-radius: 4px; }}
        .toc-pills a:hover {{ border-color: var(--green); }}
    </style>
</head>

<body>
    <div id="nav-placeholder"></div>
    <div class="breadcrumbs">
        <div class="breadcrumbs-container">
            <ul class="breadcrumb-list"></ul>
        </div>
    </div>

    <div class="container">
        <div class="terminal-header"><span class="terminal-dot red"></span><span class="terminal-dot yellow"></span><span class="terminal-dot green"></span><span class="terminal-title">{terminal_title}</span></div>
        <div class="terminal-body">
            <header>
                <h1>{heading}</h1>
                <p class="subtitle">{subtitle}</p>
            </header>

            <div class="banner">
                <strong>Generated from source.</strong> Verified by <code>cargo test -p ifa-cli --test vol2_reference</code>.
            </div>

{body_html}

            <div class="chapter-nav">
                {prev_link}
                {next_link}
            </div>

            <footer class="book-meta">
                <p>Tested against Ifá-Lang <strong>1.3.1</strong> · bytecode format <strong>v{bytecode_version}</strong> · <a href="../index.html">The Ifá-Lang Book</a></p>
            </footer>
        </div>
    </div>
    <script src="../../js/nav.js"></script>
    <script src="../../js/common.js"></script>
    <script type="module" src="../../js/runner.js"></script>
</body>

</html>
"#,
        title = escape_html(title),
        description = escape_html(description),
        terminal_title = escape_html(terminal_title),
        heading = escape_html(heading),
        subtitle = escape_html(subtitle),
        bytecode_version = ifa_bytecode::format::VERSION,
    )
}

fn extract_quoted_literals(rhs: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = rhs.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            let mut s = String::new();
            while let Some(inner) = chars.next() {
                if inner == '\\' {
                    if let Some(esc) = chars.next() {
                        s.push(esc);
                    }
                } else if inner == '"' {
                    break;
                } else {
                    s.push(inner);
                }
            }
            if !s.is_empty() {
                out.push(s);
            }
        }
    }
    out
}

fn count_braces_outside_literals(line: &str) -> (i32, i32) {
    let mut opens = 0i32;
    let mut closes = 0i32;
    let mut chars = line.chars().peekable();
    let mut in_double = false;
    let mut in_single = false;
    while let Some(c) = chars.next() {
        if in_double {
            if c == '\\' {
                let _ = chars.next();
            } else if c == '"' {
                in_double = false;
            }
        } else if in_single {
            if c == '\\' {
                let _ = chars.next();
            } else if c == '\'' {
                in_single = false;
            }
        } else if c == '/' && chars.peek() == Some(&'/') {
            break;
        } else if c == '"' {
            in_double = true;
        } else if c == '\'' {
            in_single = true;
        } else if c == '{' {
            opens += 1;
        } else if c == '}' {
            closes += 1;
        }
    }
    (opens, closes)
}

fn parse_pest_rules(grammar: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut current_name: Option<String> = None;
    let mut current_rhs = String::new();
    let mut brace_depth: i32 = 0;

    for line in grammar.lines() {
        let trimmed = line.trim();
        if current_name.is_none() {
            if trimmed.starts_with("//") || trimmed.is_empty() {
                continue;
            }
            if let Some(eq_idx) = trimmed.find('=') {
                let lhs = trimmed[..eq_idx].trim();
                if lhs.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    let rhs = trimmed[eq_idx + 1..].trim();
                    let (opens, closes) = count_braces_outside_literals(rhs);
                    brace_depth = opens - closes;
                    current_rhs.clear();
                    current_rhs.push_str(rhs);
                    if brace_depth <= 0 && closes > 0 {
                        map.insert(lhs.to_string(), current_rhs.clone());
                        current_rhs.clear();
                    } else {
                        current_name = Some(lhs.to_string());
                    }
                }
            }
        } else {
            let (opens, closes) = count_braces_outside_literals(trimmed);
            brace_depth += opens - closes;
            current_rhs.push('\n');
            current_rhs.push_str(trimmed);
            if brace_depth <= 0 {
                if let Some(name) = current_name.take() {
                    map.insert(name, current_rhs.clone());
                }
                current_rhs.clear();
            }
        }
    }
    map
}

fn build_ch28_keywords(rules: &BTreeMap<String, String>) -> String {
    let keyword_rules = [
        ("var_kw", "Variable declaration"),
        ("const_kw", "Constant declaration"),
        ("ese_kw", "Function declaration"),
        ("pada / return_kw", "Return from function"),
        ("if_kw", "Conditional branch"),
        ("else_kw", "Fallback branch"),
        ("while_kw", "While loop"),
        ("for_kw", "For loop"),
        ("in_kw", "Loop iterator binding"),
        ("break_kw", "Exit loop"),
        ("continue_kw", "Next loop iteration"),
        ("match_kw", "Pattern match"),
        ("enum_kw", "Enum definition"),
        ("iwa_kw", "Protocol / interface definition"),
        ("ase_kw", "Block terminator"),
        ("import_kw", "Import module/symbol"),
        ("from_kw", "Import source"),
        ("public_mod", "Public visibility"),
        ("async_kw", "Async function modifier"),
        ("await_kw", "Await future"),
        ("iranti_kw", "Memoize modifier"),
        ("move_kw", "Explicit ownership transfer"),
        ("iso_kw", "Isolated actor/context"),
        ("try_kw", "Try block"),
        ("catch_kw", "Catch block"),
        ("throw_kw", "Throw error"),
        ("defer_kw", "LIFO cleanup"),
        ("boolean", "Boolean literals"),
        ("nil", "Null literal"),
    ];

    let mut rows = String::new();
    for (rule_label, role) in keyword_rules {
        let key = if rule_label == "pada / return_kw" {
            "return_kw"
        } else {
            rule_label
        };
        if let Some(rhs) = rules.get(key) {
            let lits = extract_quoted_literals(rhs);
            let joined = lits
                .iter()
                .map(|l| format!("<code>{}</code>", escape_html(l)))
                .collect::<Vec<_>>()
                .join(", ");
            rows.push_str(&format!(
                "<tr><td><code>{}</code></td><td>{}</td><td>{}</td></tr>\n",
                escape_html(key),
                escape_html(role),
                joined
            ));
        }
    }

    let odu_lits = rules
        .get("odu_name")
        .map(|rhs| extract_quoted_literals(rhs))
        .unwrap_or_default();
    assert!(
        !odu_lits.is_empty(),
        "grammar.pest must define odu_name literals"
    );
    let odu_list = odu_lits
        .iter()
        .map(|l| format!("<code>{}</code>", escape_html(l)))
        .collect::<Vec<_>>()
        .join(", ");

    let example = fixture_snippet(
        "ch28-keywords.ifa",
        "Fixture: tests/book_examples/vol2/ch28-keywords.ifa — Yorùbá bindings (`ayanmo`, `loruko`) and a `ti` conditional; prints `10`.",
    );

    let body = format!(
        r#"            <h2 class="section-header" id="table">28.1 Bilingual Keyword Table</h2>
            <p>
                Extracted directly from <code>crates/ifa-parser/src/grammar.pest</code>.
                Ifá-Lang lists explicit toned, untoned, and plain-ASCII spellings rather than folding diacritics automatically.
            </p>
            <table class="field-table" data-no-switch>
                <tr><th>Grammar Rule</th><th>Role</th><th>Accepted Spellings</th></tr>
                {rows}
            </table>

            <h2 class="section-header" id="example">28.2 Example</h2>
{example}

            <h2 class="section-header" id="odu-names">28.3 Reserved Odù &amp; Infrastructure Names</h2>
            <p data-no-switch>{odu_list}</p>

            <h2 class="section-header" id="traps">28.4 Beginner Notes &amp; Contextual Traps</h2>
            <p>
                Ifá-Lang lets you write keywords in Yorùbá or English (or mix both in the same file).
                Watch out for three common beginner traps:
            </p>
            <ul>
                <li><strong><code>yan</code> vs <code>yàn</code>/<code>match</code>:</strong> Plain ASCII <code>yan</code> is <code>Ogunda.filter</code>, whereas pattern matching requires <code>yàn</code>, <code>yán</code>, or <code>match</code>.</li>
                <li><strong><code>tenumo</code> is a statement:</strong> Write <code>tenumo cond, "msg";</code> without parentheses around the arguments.</li>
                <li><strong>Contextual names:</strong> Avoid naming variables after Odù domains (<code>Irosu</code>, <code>Odi</code>, <code>Obara</code>) or keywords.</li>
            </ul>
            <p class="source">Source: crates/ifa-parser/src/grammar.pest</p>"#
    );

    render_page(
        "28. Keyword Reference",
        "All Yoruba and English keywords accepted by the Ifá-Lang parser.",
        "ch28-keywords.ifa",
        "28. Keyword Reference",
        "Every toned, untoned, and English keyword rule from grammar.pest",
        &body,
        Some(("index.html", "Volume II")),
        Some(("ch29-operators.html", "29. Operator Reference")),
    )
}

fn build_ch29_operators(rules: &BTreeMap<String, String>) -> String {
    let op_rules = [
        ("pow_op", "Exponentiation (highest binary)", "Right"),
        (
            "unary_op",
            "Unary sign, logical not, address-of, deref",
            "Right",
        ),
        ("mul_op / div_op / mod_op", "Multiplicative", "Left"),
        ("add_op / sub_op", "Additive / string concatenation", "Left"),
        ("shl_op / shr_op", "Bitwise shift (<<, >>)", "Left"),
        ("bit_and_op", "Bitwise AND (&)", "Left"),
        ("bit_xor_op", "Bitwise XOR (^)", "Left"),
        ("bit_or_op", "Bitwise OR (|)", "Left"),
        ("comp_op", "Comparison", "Left"),
        ("and_op", "Logical AND (&&, ati, and)", "Left"),
        ("or_op", "Logical OR (||, tabi, or)", "Left"),
        ("null_coalesce_op", "Null coalescing (??)", "Left"),
        ("chain_op", "Member / optional chain (., ?.)", "Left"),
    ];

    let mut rows = String::new();
    for (label, desc, assoc) in op_rules {
        let mut lits = Vec::new();
        for part in label.split('/').map(|p| p.trim()) {
            if let Some(rhs) = rules.get(part) {
                lits.extend(extract_quoted_literals(rhs));
            }
        }
        let tokens = if lits.is_empty() {
            "<em>see grammar</em>".to_string()
        } else {
            lits.iter()
                .map(|l| format!("<code>{}</code>", escape_html(l)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        rows.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
            escape_html(label),
            tokens,
            escape_html(assoc),
            escape_html(desc)
        ));
    }

    let example = fixture_snippet(
        "ch29-operators.ifa",
        "Fixture: tests/book_examples/vol2/ch29-operators.ifa — `2 ** 3 + 4 * 5` evaluates to `28`, then `a > 10 ati otito` is `true`.",
    );

    let body = format!(
        r#"            <h2 class="section-header" id="precedence">29.1 Operator Precedence &amp; Tokens</h2>
            <table class="field-table" data-no-switch>
                <tr><th>Rule</th><th>Tokens</th><th>Associativity</th><th>Meaning</th></tr>
                {rows}
            </table>

            <h2 class="section-header" id="example">29.2 Example</h2>
{example}

            <h2 class="section-header" id="unsupported">29.3 Explicitly Unsupported Operators</h2>
            <ul>
                <li><code>++</code> and <code>--</code> — use <code>x = x + 1</code> or <code>x += 1</code>.</li>
                <li>C-style ternary <code>cond ? a : b</code> — use <code>ti cond {{ a }} bibẹkọ {{ b }}</code>.</li>
            </ul>

            <h2 class="section-header" id="eval-notes">29.4 Evaluation Order &amp; Beginner Notes</h2>
            <ul>
                <li><strong>Short-circuiting:</strong> <code>&amp;&amp;</code> (<code>ati</code>/<code>and</code>) and <code>||</code> (<code>tabi</code>/<code>or</code>) skip evaluating the right-hand side once the result is determined.</li>
                <li><strong>String concatenation:</strong> <code>+</code> concatenates strings and coerces <code>Int</code>/<code>Bool</code>/<code>Null</code> when paired with a string (<code>"x=" + 42</code>).</li>
                <li><strong>Division by zero:</strong> Fails at runtime on <code>IfaVM</code> with an error (exit <code>1</code>).</li>
            </ul>
            <p class="source">Source: crates/ifa-parser/src/grammar.pest</p>"#
    );

    render_page(
        "29. Operator Reference",
        "Operators, precedence, associativity, and unsupported syntax in Ifá-Lang.",
        "ch29-operators.ifa",
        "29. Operator Reference",
        "Precedence, tokens, and what the grammar deliberately omits",
        &body,
        Some(("ch28-keywords.html", "28. Keyword Reference")),
        Some(("ch30-stdlib-odu.html", "30. Standard Library by Odù")),
    )
}

fn format_effect_mask(mask: u16) -> String {
    if mask == 0 {
        return "<code>Pure</code>".to_string();
    }
    let flags = [
        (effect_bits::READ, "Read"),
        (effect_bits::WRITE, "Write"),
        (effect_bits::DELETE, "Delete"),
        (effect_bits::NET_OUT, "NetOut"),
        (effect_bits::NET_LISTEN, "NetListen"),
        (effect_bits::SPAWN, "Spawn"),
        (effect_bits::TIME, "Time"),
        (effect_bits::RANDOM, "Random"),
        (effect_bits::CRYPTO, "Crypto"),
        (effect_bits::BLOCKING, "Blocking"),
        (effect_bits::FFI, "FFI"),
        (effect_bits::UI, "UI"),
        (effect_bits::CAPABILITY, "Capability"),
    ];
    let parts: Vec<String> = flags
        .iter()
        .filter(|(bit, _)| mask & bit != 0)
        .map(|(_, label)| format!("<code>{label}</code>"))
        .collect();
    if parts.is_empty() {
        format!("<code>0x{mask:04X}</code>")
    } else {
        parts.join(", ")
    }
}

fn odu_domain_summary(domain: OduDomain) -> (&'static str, &'static str) {
    match domain {
        OduDomain::Ogbe => (
            "System / Lifecycle",
            "Pure metadata for `bere`/`args`; `env`/`cwd` require `--allow-env` / `--allow-read`.",
        ),
        OduDomain::Oyeku => (
            "Exit / Sleep",
            "Process lifecycle and timed sleep (`TIME | BLOCKING`); no file or network capability required.",
        ),
        OduDomain::Iwori => (
            "Time / DateTime",
            "Clock and timestamp queries (`TIME`); no file or network capability required.",
        ),
        OduDomain::Odi => (
            "Files / Filesystem I/O",
            "File reads require `--allow-read`, writes/deletes require `--allow-write`; path helpers are pure.",
        ),
        OduDomain::Irosu => (
            "Console / Stdio",
            "Terminal output and input (`Stdio`); enabled by default on the CLI.",
        ),
        OduDomain::Owonrin => (
            "Random / UUID",
            "Random numbers, shuffling, and UUIDs (`Random`, `--allow-random`).",
        ),
        OduDomain::Obara => (
            "Math / BigInt (Add, Mul)",
            "Pure arithmetic, trigonometry, and BigInt math; no host capability required.",
        ),
        OduDomain::Okanran => (
            "Errors / Assertions",
            "Pure runtime checks, assertions, and error throwing; no host capability required.",
        ),
        OduDomain::Ogunda => (
            "Collections / Process",
            "List and map operations are pure; subprocesses (`sise`, `bere`) require `--allow-execute`.",
        ),
        OduDomain::Osa => (
            "Concurrency / Actors",
            "Async tasks, channels, locks, and isolated actors (`SPAWN | TIME | BLOCKING`).",
        ),
        OduDomain::Ika => (
            "Strings / JSON / Regex",
            "Pure string, JSON, CSV, regex, and rope operations; no host capability required.",
        ),
        OduDomain::Oturupon => (
            "Math (Sub, Div)",
            "Pure checked and decimal subtraction, division, and remainder operations; no host capability required.",
        ),
        OduDomain::Otura => (
            "Networking / HTTP",
            "HTTP requests and sockets require `--allow-network` (`Ofun::Network`).",
        ),
        OduDomain::Irete => (
            "Cryptography / Compression",
            "Hashing, AEAD encryption, Ed25519 signing, and KDF (`--allow-crypto`).",
        ),
        OduDomain::Ose => (
            "Graphics / TUI",
            "Terminal UI rendering and input (`UI`); requires `--features tui`.",
        ),
        OduDomain::Ofun => (
            "Capabilities / Reflection",
            "Runtime type reflection and capability inspection (`CAPABILITY`).",
        ),
        OduDomain::Coop => (
            "Wasm FFI Bridge",
            "External Wasm module loading and calls (`Bridge` / `--allow-bridge`).",
        ),
        OduDomain::Opele => (
            "Reserved: Compound Odù",
            "Reserved pseudo-domain; no dispatch surface.",
        ),
    }
}

fn build_ch30_stdlib_odu() -> String {
    let mut pills = String::new();
    let mut sections = String::new();
    let mut total_methods = 0usize;

    for (domain, methods) in ODU_METHODS {
        total_methods += methods.len();
        let name = format!("{domain:?}");
        let id = slugify(&name);
        let (english_alias, cap_note) = odu_domain_summary(*domain);
        pills.push_str(&format!(r##"<a href="#{id}">{name}</a>"##));

        let mut rows = String::new();
        for m in *methods {
            let aliases = m
                .aliases
                .iter()
                .map(|a| format!("<code>{}</code>", escape_html(a)))
                .collect::<Vec<_>>()
                .join(", ");
            let domain_id = (m.method_id >> 8) as u8;
            let local_id = m.method_id & 0x00FF;
            let effects = format_effect_mask(method_effect_mask_by_id(domain_id, local_id));
            rows.push_str(&format!(
                "<tr><td><code>0x{:04X}</code></td><td><code>{}</code></td><td><code>{}</code></td><td>{}</td><td>{}</td></tr>\n",
                m.method_id,
                escape_html(m.yoruba),
                escape_html(m.english),
                effects,
                aliases
            ));
        }
        let domain_link = if domain.binary().is_some() {
            format!(r#" · <a href="../../domains/{id}.html">Domain guide →</a>"#)
        } else {
            String::new()
        };
        let bin_prefix = match domain.binary() {
            Some(bits) => format!("<code>{bits:04b}</code> "),
            None => String::new(),
        };
        sections.push_str(&format!(
            r#"            <h2 class="section-header" id="{id}">{bin_prefix}{name} — {} ({} methods)</h2>
            <p class="source">{}{domain_link}</p>
            <table class="field-table" data-no-switch>
                <tr><th>ID</th><th>Yorùbá</th><th>English</th><th>Effects</th><th>All Aliases</th></tr>
                {rows}
            </table>
"#,
            escape_html(english_alias),
            methods.len(),
            escape_html(cap_note),
        ));
    }

    assert!(total_methods > 0, "ODU_METHODS must not be empty");

    let example = fixture_snippet(
        "ch30-stdlib-odu.ifa",
        "Fixture: tests/book_examples/vol2/ch30-stdlib-odu.ifa — a string through `Irosu.fo` and `Ogunda.len` over a list literal.",
    );

    let body = format!(
        r#"            <p>
                Generated directly from <code>ifa_types::odu_metadata::ODU_METHODS</code>:
                <strong>{}</strong> domains, <strong>{total_methods}</strong> registered methods.
            </p>
            <div class="toc-pills">{pills}</div>
{example}
{sections}
            <p class="source">Source: crates/ifa-types/src/odu_metadata.rs</p>"#,
        ODU_METHODS.len()
    );

    render_page(
        "30. Standard Library by Odù",
        "Complete generated method table for all 16 Odù domains.",
        "ch30-stdlib-odu.ifa",
        "30. Standard Library by Odù",
        "Every method ID, Yorùbá name, English name, and alias from ODU_METHODS",
        &body,
        Some(("ch29-operators.html", "29. Operator Reference")),
        Some((
            "ch31-builtins-and-types.html",
            "31. Built-ins and Runtime Types",
        )),
    )
}

fn build_ch31_builtins_and_types() -> String {
    let example = fixture_snippet(
        "ch31-builtins-and-types.ifa",
        "Fixture: tests/book_examples/vol2/ch31-builtins-and-types.ifa — insertion-ordered Map creation and key inspection through `Ogunda.awon_kokoro`.",
    );

    let body = format!(
        r#"            <h2 class="section-header" id="ifavalue">31.1 Runtime Value Variants (<code>IfaValue</code>)</h2>
            <p>
                Every <code>IfaValue</code> fits within <strong>16 bytes</strong> on 64-bit targets
                (enforced by <code>ifa_value_stays_within_16_bytes_on_64_bit</code>:
                <code>size_of::&lt;IfaValue&gt;() &lt;= 16</code>). Heap and VM variants (<code>Str</code>,
                <code>List</code>, <code>Map</code>, <code>Closure</code>, <code>Actor</code>, <code>Resource</code>)
                are pointer-wrapped (<code>Box</code>, <code>IfaGc</code>, or <code>Arc</code>) so stack slots
                stay fixed at 16 bytes.
            </p>
            <table class="field-table" data-no-switch>
                <tr><th>Variant</th><th>Backing Representation</th><th>Notes</th></tr>
                <tr><td><code>Int(i64)</code></td><td>64-bit signed integer</td><td>Checked/wrapping arithmetic in VM</td></tr>
                <tr><td><code>Float(f64)</code></td><td>IEEE 754 double</td><td>Standard floating-point</td></tr>
                <tr><td><code>Bool(bool)</code></td><td>Boolean</td><td><code>otito</code>/<code>true</code>, <code>iro</code>/<code>false</code></td></tr>
                <tr><td><code>Str(Box&lt;String&gt;)</code></td><td>Heap-allocated UTF-8 string</td><td>Thread-local VM representation</td></tr>
                <tr><td><code>List(IfaGc&lt;Vec&lt;IfaValue&gt;&gt;)</code></td><td>Cycle-collected mutable list</td><td>0-indexed</td></tr>
                <tr><td><code>Map(IfaGc&lt;IndexMap&lt;CompactString, IfaValue&gt;&gt;)</code></td><td>Insertion-ordered map</td><td>Deterministic key iteration order</td></tr>
                <tr><td><code>Closure(IfaGc&lt;ClosureData&gt;)</code></td><td>Captured upvalues + fn ptr</td><td>Cycle-collected</td></tr>
                <tr><td><code>Resource(Arc&lt;ResourceToken&gt;)</code></td><td>Opaque host capability handle</td><td>Files, sockets, actors, channels</td></tr>
                <tr><td><code>Null</code></td><td>Unit / absence</td><td><code>ofo</code> / <code>null</code> / <code>nil</code></td></tr>
            </table>

            <h2 class="section-header" id="example">31.2 Example</h2>
{example}

            <h2 class="section-header" id="ifashared">31.3 Actor Boundary Types (<code>IfaShared</code>)</h2>
            <p>
                <code>IfaGc&lt;T&gt;</code> is unconditionally <code>!Send</code> and <code>!Sync</code>.
                Crossing an actor boundary freezes <code>IfaValue</code> into <code>IfaShared</code>
                (<code>Arc&lt;str&gt;</code>, <code>Arc&lt;RwLock&gt;</code>, <code>DashMap</code>) and thaws back on the receiving VM.
            </p>
            <p class="source">Source: crates/ifa-types/src/value_union.rs; crates/ifa-types/src/shared.rs</p>"#
    );

    render_page(
        "31. Built-ins and Runtime Types",
        "IfaValue variants, insertion-ordered maps, and IfaShared actor boundary types.",
        "ch31-builtins-and-types.ifa",
        "31. Built-ins and Runtime Types",
        "Runtime value layout and thread-safe actor boundary representation",
        &body,
        Some(("ch30-stdlib-odu.html", "30. Standard Library by Odù")),
        Some(("ch32-grammar.html", "32. Annotated Grammar")),
    )
}

fn split_grammar_sections(grammar: &str) -> Vec<(String, String)> {
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut current_title = "Preamble".to_string();
    let mut current_body = String::new();
    let mut pending_banner = false;

    for line in grammar.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("// ═══") {
            if pending_banner {
                pending_banner = false;
            } else {
                if !current_body.trim().is_empty() {
                    sections.push((current_title.clone(), current_body.trim().to_string()));
                    current_body.clear();
                }
                pending_banner = true;
            }
        } else if pending_banner && trimmed.starts_with("// ") {
            current_title = trimmed.trim_start_matches("// ").trim().to_string();
        } else {
            current_body.push_str(line);
            current_body.push('\n');
        }
    }
    if !current_body.trim().is_empty() {
        sections.push((current_title, current_body.trim().to_string()));
    }
    sections
}

fn build_ch32_grammar(grammar: &str) -> String {
    let line_count = grammar.lines().count();
    let sections = split_grammar_sections(grammar);
    assert!(
        !sections.is_empty(),
        "grammar.pest must produce at least one section"
    );

    let mut pills = String::new();
    let mut blocks = String::new();
    for (title, body) in &sections {
        let id = slugify(title);
        pills.push_str(&format!(r##"<a href="#{id}">{}</a>"##, escape_html(title)));
        blocks.push_str(&format!(
            r#"            <h2 class="section-header" id="{id}">{}</h2>
            <div class="code-example">
                <div class="code-header"><span class="code-title">grammar.pest</span></div>
                <pre><code>{}</code></pre>
            </div>
"#,
            escape_html(title),
            escape_html(body),
        ));
    }

    let body = format!(
        r#"            <p>
                Sectioned verbatim from <code>crates/ifa-parser/src/grammar.pest</code> ({line_count} lines).
            </p>
            <div class="toc-pills">{pills}</div>
{blocks}
            <p class="source">Source: crates/ifa-parser/src/grammar.pest</p>"#
    );

    render_page(
        "32. Annotated Grammar",
        "Complete sectioned Pest PEG grammar for Ifá-Lang.",
        "ch32-grammar.ifa",
        "32. Annotated Grammar",
        "The live PEG grammar used by ifa-parser, grouped by section",
        &body,
        Some((
            "ch31-builtins-and-types.html",
            "31. Built-ins and Runtime Types",
        )),
        Some(("ch33-diagnostics.html", "33. Diagnostic Index")),
    )
}

fn collect_emitted_babalawo_codes(root: &Path) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    let src_dir = root.join("crates/ifa-babalawo/src");
    let mut stack = vec![src_dir];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).expect("read ifa-babalawo/src") {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !name.ends_with(".rs") || name == "diagnose.rs" || name == "wisdom.rs" {
                continue;
            }
            let text = fs::read_to_string(&path).expect("read babalawo source");
            for marker in ["baba.error(", "baba.warning(", "baba.info(", "baba.style("] {
                let mut rest = text.as_str();
                while let Some(idx) = rest.find(marker) {
                    let after = rest[idx + marker.len()..].trim_start();
                    if let Some(after_q) = after.strip_prefix('"')
                        && let Some(end_q) = after_q.find('"')
                    {
                        let code = &after_q[..end_q];
                        if !code.is_empty()
                            && code
                                .bytes()
                                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                        {
                            out.insert(code.to_string());
                        }
                    }
                    rest = &rest[idx + marker.len()..];
                }
            }
            if name == "capability_check.rs" && text.contains("CAPABILITY_UNDECLARED") {
                out.insert("CAPABILITY_UNDECLARED".to_string());
            }
            if name == "mod.rs" && text.contains("\"TABOO_VIOLATION\"") {
                out.insert("TABOO_VIOLATION".to_string());
            }
            let mut rest = text.as_str();
            while let Some(idx) = rest.find("baba.add_with_context(") {
                let after = &rest[idx + "baba.add_with_context(".len()..];
                if let Some(comma) = after.find(',') {
                    let second = after[comma + 1..].trim_start();
                    if let Some(after_q) = second.strip_prefix('"')
                        && let Some(end_q) = after_q.find('"')
                    {
                        let code = &after_q[..end_q];
                        if !code.is_empty()
                            && code
                                .bytes()
                                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                        {
                            out.insert(code.to_string());
                        }
                    }
                }
                rest = &rest[idx + "baba.add_with_context(".len()..];
            }
        }
    }
    out
}

fn build_ch33_diagnostics() -> String {
    let root = workspace_root();
    let docs = all_rule_docs();
    assert!(!docs.is_empty(), "Babalawo RULE_DOCS must not be empty");

    let emitted = collect_emitted_babalawo_codes(&root);
    let documented: std::collections::BTreeSet<String> =
        docs.iter().map(|d| d.code.to_string()).collect();
    let missing: Vec<&String> = emitted.difference(&documented).collect();
    assert!(
        missing.is_empty(),
        "Emitted Babalawo diagnostic codes missing from RULE_DOCS: {missing:?}"
    );
    let phantom: Vec<&String> = documented.difference(&emitted).collect();
    assert!(
        phantom.is_empty(),
        "Unemitted phantom codes in RULE_DOCS: {phantom:?}"
    );

    let mut pills = String::new();
    let mut cards = String::new();
    for doc in docs {
        ifa_parser::parse(doc.example_good).unwrap_or_else(|e| {
            panic!(
                "Vol II diagnostic test failed: example_good for {} failed to parse: {e}",
                doc.code
            )
        });

        let exp = explain_rule(doc.code)
            .unwrap_or_else(|| panic!("explain_rule missing for {}", doc.code));
        let mitigation = match Mitigation::for_code(doc.code) {
            Some(Mitigation::HumanApproval) => "HumanApproval",
            Some(Mitigation::SnapshotFirst) => "SnapshotFirst",
            Some(Mitigation::BudgetCap) => "BudgetCap",
            None => "None",
        };
        let wisdom = exp.wisdom.unwrap_or("—");
        let code_esc = escape_html(doc.code);
        pills.push_str(&format!(r##"<a href="#{code_esc}">{code_esc}</a>"##));

        cards.push_str(&format!(
            r#"            <div class="diag-card" id="{code_esc}">
                <h3><code>{code_esc}</code> — {}</h3>
                <p><strong>Odù:</strong> {} · <strong>Mitigation:</strong> <code>{}</code></p>
                <p>{}</p>
                <p><strong>Remedy:</strong> {}</p>
                <p><strong>Proverb / Wisdom:</strong> <em>{}</em></p>
                <p><strong>Failing example:</strong></p>
                <pre><code>{}</code></pre>
                <p><strong>Valid fix (parser-verified):</strong></p>
                <pre><code>{}</code></pre>
            </div>
"#,
            escape_html(doc.title),
            escape_html(exp.odu),
            mitigation,
            escape_html(doc.summary),
            escape_html(doc.remedy),
            escape_html(wisdom),
            escape_html(doc.example_bad),
            escape_html(doc.example_good),
        ));
    }

    let body = format!(
        r#"            <p>
                Generated from <code>ifa_babalawo::diagnose::all_rule_docs()</code>
                ({} rules). Every <code>example_good</code> snippet is parsed during the Vol II test run.
            </p>
            <div class="toc-pills">{pills}</div>
{cards}
            <p class="source">Source: crates/ifa-babalawo/src/diagnose.rs; crates/ifa-babalawo/src/wisdom.rs</p>"#,
        docs.len()
    );

    render_page(
        "33. Diagnostic Index",
        "All Babalawo static analysis rule codes, Odù wisdom, mitigations, and verified examples.",
        "ch33-diagnostics.ifa",
        "33. Diagnostic Index",
        "Every diagnostic code from ifa explain, verified against ifa-parser",
        &body,
        Some(("ch32-grammar.html", "32. Annotated Grammar")),
        Some(("ch34-cli-reference.html", "34. CLI Reference")),
    )
}

fn run_ifa_help(args: &[&str]) -> String {
    let out = Command::new(ifa_binary())
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("failed to execute `ifa {}`: {e}", args.join(" ")));
    assert!(
        out.status.success(),
        "`ifa {}` exited with non-zero status",
        args.join(" ")
    );
    String::from_utf8_lossy(&out.stdout)
        .replace("\r\n", "\n")
        .replace("ifa.exe", "ifa")
        .trim_end()
        .to_string()
}

fn build_ch34_cli_reference() -> String {
    let top_help = run_ifa_help(&["--help"]);
    // Every command `ifa --help` advertises, in the order it lists them.
    // `help` is clap-generated and skipped on purpose.
    let subcommands = [
        "run",
        "bytecode",
        "disasm",
        "runb",
        "build",
        "pack",
        "pack-verify",
        "explain",
        "cert",
        "flash",
        "sandbox",
        "oja",
        "check",
        "verify",
        "witness-diff",
        "fmt",
        "lsp",
        "repl",
        "version",
        "babalawo",
        "doc",
        "test",
        "deploy",
        "debug",
        "self-update",
    ];

    // Every command in the top-level help block must have a section here.
    let mut listed: Vec<&str> = Vec::new();
    let mut in_commands = false;
    for line in top_help.lines() {
        if line.trim_end() == "Commands:" {
            in_commands = true;
            continue;
        }
        if !in_commands {
            continue;
        }
        if line.trim().is_empty() {
            break;
        }
        match line.strip_prefix("  ") {
            Some(rest) if !rest.starts_with(' ') => {
                if let Some(name) = rest.split_whitespace().next()
                    && name != "help"
                {
                    listed.push(name);
                }
            }
            _ => break,
        }
    }
    assert!(!listed.is_empty(), "`ifa --help` must list commands");
    for name in listed {
        assert!(
            subcommands.contains(&name),
            "`ifa --help` lists `{name}` but chapter 34 has no section for it"
        );
    }

    let mut pills = String::from(r##"<a href="#top-level">ifa</a>"##);
    let mut sub_sections = String::new();
    for sub in subcommands {
        let help = run_ifa_help(&[sub, "--help"]);
        pills.push_str(&format!(r##"<a href="#cmd-{sub}">ifa {sub}</a>"##));
        sub_sections.push_str(&format!(
            r#"            <h2 class="section-header" id="cmd-{sub}"><code>ifa {sub}</code></h2>
            <div class="code-example">
                <div class="code-header"><span class="code-title">ifa {sub} --help</span></div>
                <pre><code>{}</code></pre>
            </div>
"#,
            escape_html(&help)
        ));
    }

    let body = format!(
        r#"            <p>
                Captured directly from the compiled <code>ifa</code> binary (cross-platform normalized).
                For beginners: start with <code>ifa check</code> (static checks), <code>ifa run</code> (execute),
                <code>ifa test</code> (run <code>*_test.ifa</code>), and <code>ifa pack --sign</code> (ship a signed bundle).
                Exit code <code>0</code> indicates success; non-zero (typically <code>1</code>) indicates a parse,
                Babalawo, capability, or runtime failure. Under <code>ifa run</code>, <code>--allow-*</code> flags
                intersect with <code>ifa.toml</code> <code>[capabilities]</code>.
            </p>
            <div class="toc-pills">{pills}</div>

            <h2 class="section-header" id="top-level">34.1 Top-Level Commands (<code>ifa --help</code>)</h2>
            <div class="code-example">
                <div class="code-header"><span class="code-title">ifa --help</span></div>
                <pre><code>{}</code></pre>
            </div>

            <h2 class="section-header">34.2 Subcommand Reference ({} commands)</h2>
{sub_sections}
            <p class="source">Source: crates/ifa-cli/src/main.rs</p>"#,
        escape_html(&top_help),
        subcommands.len()
    );

    render_page(
        "34. CLI Reference",
        "Commands and options for the ifa CLI binary.",
        "ch34-cli-reference.ifa",
        "34. CLI Reference",
        "Generated from the live ifa --help and subcommand help output",
        &body,
        Some(("ch33-diagnostics.html", "33. Diagnostic Index")),
        Some(("ch35-bytecode-opcodes.html", "35. Bytecode & Opcodes")),
    )
}

fn build_ch35_bytecode_opcodes() -> String {
    let mut rows = String::new();
    let mut count = 0usize;

    for byte in 0u8..=u8::MAX {
        if let Some(op) = OpCode::from_u8(byte) {
            count += 1;
            let effect = op.stack_effect();
            let (pops, pushes) = effect
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .unwrap_or_else(|| ("dynamic".to_string(), "dynamic".to_string()));
            // `stack_effect_description()` only carries prose for the MMIO
            // loads/stores, `Add` and `Concat`; every other opcode would print
            // its own placeholder string, so report the numeric effect instead.
            let net = match effect {
                Some((a, b)) => format!("{:+}", b as i64 - a as i64),
                None => "dynamic".to_string(),
            };
            rows.push_str(&format!(
                "<tr><td><code>0x{:02X}</code></td><td><code>{:?}</code></td><td>{}</td><td>{}</td><td><code>{}</code></td></tr>\n",
                byte, op, pops, pushes, net
            ));
        }
    }
    assert!(count > 0, "OpCode table must not be empty");

    let body = format!(
        r#"            <p>
                Enumerated directly from <code>ifa_bytecode::OpCode::from_u8</code> ({count} opcodes).
                If you are new to stack VMs: each instruction pops its inputs from an operand stack,
                performs its operation, and pushes its result. <strong>Net Δ</strong> is <code>pushes − pops</code>
                from <code>stack_effect()</code>; <code>None</code> (rendered <code>dynamic</code>) means the opcode
                takes a variable number of operands from the stack.
            </p>
            <p>
                Before execution, <code>crates/ifa-bytecode/src/validator.rs</code> verifies jump target bounds,
                local slot bounds, consistent stack depths, and operand types (<code>validate_typed_bytecode</code>).
                Inspect any file's compiled instructions with <code>ifa bytecode app.ifa</code> followed by
                <code>ifa disasm app.ifab</code>.
            </p>
            <table class="field-table" data-no-switch>
                <tr><th>Hex</th><th>Mnemonic</th><th>Pops</th><th>Pushes</th><th>Net Δ</th></tr>
                {rows}
            </table>
            <p class="source">Source: crates/ifa-bytecode/src/lib.rs (OpCode, stack_effect)</p>"#
    );

    render_page(
        "35. Bytecode & Opcodes",
        "Complete bytecode opcode table and stack effects from ifa-bytecode.",
        "ch35-bytecode-opcodes.ifa",
        "35. Bytecode & Opcodes",
        "Every opcode byte, mnemonic, and stack effect in ifa-bytecode",
        &body,
        Some(("ch34-cli-reference.html", "34. CLI Reference")),
        Some((
            "ch36-target-profiles.html",
            "36. Target Profiles & Capabilities",
        )),
    )
}

/// Extract `(variant, payload)` pairs from a `pub enum` declared in `source`.
///
/// Used as a drift guard: the chapter documents every variant, so adding one to
/// the crate without updating the page fails this test.
fn enum_variants_from_source(source: &str, enum_name: &str) -> Vec<(String, String)> {
    let header = format!("pub enum {enum_name} {{");
    let start = source
        .find(&header)
        .unwrap_or_else(|| panic!("enum {enum_name} not found in crate source"));
    let body = &source[start + header.len()..];
    let end = body
        .find("\n}")
        .unwrap_or_else(|| panic!("enum {enum_name} body must terminate"));
    let body = &body[..end];

    let mut out = Vec::new();
    for line in body.lines() {
        if !line.starts_with("    ") {
            continue;
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") || trimmed.starts_with("#[") {
            continue;
        }
        let Some(first) = trimmed.split_whitespace().next() else {
            continue;
        };
        let name = first.trim_end_matches(',').trim_end_matches('{');
        if !name.starts_with(|c: char| c.is_ascii_uppercase()) {
            continue;
        }
        let payload = trimmed[first.len()..]
            .trim()
            .trim_end_matches(',')
            .trim()
            .to_string();
        out.push((name.to_string(), payload));
    }
    assert!(!out.is_empty(), "enum {enum_name} must declare variants");
    out
}

/// Read the `[features]` table of a Cargo.toml as `(name, enables, is_default)`.
fn cargo_features(cargo_toml: &str) -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    let mut in_features = false;
    let mut default: Vec<String> = Vec::new();

    for line in cargo_toml.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            if trimmed == "[features]" {
                in_features = true;
                continue;
            }
            if in_features {
                break;
            }
        }
        if !in_features || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((name, value)) = trimmed.split_once('=') else {
            continue;
        };
        let name = name.trim().to_string();
        if name == "default" {
            default = value
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|s| s.trim().trim_matches('"').to_string())
                .filter(|s| !s.is_empty())
                .collect();
        } else {
            out.push((name, value.trim().to_string(), false));
        }
    }
    for entry in &mut out {
        entry.2 = default.contains(&entry.0);
    }
    out
}

fn profile_name(p: TargetProfile) -> &'static str {
    match p {
        TargetProfile::Native64 => "Native64",
        TargetProfile::Embedded32 => "Embedded32",
    }
}

/// Build a representative `Ofun` so `family()` can be rendered per variant.
fn sample_ofun(name: &str) -> Ofun {
    match name {
        "All" => Ofun::All,
        "ReadFiles" => Ofun::ReadFiles {
            root: PathBuf::from("*"),
        },
        "WriteFiles" => Ofun::WriteFiles {
            root: PathBuf::from("*"),
        },
        "Network" => Ofun::Network {
            domains: vec!["*".to_string()],
        },
        "Execute" => Ofun::Execute {
            programs: vec!["*".to_string()],
        },
        "Environment" => Ofun::Environment {
            keys: vec!["*".to_string()],
        },
        "Time" => Ofun::Time,
        "Random" => Ofun::Random,
        "Stdio" => Ofun::Stdio,
        "Crypto" => Ofun::Crypto,
        "Bridge" => Ofun::Bridge {
            language: "*".to_string(),
            target: "*".to_string(),
        },
        other => panic!("`Ofun` gained variant `{other}` — update chapter 36"),
    }
}

fn build_ch36_target_profiles() -> String {
    let root = workspace_root();
    let bytecode_src = fs::read_to_string(root.join("crates/ifa-bytecode/src/lib.rs"))
        .expect("ifa-bytecode/src/lib.rs must be readable");
    let capability_src = fs::read_to_string(root.join("crates/ifa-types/src/capability.rs"))
        .expect("ifa-types/src/capability.rs must be readable");

    // --- 36.1 bytecode target profiles -------------------------------------
    let profile_docs: [(TargetProfile, &str, &str); 2] = [
        (
            TargetProfile::Native64,
            "i64, f64",
            "full opcode set — every byte <code>OpCode::from_u8</code> accepts",
        ),
        (
            TargetProfile::Embedded32,
            "i32, f32",
            "the <code>EmbeddedOpCode</code> subset, with no dynamic allocation",
        ),
    ];
    let profile_variants = enum_variants_from_source(&bytecode_src, "TargetProfile");
    assert_eq!(
        profile_variants.len(),
        profile_docs.len(),
        "TargetProfile gained or lost a variant — update chapter 36"
    );
    for (name, _) in &profile_variants {
        assert!(
            profile_docs
                .iter()
                .any(|(p, _, _)| profile_name(*p) == *name),
            "TargetProfile variant `{name}` is undocumented in chapter 36"
        );
    }

    let mut profile_rows = String::new();
    for (profile, values, isa) in profile_docs {
        profile_rows.push_str(&format!(
            "<tr><td><code>{}</code></td><td><code>{values}</code></td><td>{isa}</td></tr>\n",
            profile_name(profile)
        ));
    }

    // --- 36.2 embedded instruction set --------------------------------------
    let embedded_ops: Vec<(u8, String)> = (0u8..=255)
        .filter_map(|b| EmbeddedOpCode::from_byte(b).map(|op| (b, format!("{op:?}"))))
        .collect();
    assert!(
        !embedded_ops.is_empty(),
        "EmbeddedOpCode must decode at least one byte"
    );
    let mut embedded_rows = String::new();
    for (byte, mnemonic) in &embedded_ops {
        embedded_rows.push_str(&format!(
            "<tr><td><code>0x{byte:02X}</code></td><td><code>{mnemonic}</code></td></tr>\n"
        ));
    }

    let grants = [
        ("NONE", EmbeddedGrant::NONE, "No peripheral MMIO access"),
        ("GPIO", EmbeddedGrant::GPIO, "GPIO port registers"),
        ("UART", EmbeddedGrant::UART, "UART / serial registers"),
        ("TIMER", EmbeddedGrant::TIMER, "Hardware timer registers"),
        (
            "SAFE_PERIPHERALS",
            EmbeddedGrant::SAFE_PERIPHERALS,
            "<code>GPIO | UART | TIMER</code> — excludes DMA and Flash erase/program",
        ),
        (
            "RAW_ALL",
            EmbeddedGrant::RAW_ALL,
            "Unrestricted raw MMIO across the entire peripheral window",
        ),
    ];
    let mut grant_rows = String::new();
    for (name, grant, meaning) in grants {
        grant_rows.push_str(&format!(
            "<tr><td><code>EmbeddedGrant::{name}</code></td><td><code>0x{:02X}</code></td><td>{meaning}</td></tr>\n",
            grant.0
        ));
    }

    // --- 36.3 capabilities ---------------------------------------------------
    let cap_variants = enum_variants_from_source(&capability_src, "Ofun");
    let mut cap_rows = String::new();
    for (name, payload) in &cap_variants {
        let sample = sample_ofun(name);
        cap_rows.push_str(&format!(
            "<tr><td><code>{name}</code></td><td><code>{payload}</code></td><td><code>{}</code></td></tr>\n",
            sample.family()
        ));
    }

    let run_help = run_ifa_help(&["run", "--help"]);
    let allow_flags: Vec<&str> = run_help
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|t| t.starts_with("--allow-"))
        .collect();
    assert!(
        !allow_flags.is_empty(),
        "`ifa run --help` must advertise --allow-* flags"
    );
    let allow_list = allow_flags
        .iter()
        .map(|f| format!("<code>{f}</code>"))
        .collect::<Vec<_>>()
        .join(", ");

    // --- 36.4 cargo feature flags -------------------------------------------
    let mut feature_sections = String::new();
    for crate_name in [
        "ifa-vm",
        "ifa-std",
        "ifa-cli",
        "ifa-embedded",
        "ifa-infra",
        "ifa-parser",
        "ifa-sdk",
        "ifa-bytecode",
        "ifa-types",
    ] {
        let path = root.join("crates").join(crate_name).join("Cargo.toml");
        let text = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{} Cargo.toml must be readable: {e}", crate_name));
        let features = cargo_features(&text);
        assert!(
            !features.is_empty(),
            "{crate_name} must declare a [features] table"
        );
        let mut rows = String::new();
        for (name, enables, is_default) in features {
            rows.push_str(&format!(
                "<tr><td><code>{name}</code></td><td><code>{}</code></td><td>{}</td></tr>\n",
                escape_html(&enables),
                if is_default { "default" } else { "" }
            ));
        }
        feature_sections.push_str(&format!(
            r#"            <h3><code>{crate_name}</code></h3>
            <table class="field-table" data-no-switch>
                <tr><th>Feature</th><th>Enables</th><th>Default</th></tr>
                {rows}
            </table>
"#
        ));
    }

    let body = format!(
        r#"            <h2 class="section-header" id="profiles">36.1 Bytecode Target Profiles</h2>
            <p>
                If you are targeting a desktop or server, use the default <code>Native64</code> VM profile.
                Use <code>Embedded32</code> only for constrained microcontrollers (<code>ifa-embedded</code>), where
                dynamic heap objects, closures, and host networking are omitted by design.
                A <code>TargetProfile</code> decides operand widths and which instructions a build
                accepts. <code>OpCode::operand_bytes_for_profile</code> and
                <code>OpCode::is_supported_on</code> are the two switches keyed on it.
            </p>
            <table class="field-table" data-no-switch>
                <tr><th>Profile</th><th>Value representation</th><th>Instruction set</th></tr>
                {profile_rows}
            </table>
            <p class="source">Source: crates/ifa-bytecode/src/lib.rs (TargetProfile, operand_bytes_for_profile, is_supported_on)</p>

            <h2 class="section-header" id="embedded">36.2 The Embedded Instruction Set</h2>
            <p>
                Embedded images carry their own container — magic <code>{magic}</code>, version
                <code>{em_version}</code>, header <code>{header_len}</code> bytes — and a
                reduced opcode subset ({embedded_count} of the {full_count} full opcodes).
                Peripherals are gated by an <code>EmbeddedGrant</code> bitmask rather than by
                process capabilities.
            </p>
            <table class="field-table" data-no-switch>
                <tr><th>Byte</th><th>Mnemonic</th></tr>
                {embedded_rows}
            </table>
            <table class="field-table" data-no-switch>
                <tr><th>Grant</th><th>Bits</th><th>Meaning</th></tr>
                {grant_rows}
            </table>
            <p class="source">Source: crates/ifa-bytecode/src/embedded.rs</p>

            <h2 class="section-header" id="capabilities">36.3 Capabilities (<code>Ofun</code>)</h2>
            <p>
                Every governed operation requires an <code>Ofun</code>. The
                <em>family</em> column is the stable spelling used by
                <code>ifa.toml</code> <code>[capabilities]</code> and by Babalawo diagnostics;
                <code>CapabilitySet</code> checks grants against requirements, records violations,
                and intersects CLI grants with the manifest ceiling so neither side can exceed the
                other. Its 16×16 <code>OduGrid</code> is an O(1) L1 pre-filter in front of the
                parameterized L2 check.
            </p>
            <table class="field-table" data-no-switch>
                <tr><th>Variant</th><th>Payload</th><th>Family</th></tr>
                {cap_rows}
            </table>
            <p>
                The CLI side of the same model: {allow_list}.
                <code>--allow-all</code> grants <code>Ofun::All</code> but is still capped by
                <code>ifa.toml</code>.
            </p>
            <p class="source">Source: crates/ifa-types/src/capability.rs; crates/ifa-sandbox/src/lib.rs</p>

            <h2 class="section-header" id="features">36.4 Cargo Feature Flags</h2>
            <p>
                Features are per-crate and additive; the <em>Default</em> column marks what a plain
                <code>cargo build</code> turns on.
            </p>
{feature_sections}
            <p class="source">Source: crates/*/Cargo.toml [features]</p>"#,
        magic = escape_html(&String::from_utf8_lossy(&EMBEDDED_MAGIC)),
        em_version = EMBEDDED_VERSION,
        header_len = EMBEDDED_HEADER_LEN,
        embedded_count = embedded_ops.len(),
        full_count = {
            (0u8..=255)
                .filter(|b| OpCode::from_u8(*b).is_some())
                .count()
        },
        profile_rows = profile_rows,
        embedded_rows = embedded_rows,
        grant_rows = grant_rows,
        cap_rows = cap_rows,
        allow_list = allow_list,
        feature_sections = feature_sections,
    );

    render_page(
        "36. Target Profiles & Capabilities",
        "Bytecode target profiles, the embedded instruction set, capabilities, and cargo feature flags.",
        "ch36-target-profiles.ifa",
        "36. Target Profiles & Capabilities",
        "Profiles, EmbeddedOpCode, Ofun capabilities and feature flags",
        &body,
        Some(("ch35-bytecode-opcodes.html", "35. Bytecode & Opcodes")),
        Some(("app-a-env-config.html", "Appendix A: Env & Config")),
    )
}

fn build_appendices() -> Vec<(&'static str, String)> {
    // Every name documented in Appendix A must still exist in the sources.
    for literal in [
        "IFA_PACK_WITNESS",
        "IFA_PACK_REPLAY",
        "IFA_PACK_TRUST_KEY",
        "IFA_PACK_INSPECT",
        "IFA_STACK_SIZE",
        "IFA_STRICT_STATE",
        "ifa.toml",
        "Iwe.toml",
    ] {
        assert_documented_in_crates(literal);
    }

    let app_a = render_page(
        "Appendix A: Environment Variables & Configuration",
        "Environment variables and project manifest files used by Ifá-Lang.",
        "app-a-env-config.ifa",
        "Appendix A: Environment Variables & Configuration",
        "Runtime environment controls and ifa.toml",
        r#"            <h2 class="section-header">A.1 Runtime Environment Variables</h2>
            <p>
                Read by the <code>ifa</code> binary, a packed <code>IFAPACK</code> bundle, or the VM itself.
                Each name is asserted against <code>crates/**/*.rs</code> during the Vol II test run.
            </p>
            <table class="field-table" data-no-switch>
                <tr><th>Variable</th><th>Read by</th><th>Purpose</th></tr>
                <tr><td><code>IFA_STACK_SIZE</code></td><td><code>ifa</code></td><td>Worker-thread stack size in bytes (default 64 MiB) for deeply nested expressions</td></tr>
                <tr><td><code>IFA_STRICT_STATE</code></td><td><code>ifa-vm</code></td><td>Set to <code>1</code> to check frame/stack/recovery invariants on every opcode</td></tr>
                <tr><td><code>IFA_PACK_WITNESS</code></td><td>IFAPACK bundle</td><td>Path emitting a witness receipt from the bundle</td></tr>
                <tr><td><code>IFA_PACK_REPLAY</code></td><td>IFAPACK bundle</td><td>Path replaying the bundle deterministically and verifying its chain head</td></tr>
                <tr><td><code>IFA_PACK_INSPECT</code></td><td>IFAPACK bundle</td><td>Set to <code>1</code> to self-inspect the bundle without executing its bytecode</td></tr>
                <tr><td><code>IFA_PACK_TRUST_KEY</code></td><td><code>ifa pack-verify</code></td><td>Ed25519 public key trusted for bundle signature verification</td></tr>
            </table>
            <p class="source">Sources: crates/ifa-cli/src/main.rs; crates/ifa-runner-core/src/main.rs; crates/ifa-vm/src/vm.rs</p>
            <h2 class="section-header">A.2 Configuration Files</h2>
            <ul>
                <li><code>ifa.toml</code> — project manifest, walked up from the source file; its
                    <code>[capabilities]</code> table acts as a ceiling the CLI <code>--allow-*</code> flags
                    cannot exceed.</li>
                <li><code>Iwe.toml</code> — legacy spelling still accepted by the manifest walk.</li>
            </ul>
            <p class="source">Sources: crates/ifa-cli/src/main.rs (manifest walk); crates/ifa-babalawo/src/capability_check.rs</p>
            <h2 class="section-header">A.3 Precedence &amp; Platform Examples</h2>
            <ul>
                <li><strong><code>ifa run</code> / <code>ifa pack</code>:</strong> Effective capabilities are <code>(--allow-* flags) ∩ ifa.toml [capabilities]</code>.</li>
                <li><strong><code>ifa test</code> / <code>ifa repl</code> / <code>ifa oja run</code>:</strong> Uses <code>ifa.toml [capabilities]</code> (or <code>Stdio</code>-only when omitted).</li>
            </ul>
            <pre><code># bash / zsh
IFA_PACK_WITNESS=run.witness ./app.ifapack

# PowerShell
$env:IFA_PACK_WITNESS = "run.witness"; .\app.ifapack</code></pre>"#,
        Some((
            "ch36-target-profiles.html",
            "36. Target Profiles & Capabilities",
        )),
        Some(("app-b-project-layout.html", "Appendix B: Project Layout")),
    );

    let app_b = render_page(
        "Appendix B: Project & Package Layout",
        "Standard directory layout for Ifá-Lang projects and tests.",
        "app-b-project-layout.ifa",
        "Appendix B: Project & Package Layout",
        "Conventions for src/, tests/, and oja packages",
        r#"            <h2 class="section-header">B.1 Standard Layout</h2>
            <pre><code>my_project/
  ifa.toml
  oja.lock
  src/
    main.ifa
  tests/
    *_test.ifa
    test_*.ifa</code></pre>
            <h2 class="section-header">B.2 Single-File vs. Package</h2>
            <ul>
                <li><strong>Single-file script:</strong> Any standalone <code>hello.ifa</code> (plus optional <code>hello_test.ifa</code>) can run directly via <code>ifa run</code> and <code>ifa test</code> without <code>ifa.toml</code>.</li>
                <li><strong><code>ifa oja</code> package:</strong> Created with <code>ifa oja init</code>; <code>ifa</code> walks upward from the target file to locate <code>ifa.toml</code> (or legacy <code>Iwe.toml</code>) and discovers <code>*_test.ifa</code> / <code>test_*.ifa</code> recursively.</li>
            </ul>
            <p class="source">Source: crates/ifa-cli/src/main.rs:1215-1226, 1346-1353</p>"#,
        Some(("app-a-env-config.html", "Appendix A: Env & Config")),
        Some(("app-c-cheat-sheet.html", "Appendix C: Cheat Sheet")),
    );

    let app_c = render_page(
        "Appendix C: Bilingual Cheat Sheet",
        "Quick-reference bilingual syntax summary.",
        "app-c-cheat-sheet.ifa",
        "Appendix C: Bilingual Cheat Sheet",
        "Side-by-side Yorùbá and English core constructs",
        r#"            <table class="field-table" data-no-switch>
                <tr><th>Concept</th><th>Yorùbá</th><th>English</th></tr>
                <tr><td>Variable / Const</td><td><code>ayanmo x = 1;</code> / <code>ka PI = 3;</code></td><td><code>let x = 1;</code> / <code>const PI = 3;</code></td></tr>
                <tr><td>Function</td><td><code>ese f() { pada 1; }</code></td><td><code>fn f() { return 1; }</code></td></tr>
                <tr><td>Branch</td><td><code>ti x &gt; 0 { ... } bibẹkọ { ... }</code></td><td><code>if x &gt; 0 { ... } else { ... }</code></td></tr>
                <tr><td>Loops</td><td><code>nigba (c) { ... }</code> / <code>fun x ninu xs { ... }</code></td><td><code>while (c) { ... }</code> / <code>for x in xs { ... }</code></td></tr>
                <tr><td>Match / Error</td><td><code>yàn (v) { ... }</code> / <code>gbiyanju { ... } gba (_) { ... }</code></td><td><code>match (v) { ... }</code> / <code>try { ... } catch (_) { ... }</code></td></tr>
                <tr><td>Assert / Taboo</td><td><code>tenumo c, "msg";</code> / <code>taboo: A -&gt; B;</code></td><td><code>assert c, "msg";</code> / <code>taboo: A -&gt; B;</code></td></tr>
                <tr><td>Print / Move</td><td><code>Irosu.fo("hi");</code> / <code>yanda x</code></td><td><code>Irosu.println("hi");</code> / <code>free x</code></td></tr>
                <tr><td>CLI</td><td colspan="2"><code>ifa check</code> · <code>ifa run</code> · <code>ifa test</code> · <code>ifa fmt</code> · <code>ifa pack --sign</code></td></tr>
            </table>"#,
        Some(("app-b-project-layout.html", "Appendix B: Project Layout")),
        Some(("app-d-glossary.html", "Appendix D: Glossary")),
    );

    let app_d = render_page(
        "Appendix D: Glossary",
        "Key terms used across the Ifá-Lang toolchain and documentation.",
        "app-d-glossary.ifa",
        "Appendix D: Glossary",
        "Runtime, security, and static analysis terminology",
        r#"            <table class="field-table" data-no-switch>
                <tr><th>Term</th><th>Meaning &amp; Authoritative Chapter</th></tr>
                <tr><td><strong>Odù</strong></td><td>One of the 16 principal standard-library domains (<a href="ch30-stdlib-odu.html">Ch 30</a>)</td></tr>
                <tr><td><strong>Babalawo</strong></td><td>Static analyzer, move/effect/taint checker, and diagnostic engine (<a href="../vol5/ch62-babalawo-and-iwa-pele.html">Ch 62</a>)</td></tr>
                <tr><td><strong>Èṣù</strong></td><td>Crossroads runtime capability and taboo enforcement gate (<a href="../vol3/ch45-esu-capabilities.html">Ch 45</a>)</td></tr>
                <tr><td><strong>Òfún</strong></td><td>Capability permission enum (<code>ReadFiles</code>, <code>Network</code>, <code>Bridge</code>, etc.) (<a href="../vol5/ch63-ofun-and-bridge.html">Ch 63</a>)</td></tr>
                <tr><td><strong>Àṣẹ</strong></td><td>Signed capability certificate chain for <code>IFAPACK\0</code> and <code>ifa-sdk</code> (<a href="ch37-embedding-sdk.html">Ch 37</a>)</td></tr>
                <tr><td><strong>Ọpọ́n</strong></td><td>Bounded memory / heap profile configuration (<a href="../vol1/ch19-opon-ebo-and-epochs.html">Ch 19</a>, <a href="../vol3/ch43-opon-and-flight-recorder.html">Ch 43</a>)</td></tr>
                <tr><td><strong>Ẹbọ</strong></td><td>LIFO resource cleanup (<code>gbe</code>) and epoch scoping (<a href="../vol5/ch60-opon-and-ebo-semantics.html">Ch 60</a>)</td></tr>
                <tr><td><strong>Àìléwu</strong></td><td>Explicit unsafe block enabling <code>alloc</code> and pointer dereference (<a href="../vol1/ch20-pointers-and-ailewu.html">Ch 20</a>)</td></tr>
                <tr><td><strong>Yándà</strong></td><td>Explicit ownership move across <code>Osa</code> actor boundaries (<a href="../vol3/ch44-actor-runtime.html">Ch 44</a>)</td></tr>
                <tr><td><strong>Èèwọ̀ (Taboo)</strong></td><td>Forbidden domain-to-domain transition enforced statically and at runtime (<a href="../vol1/ch26-metaprogramming.html">Ch 26</a>)</td></tr>
                <tr><td><strong>Ìdánwò</strong></td><td>Built-in <code>ifa test</code> runner for <code>*_test.ifa</code> suites (<a href="../vol1/ch27-testing-your-programs.html">Ch 27</a>)</td></tr>
                <tr><td><strong>Ikin</strong></td><td>Constant pool inside compiled bytecode (<a href="../vol5/ch61-opele-ikin-witness-chain.html">Ch 61</a>)</td></tr>
                <tr><td><strong>WitnessLog</strong></td><td>Append-only SHA-256 hash chain of host crossings (<a href="../vol3/ch46-witness-and-replay.html">Ch 46</a>)</td></tr>
            </table>"#,
        Some(("app-c-cheat-sheet.html", "Appendix C: Cheat Sheet")),
        None,
    );

    vec![
        ("app-a-env-config.html", app_a),
        ("app-b-project-layout.html", app_b),
        ("app-c-cheat-sheet.html", app_c),
        ("app-d-glossary.html", app_d),
    ]
}

#[test]
fn vol2_reference_pages_match_crates() {
    let root = workspace_root();
    let grammar_path = root
        .join("crates")
        .join("ifa-parser")
        .join("src")
        .join("grammar.pest");
    let grammar = fs::read_to_string(&grammar_path)
        .expect("grammar.pest must be readable")
        .replace("\r\n", "\n");
    let rules = parse_pest_rules(&grammar);

    let mut pages: Vec<(&str, String)> = vec![
        ("ch28-keywords.html", build_ch28_keywords(&rules)),
        ("ch29-operators.html", build_ch29_operators(&rules)),
        ("ch30-stdlib-odu.html", build_ch30_stdlib_odu()),
        (
            "ch31-builtins-and-types.html",
            build_ch31_builtins_and_types(),
        ),
        ("ch32-grammar.html", build_ch32_grammar(&grammar)),
        ("ch33-diagnostics.html", build_ch33_diagnostics()),
        ("ch34-cli-reference.html", build_ch34_cli_reference()),
        ("ch35-bytecode-opcodes.html", build_ch35_bytecode_opcodes()),
        ("ch36-target-profiles.html", build_ch36_target_profiles()),
    ];
    pages.extend(build_appendices());

    let vol2_dir = root.join("docs").join("book").join("vol2");
    let update = std::env::var("IFA_UPDATE_VOL2").ok().as_deref() == Some("1");

    if update {
        fs::create_dir_all(&vol2_dir).expect("create vol2 dir");
        for (filename, content) in &pages {
            fs::write(vol2_dir.join(filename), content)
                .unwrap_or_else(|e| panic!("failed to write {filename}: {e}"));
        }
    } else {
        for (filename, expected) in &pages {
            let path: PathBuf = vol2_dir.join(filename);
            let actual = fs::read_to_string(&path).unwrap_or_else(|e| {
                panic!(
                    "Missing generated Vol II file {}: {e}. Run with IFA_UPDATE_VOL2=1 to generate.",
                    path.display()
                )
            });
            assert_eq!(
                actual.replace("\r\n", "\n"),
                expected.replace("\r\n", "\n"),
                "Vol II drift detected in {filename}. Run `IFA_UPDATE_VOL2=1 cargo test -p ifa-cli --test vol2_reference`."
            );
        }
    }
}
