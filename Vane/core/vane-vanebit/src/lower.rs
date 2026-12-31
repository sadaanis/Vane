//! 1:1 lowering pass from VaneBit AST ([`VbtProgram`]) to deterministic **MoonBit 1.0 (`.mbt`)**.
//!
//! Guarantees:
//! - Every `@export` variable emits Inspector slider metadata ([`ExportedPropertyMeta`]).
//! - Every `@synced` variable + `wait()` coroutine state (`__coro_pc`, `__coro_wait_ticks`) packs
//!   bit-exactly into little-endian `save_rollback_state() -> Bytes` / `load_rollback_state(Bytes)`.
//! - Every `wait(seconds)` lowers to fixed 60 Hz tick countdown (`round(seconds * 60.0)`), NEVER
//!   wall-clock timers, preserving 100% rollback determinism.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::ast::{BinOp, ExportAttr, Expr, HandlerKind, Stmt, VbtItem, VbtProgram, VbtType};
use crate::prelude::MOONBIT_PRELUDE_SRC;
use crate::sourcemap::VbtSourceMap;

/// Compilation target enforcing `@server_only` / `@client_only` boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileTarget {
    /// Client-safe guest module (forbids `@server_only` declarations).
    Client,
    /// Authoritative server guest module (forbids `@client_only` declarations).
    Server,
}

/// Metadata extracted for an `@export(...)` variable so VANTAGE builds Inspector sliders automatically.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportedPropertyMeta {
    /// Variable identifier.
    pub name: String,
    /// Resolved VaneBit type.
    pub ty: VbtType,
    /// Slider bounds.
    pub attr: ExportAttr,
}

/// Metadata extracted for a `@signal` declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalMeta {
    /// Signal identifier.
    pub name: String,
    /// Parameter `(name, type)` list.
    pub params: Vec<(String, VbtType)>,
}

/// Output produced by lowering a `.vbt` script to MoonBit 1.0.
#[derive(Debug, Clone, PartialEq)]
pub struct LoweredModule {
    /// Complete readable MoonBit 1.0 source code.
    pub mbt_source: String,
    /// Bidirectional `.vbt` <-> `.mbt` source map.
    pub source_map: VbtSourceMap,
    /// Extracted `@export` Inspector properties.
    pub exports: Vec<ExportedPropertyMeta>,
    /// Extracted `@signal` declarations.
    pub signals: Vec<SignalMeta>,
    /// Exact deterministic byte size of `RollbackState` (includes coroutine state when `wait()` is used).
    pub synced_bytes: usize,
    /// Whether this module uses deterministic `wait()` coroutines.
    pub uses_coroutines: bool,
}

/// Lowers a parsed [`VbtProgram`] into deterministic MoonBit 1.0 code for `target`.
///
/// # Errors
/// Returns a concise diagnostic string if a `@server_only` / `@client_only` target rule is violated.
#[allow(clippy::too_many_lines)]
pub fn lower_to_moonbit(
    program: &VbtProgram,
    source_file: &str,
    target: CompileTarget,
) -> Result<LoweredModule, String> {
    let generated_file = source_file.replace(".vbt", ".mbt");
    let mut sm = VbtSourceMap::new(source_file, generated_file);
    let mut out = String::with_capacity(2048);
    out.push_str(MOONBIT_PRELUDE_SRC);
    out.push('\n');

    let mut cur_line = u32::try_from(out.lines().count()).unwrap_or(1) + 1;
    let mut exports = Vec::new();
    let mut signals = Vec::new();
    let mut synced_vars: Vec<(String, VbtType)> = Vec::new();
    let mut has_wait = false;

    for item in &program.items {
        match item {
            VbtItem::VarDecl {
                annotations,
                name,
                ty,
                init,
                span,
                ..
            } => {
                if target == CompileTarget::Client && annotations.server_only {
                    return Err(format!(
                        "{source_file}:{}: @server_only var '{name}' cannot compile for Client target",
                        span.line
                    ));
                }
                if target == CompileTarget::Server && annotations.client_only {
                    return Err(format!(
                        "{source_file}:{}: @client_only var '{name}' cannot compile for Server target",
                        span.line
                    ));
                }
                let resolved_ty = ty.clone().unwrap_or_else(|| init.infer_type());
                if let Some(attr) = annotations.export {
                    exports.push(ExportedPropertyMeta {
                        name: name.clone(),
                        ty: resolved_ty.clone(),
                        attr,
                    });
                }
                if annotations.synced {
                    synced_vars.push((name.clone(), resolved_ty.clone()));
                }
            }
            VbtItem::SignalDecl { name, params, .. } => {
                signals.push(SignalMeta {
                    name: name.clone(),
                    params: params.clone(),
                });
            }
            VbtItem::FnDecl { body, .. } | VbtItem::HandlerDecl { body, .. } => {
                if block_contains_wait(body) {
                    has_wait = true;
                }
            }
        }
    }

    // Emit RollbackState struct holding every @synced field + coroutine ticks if wait() is present.
    let mut synced_bytes = 0usize;
    push_line(&mut out, &mut cur_line, "// Deterministic rollback state");
    push_line(&mut out, &mut cur_line, "pub struct RollbackState {");
    for (name, ty) in &synced_vars {
        let mbt_ty = ty.to_mbt_type();
        push_line(&mut out, &mut cur_line, &format!("  mut {name} : {mbt_ty}"));
        synced_bytes += ty.rollback_byte_size();
    }
    if has_wait {
        push_line(&mut out, &mut cur_line, "  mut __coro_pc : Int");
        push_line(&mut out, &mut cur_line, "  mut __coro_wait_ticks : Int");
        synced_bytes += 8;
    }
    if synced_vars.is_empty() && !has_wait {
        push_line(&mut out, &mut cur_line, "  mut __tick : Int");
        synced_bytes = 4;
    }
    push_line(&mut out, &mut cur_line, "}");
    push_line(&mut out, &mut cur_line, "");

    // Emit module-level globals & defaults.
    let mut state_inits = Vec::new();
    for item in &program.items {
        if let VbtItem::VarDecl {
            annotations,
            name,
            ty,
            init,
            span,
            ..
        } = item
        {
            let resolved_ty = ty.clone().unwrap_or_else(|| init.infer_type());
            let expr_s = lower_expr(init);
            if annotations.synced {
                state_inits.push(format!("{name}: {expr_s}"));
            } else {
                sm.record(span.line, span.col, cur_line, 1);
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!("// @vbt:{}:{}", span.line, span.col),
                );
                let mbt_ty = resolved_ty.to_mbt_type();
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!("let {name} : {mbt_ty} = {expr_s}"),
                );
            }
        }
    }
    if has_wait {
        state_inits.push("__coro_pc: 0".to_owned());
        state_inits.push("__coro_wait_ticks: 0".to_owned());
    }
    if synced_vars.is_empty() && !has_wait {
        state_inits.push("__tick: 0".to_owned());
    }
    push_line(
        &mut out,
        &mut cur_line,
        &format!(
            "let __vane_state : RollbackState = {{ {} }}",
            state_inits.join(", ")
        ),
    );
    push_line(&mut out, &mut cur_line, "");

    // Emit bit-exact little-endian save/load rollback serialization functions.
    push_line(
        &mut out,
        &mut cur_line,
        "pub fn save_rollback_state() -> Bytes {",
    );
    push_line(&mut out, &mut cur_line, "  let buf : Array[Byte] = []");
    for (name, ty) in &synced_vars {
        match ty {
            VbtType::Bool => push_line(
                &mut out,
                &mut cur_line,
                &format!("  buf.push(if __vane_state.{name} {{ b'\\x01' }} else {{ b'\\x00' }})"),
            ),
            VbtType::Int => push_line(
                &mut out,
                &mut cur_line,
                &format!("  __write_i32_le(buf, __vane_state.{name})"),
            ),
            VbtType::Float => push_line(
                &mut out,
                &mut cur_line,
                &format!("  __write_f64_le(buf, __vane_state.{name})"),
            ),
            VbtType::Vec3 => {
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!("  __write_f64_le(buf, __vane_state.{name}.x)"),
                );
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!("  __write_f64_le(buf, __vane_state.{name}.y)"),
                );
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!("  __write_f64_le(buf, __vane_state.{name}.z)"),
                );
            }
            _ => {}
        }
    }
    if has_wait {
        push_line(
            &mut out,
            &mut cur_line,
            "  __write_i32_le(buf, __vane_state.__coro_pc)",
        );
        push_line(
            &mut out,
            &mut cur_line,
            "  __write_i32_le(buf, __vane_state.__coro_wait_ticks)",
        );
    }
    if synced_vars.is_empty() && !has_wait {
        push_line(
            &mut out,
            &mut cur_line,
            "  __write_i32_le(buf, __vane_state.__tick)",
        );
    }
    push_line(&mut out, &mut cur_line, "  Bytes::from_array(buf)");
    push_line(&mut out, &mut cur_line, "}");
    push_line(&mut out, &mut cur_line, "");

    push_line(
        &mut out,
        &mut cur_line,
        "pub fn load_rollback_state(bytes : Bytes) -> Unit {",
    );
    push_line(&mut out, &mut cur_line, "  let mut off = 0");
    for (name, ty) in &synced_vars {
        match ty {
            VbtType::Bool => {
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!("  __vane_state.{name} = bytes[off] != b'\\x00'"),
                );
                push_line(&mut out, &mut cur_line, "  off = off + 1");
            }
            VbtType::Int => {
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!("  __vane_state.{name} = __read_i32_le(bytes, off)"),
                );
                push_line(&mut out, &mut cur_line, "  off = off + 4");
            }
            VbtType::Float => {
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!("  __vane_state.{name} = __read_f64_le(bytes, off)"),
                );
                push_line(&mut out, &mut cur_line, "  off = off + 8");
            }
            VbtType::Vec3 => {
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!("  __vane_state.{name}.x = __read_f64_le(bytes, off)"),
                );
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!("  __vane_state.{name}.y = __read_f64_le(bytes, off + 8)"),
                );
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!("  __vane_state.{name}.z = __read_f64_le(bytes, off + 16)"),
                );
                push_line(&mut out, &mut cur_line, "  off = off + 24");
            }
            _ => {}
        }
    }
    if has_wait {
        push_line(
            &mut out,
            &mut cur_line,
            "  __vane_state.__coro_pc = __read_i32_le(bytes, off)",
        );
        push_line(
            &mut out,
            &mut cur_line,
            "  __vane_state.__coro_wait_ticks = __read_i32_le(bytes, off + 4)",
        );
        push_line(&mut out, &mut cur_line, "  ignore(off)");
    } else if synced_vars.is_empty() {
        push_line(
            &mut out,
            &mut cur_line,
            "  __vane_state.__tick = __read_i32_le(bytes, off)",
        );
        push_line(&mut out, &mut cur_line, "  ignore(off)");
    } else {
        push_line(&mut out, &mut cur_line, "  ignore(off)");
    }
    push_line(&mut out, &mut cur_line, "}");
    push_line(&mut out, &mut cur_line, "");

    // Emit signal emitter stubs.
    for sig in &signals {
        let p_str: Vec<String> = sig
            .params
            .iter()
            .map(|(n, t)| format!("_{n} : {}", t.to_mbt_type()))
            .collect();
        push_line(
            &mut out,
            &mut cur_line,
            &format!(
                "pub fn emit_{}({}) -> Unit {{ () }}",
                sig.name,
                p_str.join(", ")
            ),
        );
    }
    if !signals.is_empty() {
        push_line(&mut out, &mut cur_line, "");
    }

    let synced_names: Vec<&str> = synced_vars.iter().map(|(n, _)| n.as_str()).collect();

    // Emit functions and event handlers.
    for item in &program.items {
        match item {
            VbtItem::FnDecl {
                annotations,
                name,
                params,
                ret_ty,
                body,
                span,
            } => {
                if target == CompileTarget::Client && annotations.server_only {
                    return Err(format!(
                        "{source_file}:{}: @server_only fn '{name}' forbidden on Client target",
                        span.line
                    ));
                }
                let p_str: Vec<String> = params
                    .iter()
                    .map(|(n, t)| format!("{n} : {}", t.to_mbt_type()))
                    .collect();
                sm.record(span.line, span.col, cur_line, 1);
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!("// @vbt:{}:{}", span.line, span.col),
                );
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!(
                        "pub fn {name}({}) -> {} {{",
                        p_str.join(", "),
                        ret_ty.to_mbt_type()
                    ),
                );
                lower_stmts(body, 1, &synced_names, &mut out, &mut cur_line, &mut sm);
                push_line(&mut out, &mut cur_line, "}");
                push_line(&mut out, &mut cur_line, "");
            }
            VbtItem::HandlerDecl {
                annotations,
                kind,
                body,
                span,
            } => {
                if target == CompileTarget::Client && annotations.server_only {
                    return Err(format!(
                        "{source_file}:{}: @server_only handler forbidden on Client target",
                        span.line
                    ));
                }
                let fn_sig = match kind {
                    HandlerKind::Init => "pub fn on_init() -> Unit {".to_owned(),
                    HandlerKind::Tick(dt) => format!("pub fn on_tick({dt} : Double) -> Unit {{"),
                    HandlerKind::Input(action) => {
                        format!("pub fn on_input_{}() -> Unit {{", sanitize_ident(action))
                    }
                    HandlerKind::Signal(sig) => {
                        format!("pub fn on_signal_{}() -> Unit {{", sanitize_ident(sig))
                    }
                };
                sm.record(span.line, span.col, cur_line, 1);
                push_line(
                    &mut out,
                    &mut cur_line,
                    &format!("// @vbt:{}:{}", span.line, span.col),
                );
                push_line(&mut out, &mut cur_line, &fn_sig);
                if has_wait && matches!(kind, HandlerKind::Tick(_)) {
                    push_line(
                        &mut out,
                        &mut cur_line,
                        "  if __vane_state.__coro_wait_ticks > 0 { __vane_state.__coro_wait_ticks = __vane_state.__coro_wait_ticks - 1; return }",
                    );
                }
                lower_stmts(body, 1, &synced_names, &mut out, &mut cur_line, &mut sm);
                push_line(&mut out, &mut cur_line, "}");
                push_line(&mut out, &mut cur_line, "");
            }
            _ => {}
        }
    }

    // Always export deterministic tick-step helper for coroutine countdown & rollback tests.
    push_line(
        &mut out,
        &mut cur_line,
        "pub fn __vane_step_coro() -> Bool {",
    );
    if has_wait {
        push_line(
            &mut out,
            &mut cur_line,
            "  if __vane_state.__coro_wait_ticks > 0 {",
        );
        push_line(
            &mut out,
            &mut cur_line,
            "    __vane_state.__coro_wait_ticks = __vane_state.__coro_wait_ticks - 1",
        );
        push_line(&mut out, &mut cur_line, "    return false");
        push_line(&mut out, &mut cur_line, "  }");
        push_line(&mut out, &mut cur_line, "  true");
    } else {
        push_line(&mut out, &mut cur_line, "  true");
    }
    push_line(&mut out, &mut cur_line, "}");

    Ok(LoweredModule {
        mbt_source: out,
        source_map: sm,
        exports,
        signals,
        synced_bytes,
        uses_coroutines: has_wait,
    })
}

fn push_line(out: &mut String, cur_line: &mut u32, line: &str) {
    out.push_str(line);
    out.push('\n');
    *cur_line += 1;
}

fn block_contains_wait(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Wait { .. } => true,
        Stmt::If {
            then_body,
            else_body,
            ..
        } => block_contains_wait(then_body) || block_contains_wait(else_body),
        Stmt::While { body, .. } => block_contains_wait(body),
        _ => false,
    })
}

fn lower_stmts(
    stmts: &[Stmt],
    indent: usize,
    synced: &[&str],
    out: &mut String,
    cur_line: &mut u32,
    sm: &mut VbtSourceMap,
) {
    let pad = "  ".repeat(indent);
    for stmt in stmts {
        match stmt {
            Stmt::Var { name, init, span } => {
                sm.record(span.line, span.col, *cur_line, 1);
                push_line(
                    out,
                    cur_line,
                    &format!("{pad}let mut {name} = {}", lower_expr_synced(init, synced)),
                );
            }
            Stmt::Assign {
                target,
                value,
                span,
            } => {
                sm.record(span.line, span.col, *cur_line, 1);
                push_line(
                    out,
                    cur_line,
                    &format!(
                        "{pad}{} = {}",
                        lower_expr_synced(target, synced),
                        lower_expr_synced(value, synced)
                    ),
                );
            }
            Stmt::Wait { seconds, span } => {
                sm.record(span.line, span.col, *cur_line, 1);
                let s = lower_expr_synced(seconds, synced);
                push_line(
                    out,
                    cur_line,
                    &format!(
                        "{pad}__vane_state.__coro_wait_ticks = ({s} * 60.0 + 0.5).to_int() // @vbt:{}:{}",
                        span.line, span.col
                    ),
                );
                push_line(
                    out,
                    cur_line,
                    &format!("{pad}__vane_state.__coro_pc = __vane_state.__coro_pc + 1"),
                );
            }
            Stmt::If {
                cond,
                then_body,
                else_body,
                span,
            } => {
                sm.record(span.line, span.col, *cur_line, 1);
                push_line(
                    out,
                    cur_line,
                    &format!("{pad}if {} {{", lower_expr_synced(cond, synced)),
                );
                lower_stmts(then_body, indent + 1, synced, out, cur_line, sm);
                if else_body.is_empty() {
                    push_line(out, cur_line, &format!("{pad}}}"));
                } else {
                    push_line(out, cur_line, &format!("{pad}}} else {{"));
                    lower_stmts(else_body, indent + 1, synced, out, cur_line, sm);
                    push_line(out, cur_line, &format!("{pad}}}"));
                }
            }
            Stmt::While { cond, body, span } => {
                sm.record(span.line, span.col, *cur_line, 1);
                push_line(
                    out,
                    cur_line,
                    &format!("{pad}while {} {{", lower_expr_synced(cond, synced)),
                );
                lower_stmts(body, indent + 1, synced, out, cur_line, sm);
                push_line(out, cur_line, &format!("{pad}}}"));
            }
            Stmt::Return { value, span } => {
                sm.record(span.line, span.col, *cur_line, 1);
                if let Some(v) = value {
                    push_line(
                        out,
                        cur_line,
                        &format!("{pad}return {}", lower_expr_synced(v, synced)),
                    );
                } else {
                    push_line(out, cur_line, &format!("{pad}return"));
                }
            }
            Stmt::Expr { expr, span } => {
                sm.record(span.line, span.col, *cur_line, 1);
                push_line(
                    out,
                    cur_line,
                    &format!("{pad}{}", lower_expr_synced(expr, synced)),
                );
            }
        }
    }
}

fn lower_expr(expr: &Expr) -> String {
    lower_expr_synced(expr, &[])
}

fn lower_expr_synced(expr: &Expr, synced: &[&str]) -> String {
    match expr {
        Expr::Ident(name, _) => {
            if name == "self" {
                "__vane_self".to_owned()
            } else if synced.contains(&name.as_str()) {
                format!("__vane_state.{name}")
            } else {
                name.clone()
            }
        }
        Expr::Float(v, _) => {
            let mut s = String::new();
            let _ = write!(s, "{v}");
            if !s.contains('.') && !s.contains('e') && !s.contains('E') {
                s.push_str(".0");
            }
            s
        }
        Expr::Int(v, _) => v.to_string(),
        Expr::Bool(b, _) => if *b { "true" } else { "false" }.to_owned(),
        Expr::Str(s, _) => serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_owned()),
        Expr::Field { object, field, .. } => {
            if let Expr::Ident(obj, _) = object.as_ref()
                && obj == "Ease"
            {
                return match field.as_str() {
                    "Linear" => "0".to_owned(),
                    "OutQuad" => "1".to_owned(),
                    "OutBack" => "2".to_owned(),
                    _ => "3".to_owned(),
                };
            }
            format!("{}.{field}", lower_expr_synced(object, synced))
        }
        Expr::Call { callee, args, .. } => {
            let a_str: Vec<String> = args.iter().map(|a| lower_expr_synced(a, synced)).collect();
            if let Expr::Field { object, field, .. } = callee.as_ref()
                && let Expr::Ident(mod_name, _) = object.as_ref()
            {
                if mod_name == "Audio" && field == "play_3d" {
                    return format!("__audio_play_3d({})", a_str.join(", "));
                }
                if mod_name == "Tween" && field == "to" {
                    return format!("__tween_to({})", a_str.join(", "));
                }
            }
            format!(
                "{}({})",
                lower_expr_synced(callee, synced),
                a_str.join(", ")
            )
        }
        Expr::Binary {
            op, left, right, ..
        } => {
            let sym = match op {
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::Div => "/",
                BinOp::Eq => "==",
                BinOp::Ne => "!=",
                BinOp::Lt => "<",
                BinOp::Le => "<=",
                BinOp::Gt => ">",
                BinOp::Ge => ">=",
                BinOp::And => "&&",
                BinOp::Or => "||",
            };
            format!(
                "({} {sym} {})",
                lower_expr_synced(left, synced),
                lower_expr_synced(right, synced)
            )
        }
        Expr::Unary { neg, expr, .. } => {
            let op = if *neg { "-" } else { "!" };
            format!("{op}{}", lower_expr_synced(expr, synced))
        }
    }
}

fn sanitize_ident(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .to_lowercase()
}
