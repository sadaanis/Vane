//! VaneBit (`.vbt`) lexer with exact 1-based `(line, col)` spans.

use serde::{Deserialize, Serialize};

/// Exact source span inside a `.vbt` document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Span {
    /// 1-based starting line number.
    pub line: u32,
    /// 1-based starting column number.
    pub col: u32,
    /// 1-based ending column number (on the starting line).
    pub end_col: u32,
    /// Starting byte offset.
    pub start: usize,
    /// Exclusive ending byte offset.
    pub end: usize,
}

/// Token kind produced by [`tokenize`].
#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    /// `@export`, `@signal`, `@synced`, `@server_only`, `@client_only`, etc.
    Annotation(String),
    /// Identifier.
    Ident(String),
    /// Integer literal.
    Int(i64),
    /// Floating-point literal.
    Float(f64),
    /// Double-quoted string literal.
    Str(String),
    /// Keyword `var`.
    Var,
    /// Keyword `const`.
    Const,
    /// Keyword `fn`.
    Fn,
    /// Keyword `signal`.
    Signal,
    /// Keyword `if`.
    If,
    /// Keyword `else`.
    Else,
    /// Keyword `while`.
    While,
    /// Keyword `return`.
    Return,
    /// Keyword `wait`.
    Wait,
    /// Boolean literal `true`.
    True,
    /// Boolean literal `false`.
    False,
    /// Keyword `on_init`.
    OnInit,
    /// Keyword `on_tick`.
    OnTick,
    /// Keyword `on_input`.
    OnInput,
    /// Keyword `on_signal`.
    OnSignal,
    /// `(`
    LParen,
    /// `)`
    RParen,
    /// `{`
    LBrace,
    /// `}`
    RBrace,
    /// `,`
    Comma,
    /// `:`
    Colon,
    /// `;`
    Semi,
    /// `.`
    Dot,
    /// `->`
    Arrow,
    /// `=`
    Eq,
    /// `==`
    EqEq,
    /// `!=`
    BangEq,
    /// `<`
    Lt,
    /// `<=`
    LtEq,
    /// `>`
    Gt,
    /// `>=`
    GtEq,
    /// `+`
    Plus,
    /// `-`
    Minus,
    /// `*`
    Star,
    /// `/`
    Slash,
    /// `&&`
    AndAnd,
    /// `||`
    OrOr,
    /// `!`
    Bang,
    /// End of file.
    Eof,
}

/// Token paired with its exact source [`Span`].
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// Lexical category and literal payload.
    pub kind: TokenKind,
    /// Exact source position.
    pub span: Span,
}

/// Structured lexical or syntax diagnostic suitable for LSP `publishDiagnostics`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VbtDiagnostic {
    /// 1-based line number.
    pub line: u32,
    /// 1-based column number.
    pub col: u32,
    /// 1-based end column number.
    pub end_col: u32,
    /// Human-readable error description.
    pub message: String,
    /// LSP severity (`1` = Error, `2` = Warning, `3` = Info).
    pub severity: u8,
}

/// Tokenizes a VaneBit `.vbt` source string, collecting any lexical diagnostics without panicking.
#[allow(clippy::too_many_lines)]
pub fn tokenize(src: &str) -> (Vec<Token>, Vec<VbtDiagnostic>) {
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut line = 1u32;
    let mut col = 1u32;
    let mut tokens = Vec::new();
    let mut diags = Vec::new();

    while i < bytes.len() {
        let ch = bytes[i];
        if ch == b' ' || ch == b'\t' || ch == b'\r' {
            i += 1;
            col += 1;
            continue;
        }
        if ch == b'\n' {
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        // Line comment //
        if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
                col += 1;
            }
            continue;
        }
        // Block comment /* ... */
        if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            col += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                i += 1;
            }
            if i + 1 < bytes.len() {
                i += 2;
                col += 2;
            } else {
                diags.push(VbtDiagnostic {
                    line,
                    col,
                    end_col: col + 1,
                    message: "unterminated block comment".to_owned(),
                    severity: 1,
                });
                break;
            }
            continue;
        }

        let start = i;
        let start_col = col;

        // Annotation @ident
        if ch == b'@' {
            i += 1;
            col += 1;
            let name_start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
                col += 1;
            }
            let name = String::from_utf8_lossy(&bytes[name_start..i]).into_owned();
            if name.is_empty() {
                diags.push(VbtDiagnostic {
                    line,
                    col: start_col,
                    end_col: col + 1,
                    message: "expected annotation name after '@'".to_owned(),
                    severity: 1,
                });
            } else {
                tokens.push(Token {
                    kind: TokenKind::Annotation(name),
                    span: Span {
                        line,
                        col: start_col,
                        end_col: col,
                        start,
                        end: i,
                    },
                });
            }
            continue;
        }

        // String literal
        if ch == b'"' {
            i += 1;
            col += 1;
            let mut val = String::new();
            let mut closed = false;
            while i < bytes.len() {
                let c = bytes[i];
                if c == b'"' {
                    i += 1;
                    col += 1;
                    closed = true;
                    break;
                }
                if c == b'\\' && i + 1 < bytes.len() {
                    i += 1;
                    col += 1;
                    let esc = match bytes[i] {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'"' => '"',
                        b'\\' => '\\',
                        other => other as char,
                    };
                    val.push(esc);
                    i += 1;
                    col += 1;
                    continue;
                }
                if c == b'\n' {
                    break;
                }
                val.push(c as char);
                i += 1;
                col += 1;
            }
            if !closed {
                diags.push(VbtDiagnostic {
                    line,
                    col: start_col,
                    end_col: col,
                    message: "unterminated string literal".to_owned(),
                    severity: 1,
                });
            }
            tokens.push(Token {
                kind: TokenKind::Str(val),
                span: Span {
                    line,
                    col: start_col,
                    end_col: col,
                    start,
                    end: i,
                },
            });
            continue;
        }

        // Number literal
        if ch.is_ascii_digit() {
            let mut is_float = false;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                i += 1;
                col += 1;
            }
            if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
                is_float = true;
                i += 1;
                col += 1;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                    i += 1;
                    col += 1;
                }
            }
            let raw = String::from_utf8_lossy(&bytes[start..i]).replace('_', "");
            let kind = if is_float {
                TokenKind::Float(raw.parse::<f64>().unwrap_or(0.0))
            } else {
                TokenKind::Int(raw.parse::<i64>().unwrap_or(0))
            };
            tokens.push(Token {
                kind,
                span: Span {
                    line,
                    col: start_col,
                    end_col: col,
                    start,
                    end: i,
                },
            });
            continue;
        }

        // Identifier or keyword
        if ch.is_ascii_alphabetic() || ch == b'_' {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
                col += 1;
            }
            let text = String::from_utf8_lossy(&bytes[start..i]);
            let kind = match text.as_ref() {
                "var" => TokenKind::Var,
                "const" => TokenKind::Const,
                "fn" => TokenKind::Fn,
                "signal" => TokenKind::Signal,
                "if" => TokenKind::If,
                "else" => TokenKind::Else,
                "while" => TokenKind::While,
                "return" => TokenKind::Return,
                "wait" => TokenKind::Wait,
                "true" => TokenKind::True,
                "false" => TokenKind::False,
                "on_init" => TokenKind::OnInit,
                "on_tick" => TokenKind::OnTick,
                "on_input" => TokenKind::OnInput,
                "on_signal" => TokenKind::OnSignal,
                other => TokenKind::Ident(other.to_owned()),
            };
            tokens.push(Token {
                kind,
                span: Span {
                    line,
                    col: start_col,
                    end_col: col,
                    start,
                    end: i,
                },
            });
            continue;
        }

        // Two-char operators
        let next = bytes.get(i + 1).copied();
        let two = match (ch, next) {
            (b'-', Some(b'>')) => Some(TokenKind::Arrow),
            (b'=', Some(b'=')) => Some(TokenKind::EqEq),
            (b'!', Some(b'=')) => Some(TokenKind::BangEq),
            (b'<', Some(b'=')) => Some(TokenKind::LtEq),
            (b'>', Some(b'=')) => Some(TokenKind::GtEq),
            (b'&', Some(b'&')) => Some(TokenKind::AndAnd),
            (b'|', Some(b'|')) => Some(TokenKind::OrOr),
            _ => None,
        };
        if let Some(kind) = two {
            i += 2;
            col += 2;
            tokens.push(Token {
                kind,
                span: Span {
                    line,
                    col: start_col,
                    end_col: col,
                    start,
                    end: i,
                },
            });
            continue;
        }

        // Single-char punctuation/operators
        let single = match ch {
            b'(' => Some(TokenKind::LParen),
            b')' => Some(TokenKind::RParen),
            b'{' => Some(TokenKind::LBrace),
            b'}' => Some(TokenKind::RBrace),
            b',' => Some(TokenKind::Comma),
            b':' => Some(TokenKind::Colon),
            b';' => Some(TokenKind::Semi),
            b'.' => Some(TokenKind::Dot),
            b'=' => Some(TokenKind::Eq),
            b'<' => Some(TokenKind::Lt),
            b'>' => Some(TokenKind::Gt),
            b'+' => Some(TokenKind::Plus),
            b'-' => Some(TokenKind::Minus),
            b'*' => Some(TokenKind::Star),
            b'/' => Some(TokenKind::Slash),
            b'!' => Some(TokenKind::Bang),
            _ => None,
        };
        i += 1;
        col += 1;
        if let Some(kind) = single {
            tokens.push(Token {
                kind,
                span: Span {
                    line,
                    col: start_col,
                    end_col: col,
                    start,
                    end: i,
                },
            });
        } else {
            diags.push(VbtDiagnostic {
                line,
                col: start_col,
                end_col: col,
                message: format!("unexpected character '{}'", ch as char),
                severity: 1,
            });
        }
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span {
            line,
            col,
            end_col: col,
            start: bytes.len(),
            end: bytes.len(),
        },
    });
    (tokens, diags)
}
