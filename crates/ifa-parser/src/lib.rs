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

#[cfg(test)]
mod tests {
    use super::parse;
    use ifa_types::ast::Statement;

    #[test]
    fn parses_eewo_ewo_taboo_and_tenumo_assert() {
        let program = parse(
            r#"
            eewo: Ose -> Odi;
            ewo: Obara -> Otura;
            tenumo 1 == 1, "ok";
            tẹnumọ́ 2 == 2;
            "#,
        )
        .expect("should parse eewo/ewo taboo and tenumo assert");

        assert!(matches!(program.statements[0], Statement::Taboo { .. }));
        assert!(matches!(program.statements[1], Statement::Taboo { .. }));
        assert!(matches!(program.statements[2], Statement::Ewo { .. }));
        assert!(matches!(program.statements[3], Statement::Ewo { .. }));
    }

    #[test]
    fn parses_bibeko_move_and_diacritic_bool_nil() {
        use ifa_types::ast::{ExprKind, Expression};

        let program = parse(
            r#"
            ayanmo move_ptr = òótọ́;
            ti (irọ́) {
                ayanmo a = ófo;
            } bibeko {
                ayanmo b = move move_ptr;
            }
            "#,
        )
        .expect("should parse bibeko, move, òótọ́, irọ́, ófo, and move_ptr ident");

        assert_eq!(program.statements.len(), 2);
        match &program.statements[0] {
            Statement::VarDecl {
                value:
                    Expression {
                        kind: ExprKind::Bool(true),
                        ..
                    },
                ..
            } => {}
            other => panic!("expected Bool(true) for òótọ́, got {other:?}"),
        }
        match &program.statements[1] {
            Statement::If {
                condition:
                    Expression {
                        kind: ExprKind::Bool(false),
                        ..
                    },
                ..
            } => {}
            other => panic!("expected Bool(false) for irọ́, got {other:?}"),
        }
    }
}
