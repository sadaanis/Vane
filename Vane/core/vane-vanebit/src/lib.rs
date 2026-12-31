//! VaneBit (`.vbt`) sole official sandboxed scripting language front-end for Project Vane.
//!
//! Lowers Luau-ergonomic `.vbt` scripts (`@export`, `@signal`, `@synced`, deterministic `wait()`
//! coroutines, zero-boilerplate game prelude) 1:1 into readable **MoonBit 1.0** -> deterministic
//! WebAssembly with bidirectional source maps and `vanebit-lsp`.

#![allow(clippy::doc_markdown, clippy::struct_excessive_bools)]

pub mod ast;
pub mod compiler;
pub mod lexer;
pub mod lower;
pub mod lsp;
pub mod parser;
pub mod prelude;
pub mod sourcemap;

use thiserror::Error;

pub use ast::{
    Annotations, BinOp, ExportAttr, Expr, HandlerKind, Stmt, VbtItem, VbtProgram, VbtType,
};
pub use compiler::{
    MoonBuildArtifact, check_vbt_diagnostics, compile_vbt_to_mbt, compile_vbt_with_moon,
    find_moon_binary,
};
pub use lexer::{Span, Token, TokenKind, VbtDiagnostic, tokenize};
pub use lower::{CompileTarget, ExportedPropertyMeta, LoweredModule, SignalMeta, lower_to_moonbit};
pub use lsp::VaneBitLspServer;
pub use parser::parse_vbt;
pub use prelude::{MOONBIT_PRELUDE_SRC, PRELUDE_MODULES, PreludeSymbol};
pub use sourcemap::{SourceMapEntry, VbtSourceMap};

/// Errors produced by VaneBit parsing, lowering, or MoonBit 1.0 compilation.
#[derive(Debug, Error)]
pub enum VaneBitError {
    /// Lexical or syntax diagnostics reported by the parser.
    #[error("vanebit syntax error ({} diagnostics)", .0.len())]
    Diagnostics(Vec<VbtDiagnostic>),
    /// Lowering error (e.g. `@server_only` code targeting `Client`).
    #[error("vanebit lower error: {0}")]
    Lower(String),
    /// MoonBit toolchain missing or returned non-zero status.
    #[error("moonbit toolchain error: {0}")]
    Toolchain(String),
    /// Filesystem I/O error.
    #[error("vanebit io error: {0}")]
    Io(String),
}
