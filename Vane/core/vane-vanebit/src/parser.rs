//! Recursive-descent parser for VaneBit (`.vbt`) producing [`VbtProgram`] and structured
//! [`VbtDiagnostic`]s without panicking.

#![allow(clippy::single_match_else, clippy::manual_let_else)]

use crate::ast::{
    Annotations, BinOp, ExportAttr, Expr, HandlerKind, Stmt, VbtItem, VbtProgram, VbtType,
};
use crate::lexer::{Span, Token, TokenKind, VbtDiagnostic, tokenize};

/// Parses a VaneBit `.vbt` source string, returning the AST alongside any diagnostics.
pub fn parse_vbt(src: &str) -> (VbtProgram, Vec<VbtDiagnostic>) {
    let (tokens, mut diags) = tokenize(src);
    let mut parser = Parser {
        tokens,
        pos: 0,
        diags: &mut diags,
    };
    let program = parser.parse_program();
    (program, diags)
}

struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    diags: &'a mut Vec<VbtDiagnostic>,
}

impl Parser<'_> {
    fn peek(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .unwrap_or_else(|| self.tokens.last().expect("EOF token present"))
    }

    fn bump(&mut self) -> Token {
        let tok = self.peek().clone();
        if !matches!(tok.kind, TokenKind::Eof) {
            self.pos += 1;
        }
        tok
    }

    fn error_at(&mut self, span: Span, msg: impl Into<String>) {
        self.diags.push(VbtDiagnostic {
            line: span.line,
            col: span.col,
            end_col: span.end_col.max(span.col + 1),
            message: msg.into(),
            severity: 1,
        });
    }

    fn expect(&mut self, expected: &TokenKind, label: &str) -> Option<Token> {
        if &self.peek().kind == expected {
            Some(self.bump())
        } else {
            let sp = self.peek().span;
            self.error_at(sp, format!("expected {label}"));
            None
        }
    }

    fn eat(&mut self, target: &TokenKind) -> bool {
        if &self.peek().kind == target {
            self.bump();
            true
        } else {
            false
        }
    }

    fn parse_program(&mut self) -> VbtProgram {
        let mut items = Vec::new();
        while !matches!(self.peek().kind, TokenKind::Eof) {
            let anns = self.parse_annotations();
            match self.peek().kind.clone() {
                TokenKind::Var | TokenKind::Const => {
                    if let Some(it) = self.parse_var_decl(anns) {
                        items.push(it);
                    }
                }
                TokenKind::Signal => {
                    if let Some(it) = self.parse_signal_decl(anns) {
                        items.push(it);
                    }
                }
                TokenKind::Fn => {
                    if let Some(it) = self.parse_fn_decl(anns) {
                        items.push(it);
                    }
                }
                TokenKind::OnInit
                | TokenKind::OnTick
                | TokenKind::OnInput
                | TokenKind::OnSignal => {
                    if let Some(it) = self.parse_handler_decl(anns) {
                        items.push(it);
                    }
                }
                TokenKind::Eof => break,
                _ => {
                    let bad = self.bump();
                    self.error_at(bad.span, "unexpected token at top level");
                }
            }
        }
        VbtProgram { items }
    }

    fn parse_annotations(&mut self) -> Annotations {
        let mut anns = Annotations::default();
        while let TokenKind::Annotation(name) = self.peek().kind.clone() {
            let tok = self.bump();
            match name.as_str() {
                "export" => {
                    let mut attr = ExportAttr::default();
                    if self.eat(&TokenKind::LParen) {
                        while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
                            let key = match self.bump().kind {
                                TokenKind::Ident(k) => k,
                                _ => {
                                    self.error_at(tok.span, "expected export option name");
                                    break;
                                }
                            };
                            let _ = self.expect(&TokenKind::Colon, "':'");
                            let val = self.parse_signed_number();
                            match key.as_str() {
                                "min" => attr.min = val,
                                "max" => attr.max = val,
                                "step" => attr.step = val,
                                _ => {
                                    self.error_at(tok.span, format!("unknown @export key '{key}'"));
                                }
                            }
                            let _ = self.eat(&TokenKind::Comma);
                        }
                        let _ = self.expect(&TokenKind::RParen, "')'");
                    }
                    anns.export = Some(attr);
                }
                "synced" => anns.synced = true,
                "signal" => anns.signal = true,
                "server_only" => anns.server_only = true,
                "client_only" => anns.client_only = true,
                other => {
                    self.error_at(tok.span, format!("unknown annotation '@{other}'"));
                }
            }
        }
        anns
    }

    fn parse_signed_number(&mut self) -> Option<f64> {
        let neg = self.eat(&TokenKind::Minus);
        let sign = if neg { -1.0 } else { 1.0 };
        match self.peek().kind.clone() {
            TokenKind::Float(v) => {
                self.bump();
                Some(v * sign)
            }
            TokenKind::Int(v) => {
                self.bump();
                #[allow(clippy::cast_precision_loss)]
                Some((v as f64) * sign)
            }
            _ => {
                let sp = self.peek().span;
                self.error_at(sp, "expected numeric literal");
                None
            }
        }
    }

    fn parse_var_decl(&mut self, annotations: Annotations) -> Option<VbtItem> {
        let kw = self.bump();
        let is_const = matches!(kw.kind, TokenKind::Const);
        let name = match self.bump().kind {
            TokenKind::Ident(n) => n,
            _ => {
                self.error_at(kw.span, "expected variable name");
                return None;
            }
        };
        let ty = if self.eat(&TokenKind::Colon) {
            match self.bump().kind {
                TokenKind::Ident(t) => Some(VbtType::from_ident(&t)),
                _ => {
                    self.error_at(kw.span, "expected type name after ':'");
                    None
                }
            }
        } else {
            None
        };
        self.expect(&TokenKind::Eq, "'='")?;
        let init = self.parse_expr(0)?;
        let _ = self.eat(&TokenKind::Semi);
        Some(VbtItem::VarDecl {
            annotations,
            is_const,
            name,
            ty,
            init,
            span: kw.span,
        })
    }

    fn parse_signal_decl(&mut self, annotations: Annotations) -> Option<VbtItem> {
        let kw = self.bump();
        let name = match self.bump().kind {
            TokenKind::Ident(n) => n,
            _ => {
                self.error_at(kw.span, "expected signal name");
                return None;
            }
        };
        let params = self.parse_param_list();
        let _ = self.eat(&TokenKind::Semi);
        Some(VbtItem::SignalDecl {
            annotations,
            name,
            params,
            span: kw.span,
        })
    }

    fn parse_fn_decl(&mut self, annotations: Annotations) -> Option<VbtItem> {
        let kw = self.bump();
        let name = match self.bump().kind {
            TokenKind::Ident(n) => n,
            _ => {
                self.error_at(kw.span, "expected function name");
                return None;
            }
        };
        let params = self.parse_param_list();
        let ret_ty = if self.eat(&TokenKind::Arrow) {
            match self.bump().kind {
                TokenKind::Ident(t) => VbtType::from_ident(&t),
                _ => {
                    self.error_at(kw.span, "expected return type");
                    VbtType::Unit
                }
            }
        } else {
            VbtType::Unit
        };
        let body = self.parse_block();
        Some(VbtItem::FnDecl {
            annotations,
            name,
            params,
            ret_ty,
            body,
            span: kw.span,
        })
    }

    fn parse_handler_decl(&mut self, annotations: Annotations) -> Option<VbtItem> {
        let kw = self.bump();
        let kind = match kw.kind {
            TokenKind::OnInit => HandlerKind::Init,
            TokenKind::OnTick => {
                let mut param = "dt".to_owned();
                if self.eat(&TokenKind::LParen) {
                    if let TokenKind::Ident(p) = self.peek().kind.clone() {
                        param = p;
                        self.bump();
                    }
                    let _ = self.expect(&TokenKind::RParen, "')'");
                }
                HandlerKind::Tick(param)
            }
            TokenKind::OnInput => {
                self.expect(&TokenKind::LParen, "'('")?;
                let action = match self.bump().kind {
                    TokenKind::Str(s) | TokenKind::Ident(s) => s,
                    _ => {
                        self.error_at(kw.span, "expected input action name string");
                        return None;
                    }
                };
                self.expect(&TokenKind::RParen, "')'")?;
                HandlerKind::Input(action)
            }
            TokenKind::OnSignal => {
                self.expect(&TokenKind::LParen, "'('")?;
                let sig = match self.bump().kind {
                    TokenKind::Str(s) | TokenKind::Ident(s) => s,
                    _ => {
                        self.error_at(kw.span, "expected signal name string");
                        return None;
                    }
                };
                self.expect(&TokenKind::RParen, "')'")?;
                HandlerKind::Signal(sig)
            }
            _ => return None,
        };
        let body = self.parse_block();
        Some(VbtItem::HandlerDecl {
            annotations,
            kind,
            body,
            span: kw.span,
        })
    }

    fn parse_param_list(&mut self) -> Vec<(String, VbtType)> {
        let mut params = Vec::new();
        if !self.eat(&TokenKind::LParen) {
            return params;
        }
        while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
            let pname = match self.bump().kind {
                TokenKind::Ident(n) => n,
                _ => {
                    let sp = self.peek().span;
                    self.error_at(sp, "expected parameter name");
                    break;
                }
            };
            let pty = if self.eat(&TokenKind::Colon) {
                match self.bump().kind {
                    TokenKind::Ident(t) => VbtType::from_ident(&t),
                    _ => VbtType::Float,
                }
            } else {
                VbtType::Float
            };
            params.push((pname, pty));
            let _ = self.eat(&TokenKind::Comma);
        }
        let _ = self.expect(&TokenKind::RParen, "')'");
        params
    }

    fn parse_block(&mut self) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        if self.expect(&TokenKind::LBrace, "'{'").is_none() {
            return stmts;
        }
        while !matches!(self.peek().kind, TokenKind::RBrace | TokenKind::Eof) {
            if let Some(s) = self.parse_stmt() {
                stmts.push(s);
            }
        }
        let _ = self.expect(&TokenKind::RBrace, "'}'");
        stmts
    }

    fn parse_stmt(&mut self) -> Option<Stmt> {
        let sp = self.peek().span;
        match self.peek().kind.clone() {
            TokenKind::Var => {
                self.bump();
                let name = match self.bump().kind {
                    TokenKind::Ident(n) => n,
                    _ => {
                        self.error_at(sp, "expected local variable name");
                        return None;
                    }
                };
                self.expect(&TokenKind::Eq, "'='")?;
                let init = self.parse_expr(0)?;
                let _ = self.eat(&TokenKind::Semi);
                Some(Stmt::Var {
                    name,
                    init,
                    span: sp,
                })
            }
            TokenKind::Wait => {
                self.bump();
                self.expect(&TokenKind::LParen, "'('")?;
                let seconds = self.parse_expr(0)?;
                self.expect(&TokenKind::RParen, "')'")?;
                let _ = self.eat(&TokenKind::Semi);
                Some(Stmt::Wait { seconds, span: sp })
            }
            TokenKind::If => {
                self.bump();
                let cond = self.parse_expr(0)?;
                let then_body = self.parse_block();
                let else_body = if self.eat(&TokenKind::Else) {
                    if matches!(self.peek().kind, TokenKind::If) {
                        self.parse_stmt().into_iter().collect()
                    } else {
                        self.parse_block()
                    }
                } else {
                    Vec::new()
                };
                Some(Stmt::If {
                    cond,
                    then_body,
                    else_body,
                    span: sp,
                })
            }
            TokenKind::While => {
                self.bump();
                let cond = self.parse_expr(0)?;
                let body = self.parse_block();
                Some(Stmt::While {
                    cond,
                    body,
                    span: sp,
                })
            }
            TokenKind::Return => {
                self.bump();
                let value = if matches!(
                    self.peek().kind,
                    TokenKind::Semi | TokenKind::RBrace | TokenKind::Eof
                ) {
                    None
                } else {
                    self.parse_expr(0)
                };
                let _ = self.eat(&TokenKind::Semi);
                Some(Stmt::Return { value, span: sp })
            }
            _ => {
                let expr = self.parse_expr(0)?;
                if self.eat(&TokenKind::Eq) {
                    let value = self.parse_expr(0)?;
                    let _ = self.eat(&TokenKind::Semi);
                    Some(Stmt::Assign {
                        target: expr,
                        value,
                        span: sp,
                    })
                } else {
                    let _ = self.eat(&TokenKind::Semi);
                    Some(Stmt::Expr { expr, span: sp })
                }
            }
        }
    }

    fn parse_expr(&mut self, min_prec: u8) -> Option<Expr> {
        let mut lhs = self.parse_unary()?;
        while let Some((op, prec)) = binary_prec(&self.peek().kind) {
            if prec < min_prec {
                break;
            }
            let op_sp = self.bump().span;
            let rhs = self.parse_expr(prec + 1)?;
            lhs = Expr::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
                span: op_sp,
            };
        }
        Some(lhs)
    }

    fn parse_unary(&mut self) -> Option<Expr> {
        let sp = self.peek().span;
        if self.eat(&TokenKind::Minus) {
            let expr = self.parse_unary()?;
            return Some(Expr::Unary {
                neg: true,
                expr: Box::new(expr),
                span: sp,
            });
        }
        if self.eat(&TokenKind::Bang) {
            let expr = self.parse_unary()?;
            return Some(Expr::Unary {
                neg: false,
                expr: Box::new(expr),
                span: sp,
            });
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Option<Expr> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek().kind.clone() {
                TokenKind::Dot => {
                    let sp = self.bump().span;
                    let field = match self.bump().kind {
                        TokenKind::Ident(f) => f,
                        _ => {
                            self.error_at(sp, "expected field or method name after '.'");
                            return Some(expr);
                        }
                    };
                    expr = Expr::Field {
                        object: Box::new(expr),
                        field,
                        span: sp,
                    };
                }
                TokenKind::LParen => {
                    let sp = self.bump().span;
                    let mut args = Vec::new();
                    while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
                        if let Some(a) = self.parse_expr(0) {
                            args.push(a);
                        }
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    let _ = self.expect(&TokenKind::RParen, "')'");
                    expr = Expr::Call {
                        callee: Box::new(expr),
                        args,
                        span: sp,
                    };
                }
                _ => break,
            }
        }
        Some(expr)
    }

    fn parse_primary(&mut self) -> Option<Expr> {
        let tok = self.bump();
        match tok.kind {
            TokenKind::Ident(name) => Some(Expr::Ident(name, tok.span)),
            TokenKind::Float(v) => Some(Expr::Float(v, tok.span)),
            TokenKind::Int(v) => Some(Expr::Int(v, tok.span)),
            TokenKind::True => Some(Expr::Bool(true, tok.span)),
            TokenKind::False => Some(Expr::Bool(false, tok.span)),
            TokenKind::Str(s) => Some(Expr::Str(s, tok.span)),
            TokenKind::LParen => {
                let inner = self.parse_expr(0)?;
                let _ = self.expect(&TokenKind::RParen, "')'");
                Some(inner)
            }
            _ => {
                self.error_at(tok.span, "expected expression");
                None
            }
        }
    }
}

const fn binary_prec(kind: &TokenKind) -> Option<(BinOp, u8)> {
    match kind {
        TokenKind::OrOr => Some((BinOp::Or, 1)),
        TokenKind::AndAnd => Some((BinOp::And, 2)),
        TokenKind::EqEq => Some((BinOp::Eq, 3)),
        TokenKind::BangEq => Some((BinOp::Ne, 3)),
        TokenKind::Lt => Some((BinOp::Lt, 4)),
        TokenKind::LtEq => Some((BinOp::Le, 4)),
        TokenKind::Gt => Some((BinOp::Gt, 4)),
        TokenKind::GtEq => Some((BinOp::Ge, 4)),
        TokenKind::Plus => Some((BinOp::Add, 5)),
        TokenKind::Minus => Some((BinOp::Sub, 5)),
        TokenKind::Star => Some((BinOp::Mul, 6)),
        TokenKind::Slash => Some((BinOp::Div, 6)),
        _ => None,
    }
}
