use ifa_babalawo::{
    BabalawoConfig, LintContext, Severity as IfaSeverity, analyze_program, list_methods_for_domain,
};
use ifa_vm::parse;
use lsp_server::{Connection, Message, Notification, RequestId, Response};
use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionOptions, Diagnostic, DiagnosticSeverity,
    InitializeParams, Position, PublishDiagnosticsParams, Range, ServerCapabilities,
    TextDocumentSyncCapability, TextDocumentSyncKind, TextDocumentSyncOptions, Url,
};
use std::error::Error;

/// Run the LSP server
pub fn run() -> Result<(), Box<dyn Error + Send + Sync>> {
    eprintln!("Starting Ifá-Lang LSP Server...");

    let (connection, io_threads) = Connection::stdio();

    let server_capabilities = serde_json::to_value(&ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Options(
            TextDocumentSyncOptions {
                open_close: Some(true),
                change: Some(TextDocumentSyncKind::FULL),
                ..Default::default()
            },
        )),
        completion_provider: Some(CompletionOptions {
            resolve_provider: Some(false),
            trigger_characters: Some(vec![".".to_string(), ":".to_string()]),
            ..Default::default()
        }),
        code_action_provider: Some(lsp_types::CodeActionProviderCapability::Simple(true)),
        document_formatting_provider: Some(lsp_types::OneOf::Left(true)),
        hover_provider: Some(lsp_types::HoverProviderCapability::Simple(true)),
        document_symbol_provider: Some(lsp_types::OneOf::Left(true)),
        ..Default::default()
    })?;

    let initialization_params = connection.initialize(server_capabilities)?;
    main_loop(connection, initialization_params)?;
    io_threads.join()?;

    eprintln!("Ifá-Lang LSP Server shutting down.");
    Ok(())
}

fn main_loop(
    connection: Connection,
    params: serde_json::Value,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let _params: InitializeParams = serde_json::from_value(params)
        .map_err(|e| format!("Failed to parse InitializeParams: {}", e))?;
    eprintln!("Client connected!");

    // Track the latest valid analysis context
    let mut context: Option<LintContext> = None;
    let mut documents: std::collections::HashMap<Url, String> = std::collections::HashMap::new();

    for msg in &connection.receiver {
        match msg {
            Message::Request(req) => {
                if connection.handle_shutdown(&req)? {
                    return Ok(());
                }
                let req_msg = Message::Request(req);
                if let Ok((id, params)) =
                    cast_req::<lsp_types::request::Completion>(req_msg.clone())
                {
                    eprintln!(
                        "Got completion request for: {}",
                        params.text_document_position.text_document.uri
                    );
                    let doc_text = documents
                        .get(&params.text_document_position.text_document.uri)
                        .map(|s| s.as_str());
                    let result = Some(lsp_types::CompletionResponse::Array(get_completions(
                        &context,
                        doc_text,
                        params.text_document_position.position,
                    )));
                    let result = serde_json::to_value(&result)
                        .map_err(|e| format!("Failed to serialize completion: {}", e))?;
                    let resp = Response {
                        id,
                        result: Some(result),
                        error: None,
                    };
                    connection.sender.send(Message::Response(resp))?;
                } else if let Ok((id, params)) =
                    cast_req::<lsp_types::request::CodeActionRequest>(req_msg.clone())
                {
                    let mut actions = Vec::new();
                    for diagnostic in params.context.diagnostics {
                        if diagnostic.code
                            == Some(lsp_types::NumberOrString::String(
                                "UNUSED_VARIABLE".to_string(),
                            ))
                            && let Some(data) = &diagnostic.data
                            && let Some(context_val) = data.get("context")
                            && let Some(name) = context_val.as_str()
                        {
                            let new_name = format!("_{}", name);

                            let mut changes = std::collections::HashMap::new();
                            changes.insert(
                                params.text_document.uri.clone(),
                                vec![lsp_types::TextEdit {
                                    range: diagnostic.range,
                                    new_text: new_name.clone(),
                                }],
                            );

                            actions.push(lsp_types::CodeActionOrCommand::CodeAction(
                                lsp_types::CodeAction {
                                    title: format!("Sanctify (prefix with _): {}", new_name),
                                    kind: Some(lsp_types::CodeActionKind::QUICKFIX),
                                    diagnostics: Some(vec![diagnostic]),
                                    edit: Some(lsp_types::WorkspaceEdit {
                                        changes: Some(changes),
                                        ..Default::default()
                                    }),
                                    is_preferred: Some(true),
                                    ..Default::default()
                                },
                            ));
                        }
                    }
                    let result = serde_json::to_value(&actions).unwrap_or(serde_json::Value::Null);
                    let resp = Response {
                        id,
                        result: Some(result),
                        error: None,
                    };
                    connection.sender.send(Message::Response(resp))?;
                } else if let Ok((id, params)) =
                    cast_req::<lsp_types::request::Formatting>(req_msg.clone())
                {
                    let edits = documents
                        .get(&params.text_document.uri)
                        .map(|text| format_document_edits(text))
                        .unwrap_or_default();
                    let result = serde_json::to_value(&edits).unwrap_or(serde_json::Value::Null);
                    connection.sender.send(Message::Response(Response {
                        id,
                        result: Some(result),
                        error: None,
                    }))?;
                } else if let Ok((id, params)) =
                    cast_req::<lsp_types::request::HoverRequest>(req_msg.clone())
                {
                    let hover = documents
                        .get(&params.text_document_position_params.text_document.uri)
                        .and_then(|text| {
                            get_hover(
                                &context,
                                text,
                                params.text_document_position_params.position,
                            )
                        });
                    let result = serde_json::to_value(&hover).unwrap_or(serde_json::Value::Null);
                    connection.sender.send(Message::Response(Response {
                        id,
                        result: Some(result),
                        error: None,
                    }))?;
                } else if let Ok((id, params)) =
                    cast_req::<lsp_types::request::DocumentSymbolRequest>(req_msg.clone())
                {
                    let symbols = documents
                        .get(&params.text_document.uri)
                        .map(|text| get_document_symbols(text))
                        .unwrap_or_default();
                    let resp_val = lsp_types::DocumentSymbolResponse::Nested(symbols);
                    let result = serde_json::to_value(&resp_val).unwrap_or(serde_json::Value::Null);
                    connection.sender.send(Message::Response(Response {
                        id,
                        result: Some(result),
                        error: None,
                    }))?;
                } else {
                    // Unknown or unhandled request
                }
            }
            Message::Response(resp) => {
                eprintln!("Got response: {:?}", resp);
            }
            Message::Notification(not) => {
                if not.method == "exit" {
                    return Ok(());
                }
                match cast_not::<lsp_types::notification::DidOpenTextDocument>(
                    Message::Notification(not),
                ) {
                    Ok(params) => {
                        eprintln!("DidOpen: {}", params.text_document.uri);
                        documents.insert(
                            params.text_document.uri.clone(),
                            params.text_document.text.clone(),
                        );
                        if let Ok(Some(new_ctx)) = publish_diagnostics(
                            &connection,
                            params.text_document.uri,
                            &params.text_document.text,
                        ) {
                            context = Some(new_ctx);
                        }
                    }
                    Err(Message::Notification(not)) => {
                        match cast_not::<lsp_types::notification::DidChangeTextDocument>(
                            Message::Notification(not),
                        ) {
                            Ok(params) => {
                                eprintln!("DidChange: {}", params.text_document.uri);
                                if let Some(change) = params.content_changes.into_iter().next() {
                                    documents.insert(
                                        params.text_document.uri.clone(),
                                        change.text.clone(),
                                    );
                                    if let Ok(Some(new_ctx)) = publish_diagnostics(
                                        &connection,
                                        params.text_document.uri,
                                        &change.text,
                                    ) {
                                        context = Some(new_ctx);
                                    }
                                }
                            }
                            Err(Message::Notification(not)) => {
                                eprintln!("Unknown notification: {:?}", not);
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

fn publish_diagnostics(
    connection: &Connection,
    uri: Url,
    text: &str,
) -> Result<Option<LintContext>, Box<dyn Error + Send + Sync>> {
    let mut diagnostics = Vec::new();
    let mut context = None;

    let source_lines: Vec<&str> = text.lines().collect();

    // 1. Parse Syntax
    match parse(text) {
        Ok(program) => {
            // 2. Run Babalawo Analyzer (get diagnostics + symbols)
            let (baba, ctx) = analyze_program(&program, uri.path(), BabalawoConfig::default());
            context = Some(ctx);

            for diag in baba.diagnostics {
                let severity = match diag.severity {
                    IfaSeverity::Error => DiagnosticSeverity::ERROR,
                    IfaSeverity::Warning => DiagnosticSeverity::WARNING,
                    IfaSeverity::Info => DiagnosticSeverity::INFORMATION,
                    IfaSeverity::Style => DiagnosticSeverity::HINT,
                };

                let range = if let Some(span) = &diag.error.span {
                    let start_line = span.line.saturating_sub(1);
                    let start_col = span.column.saturating_sub(1);
                    let len = (span.end as u32).saturating_sub(span.start as u32);

                    let max_col = if start_line < source_lines.len() {
                        source_lines[start_line].len() as u32
                    } else {
                        (start_col as u32) + len
                    };

                    let end_col = std::cmp::min((start_col as u32) + len, max_col);

                    Range {
                        start: Position {
                            line: start_line as u32,
                            character: start_col as u32,
                        },
                        end: Position {
                            line: start_line as u32,
                            character: end_col,
                        },
                    }
                } else {
                    let start_line = (diag.error.line).saturating_sub(1);
                    let start_col = (diag.error.column).saturating_sub(1);

                    let max_col = if start_line < source_lines.len() {
                        source_lines[start_line].len() as u32
                    } else {
                        (start_col + 5) as u32
                    };
                    let end_col = std::cmp::min((start_col + 5) as u32, max_col);

                    Range {
                        start: Position {
                            line: start_line as u32,
                            character: start_col as u32,
                        },
                        end: Position {
                            line: start_line as u32,
                            character: end_col,
                        },
                    }
                };

                let message = if let Some(wisdom) = &diag.wisdom {
                    format!("[{}] {} (Wisdom: {})", diag.odu, diag.error.message, wisdom)
                } else {
                    format!("[{}] {}", diag.odu, diag.error.message)
                };

                let data = diag
                    .error
                    .context
                    .map(|ctx_val| serde_json::json!({ "context": ctx_val }));

                diagnostics.push(Diagnostic {
                    range,
                    severity: Some(severity),
                    code: Some(lsp_types::NumberOrString::String(diag.error.code)),
                    code_description: None,
                    source: Some("ifa-babalawo".to_string()),
                    message,
                    related_information: None,
                    tags: None,
                    data,
                });
            }
        }
        Err(e) => {
            let msg = e.to_string();

            // Try to extract line and column from Pest error string
            let mut line = 0;
            let mut column = 0;

            if let Some(idx) = msg.find("--> ") {
                let rest = &msg[idx + 4..];
                if let Some(nl) = rest.find('\n') {
                    let loc_str = &rest[..nl];
                    let parts: Vec<&str> = loc_str.split(':').collect();
                    if parts.len() == 2 {
                        if let Ok(l) = parts[0].trim().parse::<u32>() {
                            line = l.saturating_sub(1);
                        }
                        if let Ok(c) = parts[1].trim().parse::<u32>() {
                            column = c.saturating_sub(1);
                        }
                    }
                }
            }

            let end_col = if (line as usize) < source_lines.len() {
                source_lines[line as usize].len() as u32
            } else {
                column + 1
            };

            diagnostics.push(Diagnostic {
                range: Range {
                    start: Position {
                        line,
                        character: column,
                    },
                    end: Position {
                        line,
                        character: end_col,
                    },
                },
                severity: Some(DiagnosticSeverity::ERROR),
                code: None,
                code_description: None,
                source: Some("ifa-parser".to_string()),
                message: msg,
                related_information: None,
                tags: None,
                data: None,
            });
        }
    }

    let params = PublishDiagnosticsParams {
        uri,
        diagnostics,
        version: None,
    };
    let not = Notification {
        method: "textDocument/publishDiagnostics".to_string(),
        params: serde_json::to_value(&params).unwrap_or(serde_json::Value::Null),
    };
    connection.sender.send(Message::Notification(not))?;
    Ok(context)
}

fn get_completions(
    context: &Option<LintContext>,
    doc_text: Option<&str>,
    pos: Position,
) -> Vec<CompletionItem> {
    let mut items = Vec::new();

    // Check if we are completing after a module (e.g. Obara.)
    if let Some(text) = doc_text {
        let lines: Vec<&str> = text.lines().collect();
        if (pos.line as usize) < lines.len() {
            let line = lines[pos.line as usize];
            let before_cursor = &line[..std::cmp::min(pos.character as usize, line.len())];

            if let Some(dot_idx) = before_cursor.rfind('.') {
                let domain_str = before_cursor[..dot_idx]
                    .trim()
                    .split(|c: char| !c.is_alphanumeric())
                    .next_back();
                if let Some(domain_name) = domain_str {
                    let odu_opt = match domain_name {
                        "Ogbe" => Some(ifa_babalawo::Odu::Ogbe),
                        "Oyeku" => Some(ifa_babalawo::Odu::Oyeku),
                        "Iwori" => Some(ifa_babalawo::Odu::Iwori),
                        "Odi" => Some(ifa_babalawo::Odu::Odi),
                        "Irosu" => Some(ifa_babalawo::Odu::Irosu),
                        "Owonrin" => Some(ifa_babalawo::Odu::Owonrin),
                        "Obara" => Some(ifa_babalawo::Odu::Obara),
                        "Okanran" => Some(ifa_babalawo::Odu::Okanran),
                        "Ogunda" => Some(ifa_babalawo::Odu::Ogunda),
                        "Osa" => Some(ifa_babalawo::Odu::Osa),
                        "Ika" => Some(ifa_babalawo::Odu::Ika),
                        "Oturupon" => Some(ifa_babalawo::Odu::Oturupon),
                        "Otura" => Some(ifa_babalawo::Odu::Otura),
                        "Irete" => Some(ifa_babalawo::Odu::Irete),
                        "Ose" => Some(ifa_babalawo::Odu::Ose),
                        "Ofun" => Some(ifa_babalawo::Odu::Ofun),
                        _ => None,
                    };
                    if let Some(odu) = odu_opt {
                        let methods = list_methods_for_domain(&odu);
                        if !methods.is_empty() {
                            for method_name in methods {
                                items.push(CompletionItem {
                                    label: method_name.to_string(),
                                    detail: Some(format!("fn {}()", method_name)),
                                    kind: Some(CompletionItemKind::METHOD),
                                    ..Default::default()
                                });
                            }
                            // Return early if we matched a domain correctly
                            return items;
                        }
                    }
                }
            }
        }
    }

    // Yoruba Keywords
    let yoruba_keywords = [
        ("ayanmo", "Variable declaration (let)"),
        ("ayanfe", "Constant (const)"),
        ("loruko", "Constant (const)"),
        ("ka", "Constant (const)"),
        ("ese", "Function definition (fn)"),
        ("iru", "Enum type definition"),
        ("iwa", "Protocol / trait definition"),
        ("daro", "Async function modifier"),
        ("iranti", "Memoize function modifier"),
        ("reti", "Await future"),
        ("ti", "Conditional (if)"),
        ("bibẹkọ", "Conditional (else)"),
        ("nigba", "While loop"),
        ("nigbati", "While loop"),
        ("fun", "For loop"),
        ("ninu", "Loop iterator (in)"),
        ("yàn", "Match expression"),
        ("pada", "Return from function"),
        ("da", "Break loop"),
        ("tesiwaju", "Continue loop"),
        ("gbiyanju", "Try block"),
        ("gba", "Catch block"),
        ("nipari", "Finally block"),
        ("ta", "Throw error"),
        ("jowo", "Yield execution"),
        ("ailewu", "Unsafe block"),
        ("gbe", "Defer cleanup block"),
        ("iba", "Import module"),
        ("lati", "Import from module"),
        ("gbangba", "Public visibility"),
        ("fi", "Export / public visibility"),
        ("abo", "Strict analysis directive"),
        ("ebo", "Resource offering / epoch"),
        ("ewo", "Runtime assertion"),
        ("èèwọ̀", "Taboo constraint"),
        ("opon", "Memory pool size directive"),
        ("ori", "CPU/time limit directive"),
        ("oruko", "Alias declaration"),
        ("yanda", "Explicit ownership move"),
        ("adani", "Isolated capability (iso)"),
        ("akojo", "Set literal"),
        ("ayipada", "Mutable reference modifier"),
        ("daju_iru", "Static type assertion"),
        ("ire", "Success result constructor (Ire)"),
        ("ibi", "Error result constructor (Ibi)"),
        ("otito", "Boolean true"),
        ("iro", "Boolean false"),
        ("ofo", "Null literal"),
        ("ati", "Logical AND"),
        ("tabi", "Logical OR"),
        ("kii", "Logical NOT"),
        ("ase", "End block"),
    ];

    for (k, desc) in yoruba_keywords.iter() {
        items.push(ci(k, desc, CompletionItemKind::KEYWORD));
    }

    // English Keywords
    let english_keywords = [
        ("let", "Variable declaration"),
        ("var", "Variable declaration"),
        ("variable", "Variable declaration"),
        ("const", "Constant"),
        ("fn", "Function definition"),
        ("function", "Function definition"),
        ("def", "Function definition"),
        ("enum", "Enum type definition"),
        ("protocol", "Protocol / trait definition"),
        ("interface", "Protocol / trait definition"),
        ("async", "Async function modifier"),
        ("memoize", "Memoize function modifier"),
        ("await", "Await future"),
        ("if", "Conditional"),
        ("else", "Else branch"),
        ("while", "While loop"),
        ("for", "For loop"),
        ("in", "Loop iterator"),
        ("match", "Match expression"),
        ("return", "Return from function"),
        ("break", "Break loop"),
        ("continue", "Continue loop"),
        ("try", "Try block"),
        ("catch", "Catch block"),
        ("finally", "Finally block"),
        ("throw", "Throw error"),
        ("yield", "Yield execution"),
        ("unsafe", "Unsafe block"),
        ("defer", "Defer cleanup block"),
        ("import", "Import module"),
        ("from", "Import from module"),
        ("public", "Public visibility"),
        ("export", "Export visibility"),
        ("strict", "Strict analysis directive"),
        ("sacrifice", "Resource offering / epoch"),
        ("assert", "Assert check"),
        ("verify", "Verify check"),
        ("taboo", "Taboo constraint"),
        ("assert_type", "Static type assertion"),
        ("isolated", "Isolated capability"),
        ("iso", "Isolated capability"),
        ("set", "Set literal"),
        ("mut", "Mutable reference modifier"),
        ("true", "Boolean true"),
        ("false", "Boolean false"),
        ("null", "Null literal"),
        ("nil", "Null literal"),
        ("end", "End block"),
    ];

    for (k, desc) in english_keywords.iter() {
        items.push(ci(k, desc, CompletionItemKind::KEYWORD));
    }

    // Types
    let types = [
        "Int", "Float", "Str", "Bool", "List", "Map", "Any", "void", "i8", "i16", "i32", "i64",
        "u8", "u16", "u32", "u64", "f32", "f64",
    ];
    for t in types.iter() {
        items.push(ci(t, "Type", CompletionItemKind::CLASS));
    }

    // Modules (Odu) (Static)
    let modules = [
        ("Ogbe", "The Light (System/Lifecycle)"),
        ("Oyeku", "The Darkness (Exit/Cleanup)"),
        ("Iwori", "The Mirror (Time/Loops)"),
        ("Odi", "The Vessel (File I/O)"),
        ("Irosu", "The Speaker (Log/Print)"),
        ("Owonrin", "The Chaotic (Random)"),
        ("Obara", "The King (Math)"),
        ("Okanran", "The Troublemaker (Errors)"),
        ("Ogunda", "The Cutter (Arrays)"),
        ("Osa", "The Wind (Flow/Concurrency)"),
        ("Ika", "The Constrictor (Strings)"),
        ("Oturupon", "The Bearer (Reduce/Div)"),
        ("Otura", "The Messenger (Network)"),
        ("Irete", "The Crusher (Crypto)"),
        ("Ose", "The Beautifier (UI/Graphics)"),
        ("Ofun", "The Creator (Root/Perms)"),
    ];
    for (m, desc) in modules.iter() {
        items.push(ci(m, desc, CompletionItemKind::MODULE));
    }

    // Std Functions (Static)
    let std_fns = [
        ("ka", "Read (read)"),
        ("ko", "Write (write)"),
        ("so", "Speak/Print (print)"),
        ("gbo", "Listen/Input (input)"),
        ("sun", "Sleep (sleep)"),
        ("ji", "Wake/Start"),
        ("mo", "Clean/Clear"),
        ("ya", "Draw/Render"),
        ("pin", "Divide/Split"),
    ];
    for (f, desc) in std_fns.iter() {
        items.push(ci(f, desc, CompletionItemKind::FUNCTION));
    }

    // Dynamic Completions from Context
    if let Some(ctx) = context {
        for var in ctx.defined_vars.keys() {
            let detail = if let Some(type_hint) = ctx.get_var_type(var) {
                format!("Variable: {:?}", type_hint)
            } else {
                "Variable".to_string()
            };

            items.push(ci(var, &detail, CompletionItemKind::VARIABLE));
        }
    }

    items
}

fn ci(label: &str, detail: &str, kind: CompletionItemKind) -> CompletionItem {
    CompletionItem {
        label: label.to_string(),
        detail: Some(detail.to_string()),
        kind: Some(kind),
        ..Default::default()
    }
}

fn cast_req<R>(req: Message) -> Result<(RequestId, R::Params), Message>
where
    R: lsp_types::request::Request,
    R::Params: serde::de::DeserializeOwned,
{
    match req {
        Message::Request(req) if req.method == R::METHOD => {
            let params = serde_json::from_value(req.params.clone())
                .map_err(|_| Message::Request(req.clone()))?;
            Ok((req.id, params))
        }
        _ => Err(req),
    }
}

fn cast_not<N>(not: Message) -> Result<N::Params, Message>
where
    N: lsp_types::notification::Notification,
    N::Params: serde::de::DeserializeOwned,
{
    match not {
        Message::Notification(not) if not.method == N::METHOD => {
            let params = serde_json::from_value(not.params.clone())
                .map_err(|_| Message::Notification(not.clone()))?;
            Ok(params)
        }
        _ => Err(not),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lsp_completions_no_phantoms_and_valid_keywords() {
        let items = get_completions(&None, None, Position::new(0, 0));
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        for required in [
            "ayanmo",
            "bibẹkọ",
            "nigba",
            "nigbati",
            "ese",
            "yàn",
            "ire",
            "ibi",
        ] {
            assert!(labels.contains(&required), "missing keyword {required}");
        }
        for phantom in ["ikoko", "private", "pub", "ohunkohun"] {
            assert!(
                !labels.contains(&phantom),
                "phantom keyword {phantom} still present"
            );
        }
        let fun_item = items.iter().find(|i| i.label == "fun").unwrap();
        assert_eq!(fun_item.detail.as_deref(), Some("For loop"));
        let tabi_item = items.iter().find(|i| i.label == "tabi").unwrap();
        assert_eq!(tabi_item.detail.as_deref(), Some("Logical OR"));
    }

    #[test]
    fn test_lsp_formatting_hover_and_symbols() {
        let src = "ese hello() {\nIrosu.fo(\"hi\");\n}\niru Color { Red, Blue }\n";
        let edits = format_document_edits(src);
        assert_eq!(edits.len(), 1);
        assert!(edits[0].new_text.contains("    Irosu.fo(\"hi\");"));

        let hover = get_hover(&None, src, Position::new(1, 7)).expect("expected hover on Irosu.fo");
        match hover.contents {
            lsp_types::HoverContents::Markup(m) => {
                assert!(m.value.contains("Irosu.fo"), "hover was: {}", m.value);
            }
            _ => panic!("expected markup hover"),
        }

        let symbols = get_document_symbols(src);
        let names: Vec<&str> = symbols.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["hello", "Color"]);
    }
}

fn format_document_edits(text: &str) -> Vec<lsp_types::TextEdit> {
    let formatted = ifa_fmt::format(text, ifa_fmt::FormatterConfig::default());
    if formatted == text {
        return Vec::new();
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let last_line = lines.len().saturating_sub(1) as u32;
    let last_col = lines
        .last()
        .map(|l| l.trim_end_matches('\r').encode_utf16().count() as u32)
        .unwrap_or(0);
    vec![lsp_types::TextEdit {
        range: Range::new(Position::new(0, 0), Position::new(last_line, last_col)),
        new_text: formatted,
    }]
}

fn word_at_position(text: &str, pos: Position) -> Option<String> {
    let line = text.lines().nth(pos.line as usize)?;
    let byte_idx = line
        .char_indices()
        .nth(pos.character as usize)
        .map(|(idx, _)| idx)
        .unwrap_or(line.len());
    let is_ident = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    let start = line[..byte_idx]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_ident(c))
        .last()
        .map(|(i, _)| i)
        .unwrap_or(byte_idx);
    let end = line[byte_idx..]
        .char_indices()
        .take_while(|&(_, c)| is_ident(c))
        .last()
        .map(|(i, c)| byte_idx + i + c.len_utf8())
        .unwrap_or(byte_idx);
    let token = line[start..end].trim_matches('.');
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

fn get_hover(context: &Option<LintContext>, text: &str, pos: Position) -> Option<lsp_types::Hover> {
    let token = word_at_position(text, pos)?;
    if let Some((domain_str, method_str)) = token.split_once('.') {
        for (domain, methods) in ifa_types::odu_metadata::ODU_METHODS {
            let d_name = format!("{:?}", domain);
            if !d_name.eq_ignore_ascii_case(domain_str) {
                continue;
            }
            for info in *methods {
                if info.yoruba == method_str
                    || info.english == method_str
                    || info.aliases.contains(&method_str)
                {
                    let value = format!(
                        "**{}.{}** (`{}` / `{}`)\n\nOdù domain `{:?}` (id `0x{:04x}`)",
                        domain_str,
                        method_str,
                        info.yoruba,
                        info.english,
                        info.domain,
                        info.method_id
                    );
                    return Some(lsp_types::Hover {
                        contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
                            kind: lsp_types::MarkupKind::Markdown,
                            value,
                        }),
                        range: None,
                    });
                }
            }
        }
    }
    if let Some(ctx) = context
        && let Some(ty) = ctx.var_types.get(&token)
    {
        return Some(lsp_types::Hover {
            contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
                kind: lsp_types::MarkupKind::Markdown,
                value: format!("`{}`: `{:?}`", token, ty),
            }),
            range: None,
        });
    }
    None
}

#[allow(deprecated)]
fn get_document_symbols(text: &str) -> Vec<lsp_types::DocumentSymbol> {
    let Ok(program) = parse(text) else {
        return Vec::new();
    };
    let mut symbols = Vec::new();
    for stmt in &program.statements {
        let (name, kind, line, col) = match stmt {
            ifa_types::ast::Statement::EseDef { name, span, .. } => (
                name.clone(),
                lsp_types::SymbolKind::FUNCTION,
                span.line,
                span.column,
            ),
            ifa_types::ast::Statement::EnumDef { name, span, .. } => (
                name.clone(),
                lsp_types::SymbolKind::ENUM,
                span.line,
                span.column,
            ),
            ifa_types::ast::Statement::IwaDef(def) => (
                def.name.clone(),
                lsp_types::SymbolKind::INTERFACE,
                def.span.line,
                def.span.column,
            ),
            ifa_types::ast::Statement::VarDecl { name, span, .. } => (
                name.clone(),
                lsp_types::SymbolKind::VARIABLE,
                span.line,
                span.column,
            ),
            _ => continue,
        };
        let line0 = line.saturating_sub(1) as u32;
        let col0 = col.saturating_sub(1) as u32;
        let range = Range::new(Position::new(line0, col0), Position::new(line0, col0));
        symbols.push(lsp_types::DocumentSymbol {
            name,
            detail: None,
            kind,
            tags: None,
            deprecated: None,
            range,
            selection_range: range,
            children: None,
        });
    }
    symbols
}
