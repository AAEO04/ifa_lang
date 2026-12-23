#[cfg(feature = "compiler")]
pub mod lexer;
#[cfg(feature = "compiler")]
pub mod parser;
#[cfg(feature = "compiler")]
pub mod parser_utils;

#[cfg(feature = "compiler")]
pub use lexer::{OduDomain, Token, tokenize};
#[cfg(feature = "compiler")]
pub use parser::parse;

/// Single source of truth for whether a word is an Ifá-Lang keyword (Yoruba or English).
pub fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "ayanmo"
            | "let"
            | "var"
            | "const"
            | "ti"
            | "if"
            | "bibẹkọ"
            | "bibeko"
            | "else"
            | "fun"
            | "for"
            | "nigba"
            | "nigbati"
            | "while"
            | "pada"
            | "return"
            | "ese"
            | "fn"
            | "def"
            | "iru"
            | "struct"
            | "enum"
            | "iwa"
            | "trait"
            | "iba"
            | "import"
            | "ebo"
            | "ewo"
            | "ase"
            | "àṣẹ"
            | "yan"
            | "yàn"
            | "match"
            | "ninu"
            | "in"
            | "ati"
            | "and"
            | "tabi"
            | "or"
            | "kii"
            | "not"
            | "is"
            | "as"
            | "gbiyanju"
            | "try"
            | "gba"
            | "catch"
            | "nipari"
            | "finally"
            | "duro"
            | "await"
            | "iran"
            | "spawn"
            | "iranti"
            | "memoize"
            | "kuro"
            | "break"
            | "tewogba"
            | "continue"
            | "otito"
            | "òótọ́"
            | "true"
            | "iro"
            | "irọ́"
            | "false"
            | "ofo"
            | "null"
            | "pub"
            | "private"
    )
}
