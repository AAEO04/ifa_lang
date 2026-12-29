//! # Babalawo Diagnosis
//!
//! The Babalawo (Priest) - Diagnoses errors with proverb-based messages.
//! Uses minimal output format by default.

use crate::wisdom::{ERROR_TO_ODU, ODU_WISDOM};
use std::fmt;

/// Severity level for diagnostics
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,   // Aṣiṣe - must fix
    Warning, // Ìkìlọ̀ - should fix
    Info,    // Ìmọ̀ràn - suggestion
    Style,   // Style recommendation
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Severity::Error => write!(f, "error (Ibi)"),
            Severity::Warning => write!(f, "warning (Ire)"),
            Severity::Info => write!(f, "info (Ire)"),
            Severity::Style => write!(f, "style"),
        }
    }
}

/// An Ifá error with Babalawo-style messaging
#[derive(Debug, Clone)]
pub struct LintError {
    pub code: String,
    pub message: String,
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub span: Option<ifa_types::ast::Span>,
    pub context: Option<String>,
    pub notes: Vec<String>,
}

impl LintError {
    pub fn new(code: &str, message: &str, file: &str, line: usize, column: usize) -> Self {
        Self {
            code: code.to_string(),
            message: message.to_string(),
            file: file.to_string(),
            line,
            column,
            span: None,
            context: None,
            notes: Vec::new(),
        }
    }

    pub fn with_span(mut self, span: ifa_types::ast::Span) -> Self {
        self.span = Some(span);
        self
    }

    pub fn with_context(mut self, ctx: &str) -> Self {
        self.context = Some(ctx.to_string());
        self
    }

    pub fn with_note(mut self, note: &str) -> Self {
        self.notes.push(note.to_string());
        self
    }
}

/// Machine-checkable Ẹbọ mitigation requirement attached to high-risk diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mitigation {
    /// Requires explicit human approval / sign-off before execution.
    HumanApproval,
    /// Requires taking a state snapshot / witness checkpoint first.
    SnapshotFirst,
    /// Requires a bounded fuel/memory budget cap.
    BudgetCap,
}

impl Mitigation {
    /// Map a diagnostic code to its default machine-checkable mitigation policy.
    pub fn for_code(code: &str) -> Option<Self> {
        match code {
            "TABOO_VIOLATION"
            | "TABOO_UNSAFE_FFI"
            | "UNSAFE_OUTSIDE_AILEWU"
            | "CAPABILITY_UNDECLARED"
            | "VISIBILITY_VIOLATION"
            | "TAINTED_SINK" => Some(Self::HumanApproval),
            "UNCLOSED_RESOURCE" | "IWA_SHAPE_MISMATCH" | "IWA_TYPE_MISMATCH" | "VIEW_CONFLICT"
            | "USE_AFTER_MOVE" => Some(Self::SnapshotFirst),
            "NON_EXHAUSTIVE_MATCH" | "OPON_KEKERE_ASYNC" => Some(Self::BudgetCap),
            _ => None,
        }
    }
}

/// A diagnostic message with severity and wisdom
#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub severity: Severity,
    pub error: LintError,
    pub odu: String,
    pub wisdom: Option<String>,
    pub required_mitigation: Option<Mitigation>,
}

/// The Babalawo - Error diagnosis system
pub struct Babalawo {
    pub diagnostics: Vec<Diagnostic>,
    pub verbose: bool,
    pub include_wisdom: bool,
    pub is_strict: bool,
}

impl Default for Babalawo {
    fn default() -> Self {
        Self::new()
    }
}

impl Babalawo {
    pub fn new() -> Self {
        Self {
            diagnostics: Vec::new(),
            verbose: false,
            include_wisdom: true,
            is_strict: false,
        }
    }

    /// Add a diagnostic with a full span
    pub fn add_full(
        &mut self,
        severity: Severity,
        code: &str,
        msg: &str,
        file: &str,
        span: ifa_types::ast::Span,
    ) {
        let odu_key = ERROR_TO_ODU.get(code).copied().unwrap_or("OKANRAN");

        let wisdom = if self.include_wisdom {
            ODU_WISDOM.get(odu_key).map(|w| w.advice.to_string())
        } else {
            None
        };

        let diagnostic = Diagnostic {
            severity,
            error: LintError::new(code, msg, file, span.line, span.column).with_span(span),
            odu: odu_key.to_string(),
            wisdom,
            required_mitigation: Mitigation::for_code(code),
        };

        self.diagnostics.push(diagnostic);
    }

    pub fn verbose(mut self) -> Self {
        self.verbose = true;
        self
    }

    /// Add a diagnostic with a full span and additional context data
    pub fn add_with_context(
        &mut self,
        severity: Severity,
        code: &str,
        msg: &str,
        file: &str,
        span: ifa_types::ast::Span,
        context: &str,
    ) {
        let odu_key = ERROR_TO_ODU.get(code).copied().unwrap_or("OKANRAN");

        let wisdom = if self.include_wisdom {
            ODU_WISDOM.get(odu_key).map(|w| w.advice.to_string())
        } else {
            None
        };

        let diagnostic = Diagnostic {
            severity,
            error: LintError::new(code, msg, file, span.line, span.column)
                .with_span(span)
                .with_context(context),
            odu: odu_key.to_string(),
            wisdom,
            required_mitigation: Mitigation::for_code(code),
        };

        self.diagnostics.push(diagnostic);
    }

    /// fast mode disables wisdom generation
    pub fn fast(mut self) -> Self {
        self.include_wisdom = false;
        self
    }

    /// Add an error diagnostic
    pub fn error(&mut self, code: &str, msg: &str, file: &str, line: usize, col: usize) {
        self.add_diagnostic(Severity::Error, code, msg, file, line, col);
    }

    /// Add a warning diagnostic
    pub fn warning(&mut self, code: &str, msg: &str, file: &str, line: usize, col: usize) {
        if self.is_strict && code != "AILEWU_BLOCK" {
            self.add_diagnostic(Severity::Error, code, msg, file, line, col);
        } else {
            self.add_diagnostic(Severity::Warning, code, msg, file, line, col);
        }
    }

    /// Add an info diagnostic
    pub fn info(&mut self, code: &str, msg: &str, file: &str, line: usize, col: usize) {
        self.add_diagnostic(Severity::Info, code, msg, file, line, col);
    }

    /// Add a diagnostic at a source span with an explicit severity.
    ///
    /// Unlike [`Babalawo::warning`], this does not promote to an error in
    /// strict mode: the caller has already chosen the severity for the target
    /// tier (a hosted build warns, an embedded build errors).
    pub fn add_at(
        &mut self,
        severity: Severity,
        code: &str,
        msg: &str,
        file: &str,
        span: ifa_types::ast::Span,
    ) {
        let odu_key = ERROR_TO_ODU.get(code).copied().unwrap_or("OKANRAN");

        let wisdom = if self.include_wisdom {
            ODU_WISDOM.get(odu_key).map(|w| w.advice.to_string())
        } else {
            None
        };

        let diagnostic = Diagnostic {
            severity,
            error: LintError::new(code, msg, file, span.line, span.column).with_span(span),
            odu: odu_key.to_string(),
            wisdom,
            required_mitigation: Mitigation::for_code(code),
        };

        self.diagnostics.push(diagnostic);
    }

    fn add_diagnostic(
        &mut self,
        severity: Severity,
        code: &str,
        msg: &str,
        file: &str,
        line: usize,
        col: usize,
    ) {
        let odu_key = ERROR_TO_ODU.get(code).copied().unwrap_or("OKANRAN");

        let wisdom = if self.include_wisdom {
            ODU_WISDOM.get(odu_key).map(|w| w.advice.to_string())
        } else {
            None
        };

        let diagnostic = Diagnostic {
            severity,
            error: LintError::new(code, msg, file, line, col),
            odu: odu_key.to_string(),
            wisdom,
            required_mitigation: Mitigation::for_code(code),
        };

        self.diagnostics.push(diagnostic);
    }

    /// Get error count
    pub fn error_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }

    /// Get warning count
    pub fn warning_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .count()
    }

    /// Check if there are any errors
    pub fn has_errors(&self) -> bool {
        self.error_count() > 0
    }

    /// Format output (minimal by default)
    pub fn format(&self) -> String {
        let mut output = String::new();

        if self.diagnostics.is_empty() {
            return "No issues found. Àṣẹ!\n".to_string();
        }

        output.push_str("babalawo:\n\n");

        for diag in &self.diagnostics {
            let odu_name = ODU_WISDOM
                .get(diag.odu.as_str())
                .map(|w| w.name)
                .unwrap_or("Ọ̀kànràn");

            // Minimal format: error[Odu] file:line:col
            output.push_str(&format!(
                "{}[{}] {}:{}:{}\n",
                diag.severity, odu_name, diag.error.file, diag.error.line, diag.error.column
            ));

            // Message
            output.push_str(&format!("  {}\n", diag.error.message));

            // Wisdom (only if verbose or it's an error)
            if (self.verbose || diag.severity == Severity::Error)
                && let Some(wisdom) = &diag.wisdom
            {
                output.push_str(&format!("  Wisdom: {}\n", wisdom));
            }

            if let Some(mitigation) = diag.required_mitigation {
                output.push_str(&format!("  Mitigation: {:?}\n", mitigation));
            }

            output.push('\n');
        }

        // Summary
        let errors = self.error_count();
        let warnings = self.warning_count();
        output.push_str(&format!(
            "{} error{}, {} warning{}. Àṣẹ!\n",
            errors,
            if errors == 1 { "" } else { "s" },
            warnings,
            if warnings == 1 { "" } else { "s" }
        ));

        output
    }

    /// Format as JSON for IDE integration
    pub fn format_json(&self) -> String {
        let items: Vec<serde_json::Value> = self
            .diagnostics
            .iter()
            .map(|d| {
                serde_json::json!({
                    "severity": d.severity.to_string(),
                    "code": d.error.code,
                    "message": d.error.message,
                    "file": d.error.file,
                    "line": d.error.line,
                    "column": d.error.column,
                    "odu": d.odu,
                    "required_mitigation": d.required_mitigation.map(|m| format!("{:?}", m)),
                })
            })
            .collect();

        serde_json::to_string_pretty(&items).unwrap_or_default()
    }

    /// Format compact (one line per error)
    pub fn format_compact(&self) -> String {
        self.diagnostics
            .iter()
            .map(|d| {
                format!(
                    "{}:{}:{}: {}: {}\n",
                    d.error.file, d.error.line, d.error.column, d.severity, d.error.message
                )
            })
            .collect()
    }

    /// Format with source-code snippets, carets, and ANSI colors.
    /// Pass the original source text to render the offending lines.
    #[allow(clippy::needless_range_loop)]
    pub fn format_with_source(&self, source: &str) -> String {
        let source_lines: Vec<&str> = source.lines().collect();
        let mut output = String::new();

        if self.diagnostics.is_empty() {
            return "\x1b[1mNo issues found. Àṣẹ!\x1b[0m\n".to_string();
        }

        output.push_str("\x1b[1mbabalawo:\x1b[0m\n\n");
        let reset = "\x1b[0m";

        for diag in &self.diagnostics {
            let odu_name = ODU_WISDOM
                .get(diag.odu.as_str())
                .map(|w| w.name)
                .unwrap_or("Ọ̀kànràn");

            let color = match diag.severity {
                Severity::Error => "\x1b[31m",
                Severity::Warning => "\x1b[33m",
                _ => "\x1b[36m",
            };

            // Severity + code
            output.push_str(&format!(
                "{}{}[{}]{} {}:{}:{}\n",
                color,
                diag.severity,
                odu_name,
                reset,
                diag.error.file,
                diag.error.line,
                diag.error.column,
            ));

            // Source annotation
            let line_i = diag.error.line.max(1) - 1;
            if line_i < source_lines.len() {
                // Location arrow
                output.push_str(&format!(
                    " {} {}:{}:{}\n",
                    "\x1b[36m-->\x1b[0m", diag.error.file, diag.error.line, diag.error.column
                ));
                output.push_str("   \x1b[36m|\x1b[0m\n");

                // Context lines: show line before, error line, line after
                let context_start = if line_i > 0 { line_i - 1 } else { line_i };
                let context_end = (line_i + 2).min(source_lines.len());

                // Calculate line number width for alignment
                let line_width = (context_end + 1).to_string().len();

                for i in context_start..context_end {
                    let is_error_line = i == line_i;
                    let lineno = i + 1;
                    let marker = if is_error_line {
                        format!(
                            "\x1b[{}m >\x1b[0m",
                            if diag.severity == Severity::Error {
                                "31"
                            } else {
                                "33"
                            }
                        )
                    } else {
                        "   ".to_string()
                    };
                    let gutter = format!("{:>width$}", lineno, width = line_width);
                    output.push_str(&format!(
                        "{}{} {} {}\n",
                        marker, "\x1b[36m|\x1b[0m", gutter, source_lines[i]
                    ));

                    // Caret line
                    if is_error_line {
                        let col = diag
                            .error
                            .column
                            .max(1)
                            .min(source_lines[i].len().saturating_add(1));
                        let padding =
                            " ".repeat(gutter.len().saturating_add(col).saturating_add(1));
                        let caret = format!(
                            "{}{}{}^{}{} {}",
                            "  ", "\x1b[36m|\x1b[0m", padding, color, reset, diag.error.message
                        );
                        output.push_str(&format!("{}\n", caret));
                    }
                }
                output.push_str("   \x1b[36m|\x1b[0m\n");
            }

            // Notes
            for note in &diag.error.notes {
                output.push_str(&format!(
                    "    {} {}: {}\n",
                    "\x1b[36m=\x1b[0m", "\x1b[1mnote\x1b[0m", note
                ));
            }

            // Wisdom
            if (self.verbose || diag.severity == Severity::Error)
                && let Some(wisdom) = &diag.wisdom
            {
                output.push_str(&format!(
                    "    {} {}: {}\n",
                    "\x1b[36m=\x1b[0m", "\x1b[1mọ̀rọ̀\x1b[0m", wisdom
                ));
            }

            if let Some(mitigation) = diag.required_mitigation {
                output.push_str(&format!("  Mitigation: {:?}\n", mitigation));
            }

            output.push('\n');
        }

        // Summary
        let errors = self.error_count();
        let warnings = self.warning_count();
        let summary_color = if errors > 0 { "\x1b[31m" } else { "\x1b[32m" };
        output.push_str(&format!(
            "{}{} error{}, {} warning{}.{} Àṣẹ!\n",
            summary_color,
            errors,
            if errors == 1 { "" } else { "s" },
            warnings,
            if warnings == 1 { "" } else { "s" },
            reset,
        ));

        output
    }
}

impl fmt::Display for Babalawo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.format())
    }
}

/// Structured documentation for a Babalawo diagnostic rule (`ifa explain`).
#[derive(Debug, Clone, Copy)]
pub struct RuleDoc {
    pub code: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub remedy: &'static str,
    pub example_bad: &'static str,
    pub example_good: &'static str,
}

/// Full resolved explanation for a diagnostic rule, enriched with Odù wisdom and mitigation.
#[derive(Debug, Clone)]
pub struct RuleExplanation {
    pub doc: &'static RuleDoc,
    pub odu: &'static str,
    pub wisdom: Option<&'static str>,
    pub mitigation: Option<Mitigation>,
}

const RULE_DOCS: &[RuleDoc] = &[
    RuleDoc {
        code: "UNDEFINED_VARIABLE",
        title: "Use of undeclared variable",
        summary: "An identifier was referenced before any 'ayanmo' or 'ayanfe' declaration in the active scope.",
        remedy: "Declare the variable with 'ayanmo name = ...;' before reading or assigning it.",
        example_bad: "Irosu.fo(x);",
        example_good: "ayanmo x = 42;\nIrosu.fo(x);",
    },
    RuleDoc {
        code: "UNUSED_VARIABLE",
        title: "Unused local binding",
        summary: "A declared variable is never read in its scope.",
        remedy: "Use the binding, remove it, or prefix its name with '_' if intentionally unused.",
        example_bad: "ayanmo temp = 10;",
        example_good: "ayanmo _temp = 10;",
    },
    RuleDoc {
        code: "EXPLICIT_MOVE_REQUIRED",
        title: "Actor boundary requires explicit ownership transfer",
        summary: "Passing a non-scalar identifier to Osa.ran/send or Osa.ise/spawn requires an explicit 'yanda' (or 'free') move.",
        remedy: "Wrap the argument in 'yanda <var>' (or annotate scalar parameters with ': Int' / ': Float' / ': Bool').",
        example_bad: "ayanmo actor = \"w\";\nayanmo payload = [1];\nOsa.send(actor, payload);",
        example_good: "ayanmo actor = \"w\";\nayanmo payload = [1];\nOsa.send(actor, yanda payload);",
    },
    RuleDoc {
        code: "UNUSED_FUTURE",
        title: "Discarded async future will not execute",
        summary: "A future returned by Osa.* or a 'daro ese' call was dropped as a statement without awaiting.",
        remedy: "Wrap the call in Osa.duro(...) or await it with 'reti' inside a 'daro ese' function.",
        example_bad: "Osa.sun(100);",
        example_good: "Osa.duro(Osa.sun(100));",
    },
    RuleDoc {
        code: "AWAIT_OUTSIDE_ASYNC",
        title: "'reti' used outside an async function",
        summary: "The 'reti' await keyword is only valid inside functions declared with 'daro ese'.",
        remedy: "Move the await into a 'daro ese' function, or use Osa.duro(...) at synchronous call sites.",
        example_bad: "ayanmo x = reti Osa.sun(50);",
        example_good: "daro ese wait() -> effects(Impure, Async) {\n    reti Osa.sun(50);\n}",
    },
    RuleDoc {
        code: "NON_EXHAUSTIVE_MATCH",
        title: "Match expression/statement does not cover all variants",
        summary: "A 'match'/'yàn' block over Ire/Ibi or an enum omits one or more variants and has no '_' wildcard arm.",
        remedy: "Handle every variant explicitly or add a '_' wildcard fallback arm.",
        example_bad: "ayanmo res = ire(1);\nmatch (res) {\n    Ire(v) => { Irosu.fo(v); }\n}",
        example_good: "ayanmo res = ire(1);\nmatch (res) {\n    Ire(v) => { Irosu.fo(v); }\n    Ibi(e) => { Irosu.fo(e); }\n}",
    },
    RuleDoc {
        code: "NON_ITERABLE",
        title: "'fun ... ninu' requires an iterable value",
        summary: "For-in loops only iterate over List and Str values.",
        remedy: "Iterate over a List/Str directly, or use Ogunda.awon_kokoro(map) for Map keys.",
        example_bad: "ayanmo my_map: Map = {\"a\": 1};\nfun k ninu my_map { Irosu.fo(k); }",
        example_good: "ayanmo my_map: Map = {\"a\": 1};\nfun k ninu Ogunda.awon_kokoro(my_map) { Irosu.fo(k); }",
    },
    RuleDoc {
        code: "USE_AFTER_MOVE",
        title: "Variable used after explicit move",
        summary: "A binding transferred via 'yanda' or 'free' cannot be read again along that control-flow path.",
        remedy: "Consume the value once at its final use, or re-bind a new value before reusing the name.",
        example_bad: "ayanmo w = \"w\";\nayanmo msg = [1];\nOsa.send(w, yanda msg);\nIrosu.fo(msg);",
        example_good: "ayanmo w = \"w\";\nayanmo msg = [1];\nOsa.send(w, yanda msg);",
    },
    RuleDoc {
        code: "UNCLOSED_RESOURCE",
        title: "Resource handle may leak without closing",
        summary: "An opened file/socket/channel resource is not closed or guarded across all exit paths.",
        remedy: "Close the handle explicitly or wrap cleanup in 'defer { ... }' / 'ebo { ... }'.",
        example_bad: "ayanmo f = Odi.si(\"data.txt\");",
        example_good: "ayanmo f = Odi.si(\"data.txt\");\ndefer { Odi.pa(f); }",
    },
    RuleDoc {
        code: "CAPABILITY_UNDECLARED",
        title: "Effectful Odù call lacks declared capability",
        summary: "A call touches an Ofun capability (ReadFiles, WriteFiles, Network, Execute, etc.) not declared in the policy/manifest.",
        remedy: "Declare the capability in ifa.toml [capabilities] and pass the matching --allow-* flag at runtime.",
        example_bad: "Otura.gba(\"https://example.com\"); // without network capability",
        example_good: "// Declare network in ifa.toml and run with --allow-net example.com",
    },
    RuleDoc {
        code: "TABOO_VIOLATION",
        title: "Forbidden Odù call sequence (Èèwọ̀)",
        summary: "Control flow crossed a sequence forbidden by a 'taboo: A -> B;' / 'èèwọ̀:' directive.",
        remedy: "Separate the conflicting domains or obtain explicit review/mitigation.",
        example_bad: "taboo: Ose -> Odi;\nOse.ya(1, 1);\nOdi.ka(\"x\");",
        example_good: "// Keep taboo-separated domains in distinct audited steps",
    },
    RuleDoc {
        code: "TABOO_UNSAFE_FFI",
        title: "Unsafe FFI/bridge call forbidden by taboo policy",
        summary: "An external bridge or FFI invocation violated a strict taboo policy.",
        remedy: "Remove the forbidden bridge call or run under an explicitly authorized policy.",
        example_bad: "// Calling native/FFI bridge under strict taboo",
        example_good: "// Use pure Odù stdlib operations or approved bridge policy",
    },
    RuleDoc {
        code: "UNSAFE_OUTSIDE_AILEWU",
        title: "Unsafe operation outside 'ailewu' block",
        summary: "Low-level pointer allocation/dereference or unsafe FFI requires an explicit 'ailewu { ... }' block.",
        remedy: "Move the unsafe operation inside an 'ailewu { ... }' block and ensure human review.",
        example_bad: "ayanmo p = alloc(1);",
        example_good: "ailewu {\n    ayanmo p = alloc(1);\n}",
    },
    RuleDoc {
        code: "VISIBILITY_VIOLATION",
        title: "Access to private module member",
        summary: "Attempted to access a private ('ikoko') symbol from outside its defining module.",
        remedy: "Mark the symbol 'gbangba' (public) if it is part of the module's API.",
        example_bad: "// Calling non-gbangba helper from another module",
        example_good: "gbangba ese helper() { pada 1; }",
    },
    RuleDoc {
        code: "EMBEDDED_FEATURE",
        title: "Feature unsupported on embedded target profile",
        summary: "Closures, async/await, try/catch, collections, or imports are disallowed on Target::EmbeddedTier0/Tier1.",
        remedy: "Rewrite using Tier-0/1 constructs (functions, loops, scalars, MMIO) or target Native/Wasm.",
        example_bad: "gbiyanju { ayanmo x = 1; } gba (e) { }",
        example_good: "ayanmo x = 1;",
    },
    RuleDoc {
        code: "DIVISION_BY_ZERO",
        title: "Static division by zero",
        summary: "A division or modulo expression has a literal zero divisor.",
        remedy: "Guard the divisor against zero before dividing.",
        example_bad: "ayanmo z = x / 0;",
        example_good: "ti (d != 0) { ayanmo z = x / d; }",
    },
    RuleDoc {
        code: "TAINTED_SINK",
        title: "Unverified input flows into sensitive sink",
        summary: "Data from an untrusted source (Ogbe.args, Ogbe.ayika, Irosu.gbo, Odi.ka, Otura.gba) reached a command, filesystem write, or network sink without validation.",
        remedy: "Pass the input through a validator/sanitizer (e.g. Ika.trim, Ika.yi_pada_json, Oturupon.to_int, or validate_*(...)) before the sink.",
        example_bad: "ayanmo user = Irosu.gbo(\"? \");\nOgunda.sise(user);",
        example_good: "ayanmo user = Ika.trim(Irosu.gbo(\"? \"));\nOgunda.sise(user);",
    },
    RuleDoc {
        code: "AILEWU_BLOCK",
        title: "Unsafe 'ailewu' block detected",
        summary: "An 'ailewu { ... }' block bypasses standard memory/pointer safety checks and triggers a review warning.",
        remedy: "Keep 'ailewu' blocks minimal and audit all pointer/MMIO operations inside them.",
        example_bad: "ailewu { ayanmo p = alloc(1); }",
        example_good: "ayanmo x = 1;",
    },
    RuleDoc {
        code: "DEFER_BREAK",
        title: "'break' inside a 'defer' block",
        summary: "Control-flow 'break' cannot jump out of a deferred cleanup block.",
        remedy: "Move loop control outside 'defer { ... }'.",
        example_bad: "nigba (otito) { defer { kuro; } }",
        example_good: "nigba (otito) { kuro; }",
    },
    RuleDoc {
        code: "DEFER_CONTINUE",
        title: "'continue' inside a 'defer' block",
        summary: "Control-flow 'continue' cannot jump out of a deferred cleanup block.",
        remedy: "Move loop control outside 'defer { ... }'.",
        example_bad: "nigba (otito) { defer { tesiwaju; } }",
        example_good: "nigba (otito) { tesiwaju; }",
    },
    RuleDoc {
        code: "DEFER_RETURN",
        title: "'pada'/'return' inside a 'defer' block",
        summary: "A 'defer' block cannot return from the enclosing function.",
        remedy: "Return from the enclosing function body instead of inside 'defer { ... }'.",
        example_bad: "ese f() { defer { pada 1; } }",
        example_good: "ese f() { pada 1; }",
    },
    RuleDoc {
        code: "EBO_RETURN",
        title: "'pada'/'return' inside an 'ebo' cleanup block",
        summary: "An 'ebo' cleanup block must run to completion and cannot return early.",
        remedy: "Perform cleanup in 'ebo { ... }' and return outside it.",
        example_bad: "ese f() { ebo \"cleanup\" { pada 1; } }",
        example_good: "ese f() { ebo \"cleanup\" { Irosu.fo(\"done\"); } pada 1; }",
    },
    RuleDoc {
        code: "EFFECT_VIOLATION",
        title: "Undeclared side effect in function",
        summary: "A function with an explicit '-> effects(...)' clause performed an effect not listed in its signature.",
        remedy: "Add the required effect to the function's 'effects(...)' declaration or remove the effectful call.",
        example_bad: "ese f() -> effects(Pure) { Irosu.fo(\"hi\"); }",
        example_good: "ese f() -> effects(Impure) { Irosu.fo(\"hi\"); }",
    },
    RuleDoc {
        code: "INTEGER_OVERFLOW",
        title: "Compile-time integer overflow",
        summary: "A constant integer arithmetic expression overflows 64-bit signed integer bounds.",
        remedy: "Use smaller operands or arbitrary-precision Obara big-int operations.",
        example_bad: "ayanmo x = 9223372036854775807 + 1;",
        example_good: "ayanmo x = 9223372036854775807;",
    },
    RuleDoc {
        code: "INVALID_PARAM_ORDER",
        title: "Required parameter follows defaulted parameter",
        summary: "A function parameter without a default value appeared after a parameter with a default value.",
        remedy: "Place all parameters with default values at the end of the parameter list.",
        example_bad: "ese f(a = 1, b) { pada a + b; }",
        example_good: "ese f(b, a = 1) { pada a + b; }",
    },
    RuleDoc {
        code: "IWA_SHAPE_MISMATCH",
        title: "Protocol method signature mismatch",
        summary: "An implementing method does not match the parameter count declared by its 'iwa' protocol.",
        remedy: "Match the parameter arity and shape of the 'iwa' protocol method.",
        example_bad: "// Implementation method arity differs from iwa declaration",
        example_good: "iwa Logger { log(msg: Str); }",
    },
    RuleDoc {
        code: "IWA_TYPE_MISMATCH",
        title: "Protocol method type mismatch",
        summary: "An implementing method's parameter or return type disagrees with its 'iwa' protocol.",
        remedy: "Align parameter and return type annotations with the 'iwa' protocol.",
        example_bad: "// Implementation type differs from iwa declaration",
        example_good: "iwa Logger { log(msg: Str); }",
    },
    RuleDoc {
        code: "MAX_RECURSION_DEPTH",
        title: "Static analyzer recursion limit exceeded",
        summary: "Deeply nested expressions or statements exceeded Babalawo's analysis depth bound.",
        remedy: "Flatten deeply nested blocks or split into helper functions.",
        example_bad: "// Excessively nested expression tree",
        example_good: "ayanmo x = 1 + 2;",
    },
    RuleDoc {
        code: "MAYBE_USE_AFTER_MOVE",
        title: "Variable may be used after move on one branch",
        summary: "A binding was moved with 'yanda'/'free' in one conditional branch and read afterward.",
        remedy: "Ensure the binding is re-initialized on all branches before reading it again.",
        example_bad: "ti (c) { Osa.send(w, yanda x); }\nIrosu.fo(x);",
        example_good: "ti (c) { Osa.send(w, yanda x); }",
    },
    RuleDoc {
        code: "MISSING_RETURN",
        title: "Non-void function missing return path",
        summary: "A function with a non-void return type can exit without executing a 'pada'/'return' statement.",
        remedy: "Ensure every control-flow path returns a value of the declared type.",
        example_bad: "ese f(x: Int) -> Int { ti (x > 0) { pada x; } }",
        example_good: "ese f(x: Int) -> Int { ti (x > 0) { pada x; } pada 0; }",
    },
    RuleDoc {
        code: "MUTABLE_BORROW_ACROSS_DARO",
        title: "Mutable borrow held across 'reti' await point",
        summary: "A mutable borrow or view cannot remain active across an asynchronous suspension point.",
        remedy: "Release or finish using the mutable borrow before awaiting with 'reti'.",
        example_bad: "// Mutable borrow held across reti",
        example_good: "daro ese f() { reti Osa.sun(1); }",
    },
    RuleDoc {
        code: "OPON_KEKERE_ASYNC",
        title: "Async/concurrency disallowed under #opon kekere",
        summary: "The minimal '#opon kekere' memory profile forbids async tasks and actor spawning.",
        remedy: "Use '#opon arinrin' or '#opon nla', or remove async/actor calls.",
        example_bad: "#opon kekere;\nOsa.sun(10);",
        example_good: "#opon arinrin;\nOsa.duro(Osa.sun(10));",
    },
    RuleDoc {
        code: "PARALLEL_MUTATION",
        title: "Shared mutable state inside parallel loop",
        summary: "A 'parallel' loop body mutates a variable captured from an outer scope.",
        remedy: "Keep mutations local to each iteration or aggregate results after the loop.",
        example_bad: "// Mutating outer binding inside parallel loop",
        example_good: "ayanmo total = 0;",
    },
    RuleDoc {
        code: "PARALLEL_SIDE_EFFECT",
        title: "Side effect inside parallel loop",
        summary: "A 'parallel' loop body performs I/O or other impure side effects.",
        remedy: "Keep parallel iterations pure and perform I/O sequentially outside the loop.",
        example_bad: "// Performing I/O inside parallel loop",
        example_good: "Irosu.fo(\"done\");",
    },
    RuleDoc {
        code: "REGION_ESCAPE",
        title: "Pointer or view escapes its 'ailewu' region",
        summary: "A pointer or view created inside an 'ailewu' block is returned or stored into an outer scope.",
        remedy: "Keep region-backed pointers and views confined to their owning 'ailewu' scope.",
        example_bad: "// Returning a region view from ailewu",
        example_good: "ailewu { ayanmo p = alloc(1); }",
    },
    RuleDoc {
        code: "TRY_ON_NON_RESULT",
        title: "'?' operator applied to non-Result value",
        summary: "The postfix '?' error-propagation operator requires an Ire/Ibi Result value.",
        remedy: "Wrap fallible values in 'ire(...)' / 'ibi(...)' or remove '?'.",
        example_bad: "ayanmo x = 42?;",
        example_good: "ayanmo x = ire(42);",
    },
    RuleDoc {
        code: "TYPE_MISMATCH",
        title: "Static type mismatch",
        summary: "An expression's inferred or annotated type does not match the expected type.",
        remedy: "Provide a value of the expected type or update the type annotation.",
        example_bad: "ayanmo n: Int = \"hello\";",
        example_good: "ayanmo n: Int = 42;",
    },
    RuleDoc {
        code: "UNAUTHORIZED_ESCAPE",
        title: "Value escapes isolated 'iso' or actor boundary",
        summary: "A non-sendable or borrowed reference attempted to escape an isolated context.",
        remedy: "Transfer ownership explicitly with 'yanda' or copy scalar values.",
        example_bad: "// Returning borrowed reference out of iso",
        example_good: "ayanmo x = 1;",
    },
    RuleDoc {
        code: "UNINITIALIZED",
        title: "Variable read before initialization",
        summary: "A declared variable is read along a path where it has not yet been assigned a value.",
        remedy: "Initialize the variable when declaring it or before its first read.",
        example_bad: "// Reading uninitialized binding",
        example_good: "ayanmo x = 0;\nIrosu.fo(x);",
    },
    RuleDoc {
        code: "UNKNOWN_IWA",
        title: "Reference to unknown 'iwa' protocol",
        summary: "A protocol conformance or constraint names an 'iwa' interface that is not in scope.",
        remedy: "Define or import the 'iwa' protocol before referencing it.",
        example_bad: "// Referencing undefined iwa protocol",
        example_good: "iwa Greeter { greet(); }",
    },
    RuleDoc {
        code: "UNKNOWN_MEMBER",
        title: "Access to unknown field or member",
        summary: "Accessed a field on a struct or enum that is not declared on that type.",
        remedy: "Check the field/variant spelling against the struct or enum definition.",
        example_bad: "// Accessing nonexistent member",
        example_good: "struct Point { x: Int, y: Int }",
    },
    RuleDoc {
        code: "UNKNOWN_MODULE_METHOD",
        title: "Unknown method on Odù domain",
        summary: "Called a method name that does not exist on the target Odù standard library domain.",
        remedy: "Check the Odù domain reference (Ch 30) for valid Yorùbá and English method names.",
        example_bad: "Ogbe.nonexistent();",
        example_good: "Ogbe.bere();",
    },
    RuleDoc {
        code: "UNSAFE_ESCAPE_WARNING",
        title: "Potential pointer escape inside 'ailewu'",
        summary: "A pointer or reference inside 'ailewu' may outlive its allocation.",
        remedy: "Ensure pointers do not outlive their backing allocation.",
        example_bad: "// Pointer potentially escaping scope",
        example_good: "ailewu { ayanmo p = alloc(1); }",
    },
    RuleDoc {
        code: "UNSUPPORTED_BORROW",
        title: "Unsupported borrow form",
        summary: "Used a borrow form (such as '&mut') that is unsupported in the current execution profile.",
        remedy: "Use value passing or 'yanda' move semantics in hosted mode.",
        example_bad: "// Unsupported &mut borrow in hosted mode",
        example_good: "ayanmo x = 1;",
    },
    RuleDoc {
        code: "VIEW_CONFLICT",
        title: "Conflicting region/view borrow",
        summary: "A mutable or exclusive view overlaps with another active view on the same region.",
        remedy: "Release the existing view before creating a conflicting view.",
        example_bad: "// Overlapping views on the same region",
        example_good: "// Scope views sequentially",
    },
    RuleDoc {
        code: "VIEW_ESCAPE",
        title: "View escapes its backing region",
        summary: "A read/write view outlives the 'ailewu' region that created it.",
        remedy: "Consume and release views within the same 'ailewu' scope.",
        example_bad: "// Returning a view outside ailewu",
        example_good: "ailewu { ayanmo p = alloc(1); }",
    },
    RuleDoc {
        code: "YANDA_SHARED_STATE",
        title: "Invalid 'yanda' move of shared state",
        summary: "Attempted to move a shared or aliased binding with 'yanda' where ownership transfer is invalid.",
        remedy: "Move only uniquely owned local bindings with 'yanda'.",
        example_bad: "// Moving shared state with yanda",
        example_good: "ayanmo msg = [1];\nOsa.send(\"w\", yanda msg);",
    },
];

/// Return all documented diagnostic rules in stable order.
pub fn all_rule_docs() -> &'static [RuleDoc] {
    RULE_DOCS
}

/// Look up a diagnostic rule explanation by code (case-insensitive).
pub fn explain_rule(code: &str) -> Option<RuleExplanation> {
    let normalized = code.trim().to_ascii_uppercase();
    let doc = RULE_DOCS.iter().find(|r| r.code == normalized)?;
    let odu_key = ERROR_TO_ODU.get(doc.code).copied().unwrap_or("OGBE");
    let wisdom_entry = ODU_WISDOM.get(odu_key);
    Some(RuleExplanation {
        doc,
        odu: wisdom_entry.map(|w| w.name).unwrap_or(odu_key),
        wisdom: wisdom_entry.map(|w| w.advice),
        mitigation: Mitigation::for_code(doc.code),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_babalawo_error() {
        let mut baba = Babalawo::new();
        baba.error(
            "UNDEFINED_VARIABLE",
            "Variable 'x' not defined",
            "test.ifa",
            10,
            5,
        );

        assert_eq!(baba.error_count(), 1);
        assert!(baba.has_errors());

        let output = baba.format();
        assert!(output.contains("error (Ibi)[Ogbè]"));
        assert!(output.contains("Variable 'x' not defined"));
    }

    #[test]
    fn test_babalawo_warning() {
        let mut baba = Babalawo::new();
        baba.warning(
            "UNUSED_VARIABLE",
            "Variable 'temp' is unused",
            "test.ifa",
            5,
            10,
        );

        assert_eq!(baba.warning_count(), 1);
        assert!(!baba.has_errors());
    }

    #[test]
    fn test_compact_format() {
        let mut baba = Babalawo::new();
        baba.error(
            "DIVISION_BY_ZERO",
            "Cannot divide by zero",
            "math.ifa",
            25,
            15,
        );

        let compact = baba.format_compact();
        assert!(compact.contains("math.ifa:25:15: error (Ibi): Cannot divide by zero"));
    }

    #[test]
    fn test_explain_rule_covers_mitigated_codes() {
        for code in [
            "TABOO_VIOLATION",
            "TABOO_UNSAFE_FFI",
            "UNSAFE_OUTSIDE_AILEWU",
            "CAPABILITY_UNDECLARED",
            "VISIBILITY_VIOLATION",
            "UNCLOSED_RESOURCE",
            "IWA_SHAPE_MISMATCH",
            "IWA_TYPE_MISMATCH",
            "VIEW_CONFLICT",
            "USE_AFTER_MOVE",
            "NON_EXHAUSTIVE_MATCH",
            "OPON_KEKERE_ASYNC",
            "EXPLICIT_MOVE_REQUIRED",
            "UNUSED_FUTURE",
        ] {
            let exp = explain_rule(code)
                .unwrap_or_else(|| panic!("expected explain_rule entry for {code}"));
            assert_eq!(exp.doc.code, code);
            assert!(
                explain_rule(&code.to_ascii_lowercase()).is_some(),
                "explain_rule should be case-insensitive for {code}"
            );
        }
        assert!(explain_rule("NO_SUCH_RULE_CODE").is_none());
    }

    #[test]
    fn test_rule_doc_examples_match_analyzer() {
        let checked_rules = [
            "UNDEFINED_VARIABLE",
            "UNUSED_VARIABLE",
            "EXPLICIT_MOVE_REQUIRED",
            "UNUSED_FUTURE",
            "AWAIT_OUTSIDE_ASYNC",
            "NON_EXHAUSTIVE_MATCH",
            "NON_ITERABLE",
            "USE_AFTER_MOVE",
            "UNSAFE_OUTSIDE_AILEWU",
            "TABOO_VIOLATION",
            "EMBEDDED_FEATURE",
            "TAINTED_SINK",
        ];

        for code in checked_rules {
            let exp = explain_rule(code).expect("rule must exist");
            let bad_prog = ifa_parser::parse(exp.doc.example_bad)
                .unwrap_or_else(|e| panic!("example_bad for {code} failed to parse: {e}"));
            let good_prog = ifa_parser::parse(exp.doc.example_good)
                .unwrap_or_else(|e| panic!("example_good for {code} failed to parse: {e}"));

            let cfg = if code == "EMBEDDED_FEATURE" {
                crate::BabalawoConfig {
                    target: ifa_types::target::Target::EmbeddedTier0,
                    include_wisdom: false,
                    taboos: Vec::new(),
                }
            } else {
                crate::BabalawoConfig::default()
            };

            let (bad_baba, _) = crate::analyze_program(&bad_prog, "bad.ifa", cfg.clone());
            let (good_baba, _) = crate::analyze_program(&good_prog, "good.ifa", cfg);

            // For rules that depend on variable pre-declaration in snippets (e.g. EXPLICIT_MOVE_REQUIRED),
            // verify parsing + absence of the target rule on example_good.
            assert!(
                !good_baba.diagnostics.iter().any(|d| d.error.code == code),
                "example_good for {code} must not trigger {code}: {:?}",
                good_baba.diagnostics
            );
            if matches!(
                code,
                "UNDEFINED_VARIABLE"
                    | "UNUSED_VARIABLE"
                    | "EXPLICIT_MOVE_REQUIRED"
                    | "UNUSED_FUTURE"
                    | "AWAIT_OUTSIDE_ASYNC"
                    | "NON_EXHAUSTIVE_MATCH"
                    | "NON_ITERABLE"
                    | "USE_AFTER_MOVE"
                    | "UNSAFE_OUTSIDE_AILEWU"
                    | "TABOO_VIOLATION"
                    | "EMBEDDED_FEATURE"
                    | "TAINTED_SINK"
            ) {
                assert!(
                    bad_baba.diagnostics.iter().any(|d| d.error.code == code),
                    "example_bad for {code} must trigger {code}: {:?}",
                    bad_baba.diagnostics
                );
            }
        }
    }
}
