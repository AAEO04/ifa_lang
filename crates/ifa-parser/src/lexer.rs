//! # Ifá-Lang Lexer
//!
//! Tokenizer for Ifá-Lang source code using logos.
//! Handles Yoruba diacritics and ASCII aliases.

use logos::Logos;
use std::fmt;

/// Normalize Yoruba text to ASCII for matching
fn normalize_yoruba(text: &str) -> String {
    text.to_lowercase()
        .replace('ẹ', "e")
        .replace('ọ', "o")
        .replace('ṣ', "s")
        .replace(['à', 'á'], "a")
        .replace(['è', 'é'], "e")
        .replace(['ì', 'í'], "i")
        .replace(['ò', 'ó'], "o")
        .replace(['ù', 'ú'], "u")
        .replace(['̀', '́', '̣'], "")
}

/// Map identifier text to an Odù domain when it is a reserved domain name.
fn classify_domain(slice: &str) -> Option<OduDomain> {
    let normalized = normalize_yoruba(slice);
    let lower = slice.to_lowercase();

    match normalized.as_str() {
        // Yoruba names
        "ogbe" => Some(OduDomain::Ogbe),
        "oyeku" => Some(OduDomain::Oyeku),
        "iwori" => Some(OduDomain::Iwori),
        "odi" => Some(OduDomain::Odi),
        "irosu" => Some(OduDomain::Irosu),
        "owonrin" => Some(OduDomain::Owonrin),
        "obara" => Some(OduDomain::Obara),
        "okanran" => Some(OduDomain::Okanran),
        "ogunda" => Some(OduDomain::Ogunda),
        "osa" => Some(OduDomain::Osa),
        "ika" => Some(OduDomain::Ika),
        "oturupon" => Some(OduDomain::Oturupon),
        "otura" => Some(OduDomain::Otura),
        "irete" => Some(OduDomain::Irete),
        "ose" => Some(OduDomain::Ose),
        "ofun" => Some(OduDomain::Ofun),
        "opele" => Some(OduDomain::Opele),
        _ => {
            // Standard programming aliases (match docgen.rs canonical English aliases)
            match lower.as_str() {
                // Ogbe (1111) - System/Lifecycle
                "system" | "lifecycle" => Some(OduDomain::Ogbe),

                // Oyeku (0000) - Exit/Cleanup
                "exit" => Some(OduDomain::Oyeku),

                // Iwori (0110) - Time/DateTime
                "time" | "datetime" => Some(OduDomain::Iwori),

                // Odi (1001) - File I/O
                "file" | "fs" | "io" => Some(OduDomain::Odi),

                // Irosu (1100) - Console/Logging
                "log" | "fmt" => Some(OduDomain::Irosu),

                // Owonrin (0011) - Random
                "random" | "rand" => Some(OduDomain::Owonrin),

                // Obara (1000) - Math (Addition/Multiplication)
                "math" => Some(OduDomain::Obara),

                // Okanran (0001) - Errors
                "error" | "err" => Some(OduDomain::Okanran),

                // Ogunda (1110) - Arrays/Collections
                "array" | "vec" | "list" => Some(OduDomain::Ogunda),

                // Osa (0111) - Flow/Concurrency
                "flow" | "async" | "thread" => Some(OduDomain::Osa),

                // Ika (0100) - Strings
                "string" | "str" => Some(OduDomain::Ika),

                // Oturupon (0010) - Reduce/Division
                "reduce" | "math_sub" => Some(OduDomain::Oturupon),

                // Otura (1011) - Net/Networking
                "net" | "http" => Some(OduDomain::Otura),

                // Irete (1101) - Crypto
                "crypto" | "hash" => Some(OduDomain::Irete),

                // Ose (1010) - UI/Graphics
                "ui" | "tui" => Some(OduDomain::Ose),

                // Ofun (0101) - Root/Permissions
                "root" | "perm" | "auth" => Some(OduDomain::Ofun),

                // Opele - Divination/Compound Odù
                "opele" | "oracle" => Some(OduDomain::Opele),

                // Coop - FFI Bridge
                "ffi" | "bridge" => Some(OduDomain::Coop),

                // Sys (11011) - System Info
                "sys" => Some(OduDomain::Sys),
                "cpu" | "parallel" => Some(OduDomain::Cpu),
                "gpu" | "compute" => Some(OduDomain::Gpu),
                "storage" | "kv" | "db" => Some(OduDomain::Storage),

                // Note: audio/sound → Irosu (console I/O domain handles audio output)
                // Note: stacks (backend, frontend, ml, gamedev, iot, video)
                // are library identifiers — classified as Identifier, not Domain.
                _ => None,
            }
        }
    }
}

/// The 16 Odù domains + Infrastructure + Stacks
// The 16 Odù domains + Infrastructure + Stacks
// Moved to ifa_types::OduDomain
pub use ifa_types::OduDomain;

/// Token types for Ifá-Lang
#[derive(Logos, Debug, Clone, PartialEq)]
#[logos(skip r"[ \t\r]+")] // Skip whitespace
pub enum Token {
    // ═══════════════════════════════════════════════════════════════════════
    // KEYWORDS (Reserved)
    // ═══════════════════════════════════════════════════════════════════════

    // Variable declaration
    #[token("ayanmo")]
    #[token("àyànmọ́")]
    #[token("let")]
    Let,

    #[token("const")]
    #[token("ayanfe")]
    #[token("àyànfẹ́")]
    Const,

    // Control flow
    #[token("ti")]
    #[token("bí")]
    #[token("if")]
    If,

    #[token("bibẹkọ")]
    #[token("bíbẹ́kọ́")]
    #[token("else")]
    Else,

    #[token("fun")]
    #[token("for")]
    For,

    #[token("nigba")]
    #[token("while")]
    While,

    #[token("pada")]
    #[token("return")]
    Return,

    #[token("da")]
    #[token("break")]
    Break,

    #[token("ta")] // canonical throw
    #[token("tá")]
    #[token("throw")]
    Throw,

    #[token("tesiwaju")] // canonical Yoruba (spec §3.4)
    #[token("bayan")] // Yoruba alias
    #[token("continue")]
    Continue,

    #[token("match")]
    Match,

    // Error Handling
    #[token("gbiyanju")]
    #[token("gbìyànjú")]
    #[token("try")]
    Gbiyanju,

    #[token("gba")] // Catch (Yoruba: "accept/take")
    #[token("gbà")]
    #[token("catch")]
    Gba,

    // Function/class
    #[token("ese")]
    #[token("ẹsẹ")]
    #[token("fn")]
    #[token("function")]
    #[token("def")]
    Function,

    #[token("odu")]
    #[token("ọdù")]
    #[token("class")]
    Class,

    #[token("iranti")]
    #[token("ìrántí")]
    #[token("memoize")]
    Iranti,

    #[token("iwa")]
    #[token("ìwà")]
    #[token("protocol")]
    #[token("interface")]
    Iwa,

    // Async
    #[token("daro")]
    #[token("dàrò")]
    #[token("async")]
    Async,

    #[token("reti")] // canonical await (spec §3.4 ratified)
    #[token("rẹti")]
    #[token("await")]
    Await,

    #[token("iba")]
    #[token("ìbà")]
    #[token("import")]
    Import,

    // Boolean
    #[token("otito")]
    #[token("true")]
    True,

    #[token("iro")]
    #[token("false")]
    False,

    #[token("ohunkohun")]
    #[token("ofo")] // canonical Yoruba (spec §3.4)
    #[token("ófo")]
    #[token("nil")]
    #[token("null")]
    Nil,

    #[token("yanda")]
    #[token("move")]
    Move,

    // CEN Model
    #[token("ebo")]
    #[token("ẹbọ")]
    #[token("sacrifice")]
    Ebo,

    #[token("tenumo")]
    #[token("tẹnumọ́")]
    #[token("ẹ̀wọ̀")]
    #[token("assert")]
    #[token("verify")]
    Ewo,

    #[token("ajose")]
    #[token("àjọṣe")]
    #[token("co-op")]
    Ajose,

    #[token("ase")]
    #[token("àṣẹ")]
    #[token("end")]
    Ase,

    #[token("eewo")]
    #[token("ewo")]
    #[token("ewọ")]
    #[token("èèwọ̀")]
    #[token("taboo")]
    Taboo,

    #[token("#ori")]
    #[token("ori")]
    #[token("#Ori")]
    #[token("Ori")]
    Ori,

    // Visibility modifiers
    #[token("gbangba")] // Public (Yoruba: "open/public")
    #[token("pub")] // Public (English)
    #[token("public")] // Public (English)
    Pub,

    #[token("ikoko")] // Private (Yoruba: "secret")
    #[token("àdáni")] // Private (Yoruba: "private")
    #[token("private")] // Private (English)
    Private,

    // ═══════════════════════════════════════════════════════════════════════
    // LITERALS
    // ═══════════════════════════════════════════════════════════════════════
    #[regex(r"[0-9]+(\.[0-9]+)?", |lex| lex.slice().to_string())]
    Number(String),

    #[regex(r#"\$"[^"]*""#, |lex| {
        let s = lex.slice();
        s[2..s.len()-1].to_string()
    })]
    InterpolatedString(String),

    #[regex(r#""[^"]*""#, |lex| {
        let s = lex.slice();
        s[1..s.len()-1].to_string()
    })]
    #[regex(r#"'[^']*'"#, |lex| {
        let s = lex.slice();
        s[1..s.len()-1].to_string()
    })]
    String(String),

    // ═══════════════════════════════════════════════════════════════════════
    // IDENTIFIERS & DOMAINS
    // ═══════════════════════════════════════════════════════════════════════

    // Odù domain names (supports lowercase ergonomic aliases)
    Domain(OduDomain),

    // Regular identifiers
    #[regex(r"[a-zA-Z_\u0080-\uFFFF][a-zA-Z0-9_\u0080-\uFFFF]*", |lex| lex.slice().to_string())]
    Identifier(String),

    // ═══════════════════════════════════════════════════════════════════════
    // OPERATORS
    // ═══════════════════════════════════════════════════════════════════════
    #[token("+")]
    Plus,
    #[token("-")]
    Minus,
    #[token("*")]
    Star,
    #[token("/")]
    Slash,
    #[token("%")]
    Percent,
    #[token("+=")]
    PlusEq,
    #[token("-=")]
    MinusEq,
    #[token("*=")]
    MulEq,
    #[token("/=")]
    DivEq,
    #[token("%=")]
    ModEq,

    #[token("==")]
    EqEq,
    #[token("!=")]
    NotEq,
    #[token("<")]
    Lt,
    #[token("<=")]
    LtEq,
    #[token(">")]
    Gt,
    #[token(">=")]
    GtEq,

    #[token("&&")]
    And,
    #[token("||")]
    Or,
    #[token("!")]
    Not,

    #[token("=>")]
    FatArrow,

    #[token("..")]
    DoubleDot,

    // ═══════════════════════════════════════════════════════════════════════
    // PUNCTUATION
    // ═══════════════════════════════════════════════════════════════════════
    #[token("=")]
    Assign,
    #[token(".")]
    Dot,
    #[token(",")]
    Comma,
    #[token(";")]
    Semicolon,
    #[token(":")]
    Colon,

    #[token("(")]
    LParen,
    #[token(")")]
    RParen,
    #[token("{")]
    LBrace,
    #[token("}")]
    RBrace,
    #[token("[")]
    LBracket,
    #[token("]")]
    RBracket,

    // ═══════════════════════════════════════════════════════════════════════
    // SPECIAL
    // ═══════════════════════════════════════════════════════════════════════
    #[regex(r"#[^\n]*", |lex| lex.slice().to_string())]
    Comment(String),

    #[token("\n")]
    Newline,
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Token::Number(n) => write!(f, "Number({})", n),
            Token::String(s) => write!(f, "String(\"{}\")", s),
            Token::InterpolatedString(s) => write!(f, "Interpolated(\"{}\")", s),
            Token::Identifier(i) => write!(f, "Ident({})", i),
            Token::Domain(d) => write!(f, "Domain({:?})", d),
            Token::Comment(_c) => write!(f, "Comment"),
            _ => write!(f, "{:?}", self),
        }
    }
}

/// Span information for tokens
#[derive(Debug, Clone)]
pub struct Spanned<T> {
    pub value: T,
    pub span: std::ops::Range<usize>,
}

/// Tokenize source code
pub fn tokenize(source: &str) -> Vec<Spanned<Token>> {
    let mut lexer = Token::lexer(source);
    let mut tokens = Vec::new();

    while let Some(result) = lexer.next() {
        match result {
            Ok(token) => {
                let token = match token {
                    Token::Identifier(name) => {
                        if let Some(domain) = classify_domain(&name) {
                            Token::Domain(domain)
                        } else {
                            Token::Identifier(name)
                        }
                    }
                    other => other,
                };
                tokens.push(Spanned {
                    value: token,
                    span: lexer.span(),
                });
            }
            Err(_) => {
                // Skip invalid tokens for now (architecture: diagnostics handled by parser)
            }
        }
    }

    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_tokens() {
        let tokens = tokenize("ayanmo x = 42");
        assert!(matches!(tokens[0].value, Token::Let));
        assert!(matches!(&tokens[1].value, Token::Identifier(s) if s == "x"));
        assert!(matches!(tokens[2].value, Token::Assign));
        assert!(matches!(&tokens[3].value, Token::Number(n) if n == "42"));
    }

    #[test]
    fn test_domain() {
        let tokens = tokenize("Obara.fikun(10)");
        assert!(matches!(tokens[0].value, Token::Domain(OduDomain::Obara)));
        assert!(matches!(tokens[1].value, Token::Dot));
    }

    #[test]
    fn test_string() {
        let tokens = tokenize(r#""Hello Ifá!""#);
        assert!(matches!(&tokens[0].value, Token::String(s) if s == "Hello Ifá!"));
    }

    #[test]
    fn test_yoruba_keywords() {
        let tokens = tokenize("àyànmọ́ x = otito");
        assert!(matches!(tokens[0].value, Token::Let));
        assert!(matches!(tokens[3].value, Token::True));
    }

    #[test]
    fn test_interpolated_string() {
        let tokens = tokenize(r#"$"The value is {x}""#);
        assert!(
            matches!(&tokens[0].value, Token::InterpolatedString(s) if s == "The value is {x}")
        );
    }
}
