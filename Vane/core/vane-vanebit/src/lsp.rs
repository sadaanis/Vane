//! Language Server Protocol (`vanebit-lsp`) core engine providing instant completions,
//! hover docs, go-to-definition, and live `publishDiagnostics` for `.vbt` scripts.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::ast::VbtItem;
use crate::parser::parse_vbt;
use crate::prelude::PRELUDE_MODULES;

/// Stateful in-memory LSP server handling `.vbt` documents.
#[derive(Debug, Default)]
pub struct VaneBitLspServer {
    documents: HashMap<String, String>,
}

impl VaneBitLspServer {
    /// Handles a single JSON-RPC LSP request/notification and returns zero or more outbound
    /// JSON-RPC payloads (response and/or `textDocument/publishDiagnostics`).
    #[allow(clippy::too_many_lines)]
    pub fn handle_message(&mut self, msg: &Value) -> Vec<Value> {
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let id = msg.get("id").cloned();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        match method {
            "initialize" => vec![json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "capabilities": {
                        "textDocumentSync": 1,
                        "completionProvider": { "triggerCharacters": [".", "@"] },
                        "hoverProvider": true,
                        "definitionProvider": true
                    },
                    "serverInfo": {
                        "name": "vanebit-lsp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            })],
            "textDocument/didOpen" => {
                if let (Some(uri), Some(text)) = (
                    params.pointer("/textDocument/uri").and_then(Value::as_str),
                    params.pointer("/textDocument/text").and_then(Value::as_str),
                ) {
                    self.documents.insert(uri.to_owned(), text.to_owned());
                    return vec![Self::publish_diagnostics(uri, text)];
                }
                Vec::new()
            }
            "textDocument/didChange" => {
                if let (Some(uri), Some(text)) = (
                    params.pointer("/textDocument/uri").and_then(Value::as_str),
                    params
                        .pointer("/contentChanges/0/text")
                        .and_then(Value::as_str),
                ) {
                    self.documents.insert(uri.to_owned(), text.to_owned());
                    return vec![Self::publish_diagnostics(uri, text)];
                }
                Vec::new()
            }
            "textDocument/completion" => {
                let mut items: Vec<Value> = PRELUDE_MODULES
                    .iter()
                    .map(|sym| {
                        json!({
                            "label": sym.label,
                            "kind": 6,
                            "detail": sym.signature,
                            "documentation": sym.doc
                        })
                    })
                    .collect();
                for ann in [
                    "@export",
                    "@synced",
                    "@signal",
                    "@server_only",
                    "@client_only",
                ] {
                    items.push(json!({
                        "label": ann,
                        "kind": 14,
                        "detail": "VaneBit annotation"
                    }));
                }
                vec![json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": items
                })]
            }
            "textDocument/hover" => {
                let word = self.word_at_params(&params).unwrap_or_default();
                let hover =
                    PRELUDE_MODULES
                        .iter()
                        .find(|s| s.label == word)
                        .map_or(Value::Null, |s| {
                            json!({
                                "contents": {
                                    "kind": "markdown",
                                    "value": format!("```vanebit\n{}\n```\n{}", s.signature, s.doc)
                                }
                            })
                        });
                vec![json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": hover
                })]
            }
            "textDocument/definition" => {
                let uri = params
                    .pointer("/textDocument/uri")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let word = self.word_at_params(&params).unwrap_or_default();
                let word_len = u32::try_from(word.len()).unwrap_or(0);
                let loc = self
                    .documents
                    .get(uri)
                    .and_then(|src| find_definition_line(src, &word))
                    .map_or(Value::Null, |(line, col)| {
                        json!({
                            "uri": uri,
                            "range": {
                                "start": { "line": line.saturating_sub(1), "character": col.saturating_sub(1) },
                                "end": { "line": line.saturating_sub(1), "character": col.saturating_sub(1) + word_len }
                            }
                        })
                    });
                vec![json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": loc
                })]
            }
            "shutdown" => vec![json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": null
            })],
            _ => Vec::new(),
        }
    }

    fn publish_diagnostics(uri: &str, text: &str) -> Value {
        let (_prog, diags) = parse_vbt(text);
        let lsp_diags: Vec<Value> = diags
            .into_iter()
            .map(|d| {
                json!({
                    "range": {
                        "start": { "line": d.line.saturating_sub(1), "character": d.col.saturating_sub(1) },
                        "end": { "line": d.line.saturating_sub(1), "character": d.end_col.saturating_sub(1) }
                    },
                    "severity": d.severity,
                    "source": "vanebit-lsp",
                    "message": d.message
                })
            })
            .collect();
        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "diagnostics": lsp_diags
            }
        })
    }

    fn word_at_params(&self, params: &Value) -> Option<String> {
        let uri = params.pointer("/textDocument/uri")?.as_str()?;
        let line_idx = usize::try_from(params.pointer("/position/line")?.as_u64()?).ok()?;
        let char_idx = usize::try_from(params.pointer("/position/character")?.as_u64()?).ok()?;
        let src = self.documents.get(uri)?;
        let line = src.lines().nth(line_idx)?;
        let bytes = line.as_bytes();
        if bytes.is_empty() {
            return None;
        }
        let mut s = char_idx.min(bytes.len() - 1);
        let mut e = s;
        while s > 0 && (bytes[s - 1].is_ascii_alphanumeric() || bytes[s - 1] == b'_') {
            s -= 1;
        }
        while e < bytes.len() && (bytes[e].is_ascii_alphanumeric() || bytes[e] == b'_') {
            e += 1;
        }
        if s == e {
            return None;
        }
        Some(line[s..e].to_owned())
    }
}

fn find_definition_line(src: &str, name: &str) -> Option<(u32, u32)> {
    let (prog, _) = parse_vbt(src);
    for item in prog.items {
        match item {
            VbtItem::VarDecl { name: n, span, .. }
            | VbtItem::SignalDecl { name: n, span, .. }
            | VbtItem::FnDecl { name: n, span, .. }
                if n == name =>
            {
                return Some((span.line, span.col));
            }
            _ => {}
        }
    }
    None
}
