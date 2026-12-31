//! Abstract syntax tree for VaneBit (`.vbt`).

use serde::{Deserialize, Serialize};

use crate::lexer::Span;

/// Supported VaneBit primitive and vector types.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VbtType {
    /// 64-bit IEEE-754 floating point (`Double` in MoonBit).
    Float,
    /// 32-bit signed integer (`Int` in MoonBit).
    Int,
    /// Boolean (`Bool` in MoonBit).
    Bool,
    /// UTF-8 string (`String` in MoonBit).
    Str,
    /// 3D vector `(Double, Double, Double)`.
    Vec3,
    /// Void/unit.
    Unit,
    /// Named user/engine type.
    Named(String),
}

impl VbtType {
    /// Maps a type annotation identifier into a [`VbtType`].
    pub fn from_ident(s: &str) -> Self {
        match s {
            "Float" | "Double" | "f64" | "f32" => Self::Float,
            "Int" | "i32" | "i64" => Self::Int,
            "Bool" | "bool" => Self::Bool,
            "String" | "Str" => Self::Str,
            "Vec3" | "vec3" => Self::Vec3,
            "Unit" | "Void" => Self::Unit,
            other => Self::Named(other.to_owned()),
        }
    }

    /// Returns the canonical MoonBit 1.0 type name.
    pub fn to_mbt_type(&self) -> &str {
        match self {
            Self::Float => "Double",
            Self::Int => "Int",
            Self::Bool => "Bool",
            Self::Str => "String",
            Self::Vec3 => "Vec3",
            Self::Unit => "Unit",
            Self::Named(n) => n.as_str(),
        }
    }

    /// Returns deterministic rollback wire size in bytes (`0` for non-pod strings).
    pub const fn rollback_byte_size(&self) -> usize {
        match self {
            Self::Float => 8,
            Self::Int => 4,
            Self::Bool => 1,
            Self::Vec3 => 24,
            Self::Str | Self::Unit | Self::Named(_) => 0,
        }
    }
}

/// Inspector range metadata attached via `@export(min: ..., max: ..., step: ...)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ExportAttr {
    /// Optional minimum slider bound.
    pub min: Option<f64>,
    /// Optional maximum slider bound.
    pub max: Option<f64>,
    /// Optional slider increment step.
    pub step: Option<f64>,
}

/// Parsed annotations decorating a top-level declaration.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Annotations {
    /// Present when `@export` decorates a variable.
    pub export: Option<ExportAttr>,
    /// Present when `@synced` marks deterministic rollback state.
    pub synced: bool,
    /// Present when `@signal` decorates a signal declaration.
    pub signal: bool,
    /// Present when `@server_only` restricts execution to `CompileTarget::Server`.
    pub server_only: bool,
    /// Present when `@client_only` restricts execution to `CompileTarget::Client`.
    pub client_only: bool,
}

/// Event handler kind supported at module top level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandlerKind {
    /// `on_init { ... }`
    Init,
    /// `on_tick(dt) { ... }`
    Tick(String),
    /// `on_input("Jump") { ... }`
    Input(String),
    /// `on_signal("landed") { ... }`
    Signal(String),
}

/// Binary operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `&&`
    And,
    /// `||`
    Or,
}

/// Expression node.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// Identifier reference (`jump_force`, `self`, `Audio`).
    Ident(String, Span),
    /// Float literal.
    Float(f64, Span),
    /// Integer literal.
    Int(i64, Span),
    /// Boolean literal.
    Bool(bool, Span),
    /// String literal.
    Str(String, Span),
    /// Field access (`obj.field`).
    Field {
        /// Receiver expression.
        object: Box<Expr>,
        /// Field name.
        field: String,
        /// Span of access.
        span: Span,
    },
    /// Function or method call (`callee(args...)`).
    Call {
        /// Callee expression.
        callee: Box<Expr>,
        /// Positional argument expressions.
        args: Vec<Expr>,
        /// Span of call.
        span: Span,
    },
    /// Binary operation.
    Binary {
        /// Operator.
        op: BinOp,
        /// Left operand.
        left: Box<Expr>,
        /// Right operand.
        right: Box<Expr>,
        /// Span of expression.
        span: Span,
    },
    /// Logical negation or arithmetic negation.
    Unary {
        /// `-` if `true`, `!` if `false`.
        neg: bool,
        /// Inner operand.
        expr: Box<Expr>,
        /// Span of expression.
        span: Span,
    },
}

impl Expr {
    /// Infers a best-effort [`VbtType`] for literal initializers.
    pub fn infer_type(&self) -> VbtType {
        match self {
            Self::Int(_, _) => VbtType::Int,
            Self::Bool(_, _) | Self::Unary { neg: false, .. } => VbtType::Bool,
            Self::Str(_, _) => VbtType::Str,
            Self::Call { callee, .. } => {
                if let Self::Ident(name, _) = callee.as_ref()
                    && name == "vec3"
                {
                    return VbtType::Vec3;
                }
                VbtType::Float
            }
            Self::Unary {
                neg: true, expr, ..
            } => expr.infer_type(),
            _ => VbtType::Float,
        }
    }
}

/// Statement node.
#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    /// Local `var name = expr`.
    Var {
        /// Variable name.
        name: String,
        /// Initializer expression.
        init: Expr,
        /// Source span.
        span: Span,
    },
    /// Assignment `target = value`.
    Assign {
        /// Assignment target (`Ident` or `Field`).
        target: Expr,
        /// Right-hand value.
        value: Expr,
        /// Source span.
        span: Span,
    },
    /// Deterministic fixed-tick coroutine suspension `wait(seconds)`.
    Wait {
        /// Duration expression in seconds.
        seconds: Expr,
        /// Source span.
        span: Span,
    },
    /// Conditional `if cond { ... } else { ... }`.
    If {
        /// Condition expression.
        cond: Expr,
        /// Then-branch statements.
        then_body: Vec<Stmt>,
        /// Optional else-branch statements.
        else_body: Vec<Stmt>,
        /// Source span.
        span: Span,
    },
    /// Loop `while cond { ... }`.
    While {
        /// Loop condition.
        cond: Expr,
        /// Body statements.
        body: Vec<Stmt>,
        /// Source span.
        span: Span,
    },
    /// `return expr?`.
    Return {
        /// Optional return expression.
        value: Option<Expr>,
        /// Source span.
        span: Span,
    },
    /// Standalone expression statement.
    Expr {
        /// Expression.
        expr: Expr,
        /// Source span.
        span: Span,
    },
}

/// Top-level declaration inside a `.vbt` file.
#[derive(Debug, Clone, PartialEq)]
pub enum VbtItem {
    /// Module-level variable or constant declaration.
    VarDecl {
        /// Annotations (`@export`, `@synced`, etc.).
        annotations: Annotations,
        /// `true` if declared with `const`.
        is_const: bool,
        /// Variable identifier.
        name: String,
        /// Optional explicit type.
        ty: Option<VbtType>,
        /// Initializer expression.
        init: Expr,
        /// Source span.
        span: Span,
    },
    /// Typed signal declaration (`@signal signal landed(impact_speed: Float)`).
    SignalDecl {
        /// Annotations.
        annotations: Annotations,
        /// Signal name.
        name: String,
        /// Parameter `(name, type)` list.
        params: Vec<(String, VbtType)>,
        /// Source span.
        span: Span,
    },
    /// Helper function declaration.
    FnDecl {
        /// Annotations.
        annotations: Annotations,
        /// Function identifier.
        name: String,
        /// Parameter list.
        params: Vec<(String, VbtType)>,
        /// Return type.
        ret_ty: VbtType,
        /// Body statements.
        body: Vec<Stmt>,
        /// Source span.
        span: Span,
    },
    /// Event handler block (`on_init`, `on_tick`, `on_input`, `on_signal`).
    HandlerDecl {
        /// Annotations.
        annotations: Annotations,
        /// Event binding.
        kind: HandlerKind,
        /// Body statements.
        body: Vec<Stmt>,
        /// Source span.
        span: Span,
    },
}

/// Complete parsed VaneBit script.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VbtProgram {
    /// Ordered top-level items.
    pub items: Vec<VbtItem>,
}
