//! # Ifá-Lang AST
//!
//! Abstract Syntax Tree types for Ifá-Lang programs.

use crate::domain::OduDomain;
use serde::{Deserialize, Serialize};

/// Represents side-effects a function can perform
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum Effect {
    /// Pure function, no side effects
    Pure,
    /// Yields/pauses (Osa / Concurrency)
    Async,
    /// Outbound network access (Otura)
    Network,
    /// File I/O access (Odi)
    FileIO,
    /// Modifies global/closure state
    State,
    /// Opaque/Unsafe FFI or Bridge calls
    Impure,
}

/// Source location for error reporting
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
}

/// A complete Ifá program
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Program {
    pub statements: Vec<Statement>,
}

/// An Iwa method requirement
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IwaMethod {
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: Option<TypeHint>,
    pub attributes: Vec<String>,
    pub span: Span,
}

/// An Iwa (Protocol/Trait) definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IwaDef {
    pub name: String,
    pub visibility: Visibility,
    pub methods: Vec<IwaMethod>,
    pub span: Span,
}

/// Visibility level for fields, functions, and classes
/// Follows Rust model: private by default
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Visibility {
    /// Private (default) - only accessible within same module/class
    /// Yoruba: ikoko (secret), àdáni (private)
    #[default]
    Private,

    /// Public - accessible from anywhere
    /// Yoruba: gbangba (open/public)
    Public,

    /// Package/crate internal - accessible within same package
    /// Yoruba: gbangba(ile) (public within home)
    Crate,
}

/// All statement types
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Statement {
    /// Iwa (Protocol/Trait) definition: iwa Logger { log(msg: Str) -> Ase; }
    IwaDef(IwaDef),

    /// Variable declaration: ayanmo x = 5;
    VarDecl {
        name: String,
        type_hint: Option<TypeHint>,
        value: Expression,
        visibility: Visibility,
        span: Span,
    },

    /// Assignment: x = 5;
    Assignment {
        target: AssignTarget,
        value: Expression,
        span: Span,
    },

    /// Import: iba std.otura; or iba { a, b } from std.otura;
    Import {
        path: Vec<String>,
        names: Option<Vec<String>>,
        span: Span,
    },

    /// Constant declaration: const X = 1;
    Const {
        name: String,
        value: Expression,
        visibility: Visibility,
        span: Span,
    },

    /// Alias declaration: alias X = Y;
    Alias {
        name: String,
        target: Box<Expression>,
        span: Span,
    },

    /// Odù call: Obara.fikun(10);
    Instruction { call: OduCall, span: Span },

    /// Enum definition: iru Color { Red, Rgb(Int, Int, Int) }
    EnumDef {
        name: String,
        visibility: Visibility,
        variants: Vec<EnumVariant>,
        span: Span,
    },

    /// Typed struct definition: struct Point { x: Int, y: Int }
    StructDef {
        name: String,
        visibility: Visibility,
        fields: Vec<StructField>,
        span: Span,
    },

    EseDef {
        name: String,
        visibility: Visibility,
        is_iranti: bool,
        params: Vec<Param>,
        return_type: Option<TypeHint>,
        body: Vec<Statement>,
        effects: Vec<Effect>,
        span: Span,
    },

    /// If statement
    If {
        condition: Expression,
        then_body: Vec<Statement>,
        else_body: Option<Vec<Statement>>,
        span: Span,
    },

    /// While loop
    While {
        condition: Expression,
        body: Vec<Statement>,
        span: Span,
    },

    /// For loop: fun i ninu items { }
    For {
        var: String,
        iterable: Expression,
        body: Vec<Statement>,
        span: Span,
    },

    /// Return statement
    Return {
        value: Option<Expression>,
        span: Span,
    },

    /// End statement: ase;
    Ase { span: Span },

    /// Strict mode directive: abo;
    Abo { span: Span },

    /// Taboo declaration: èèwọ̀: Ose -> Odi;
    Taboo {
        source: String, // Source domain (forbidden caller)
        target: String, // Target domain (forbidden callee)
        span: Span,
    },

    /// Assertion/Constraint: ewo x > 0; or assert balance >= 0, "must be positive";
    Ewo {
        condition: Expression,
        message: Option<String>,
        span: Span,
    },

    /// AssertType: assert_type(expr, Int);
    AssertType {
        value: Box<Expression>,
        type_hint: TypeHint,
        span: Span,
    },

    /// Opon (memory) directive: #opon kekere;
    Opon {
        size: String, // kekere, arinrin, nla, ailopin (or English aliases)
        span: Span,
    },

    /// Ori (Spiritual Exhaustion limit) directive: #ori 500;
    Ori { limit_ms: u64, span: Span },

    /// Ebo (offering/initiation): ebo "server"; or ebo "region" { ... }
    /// Body creates a scoped memory epoch — allocations are released at scope exit
    Ebo {
        offering: Expression,
        body: Option<Vec<Statement>>,
        span: Span,
    },

    /// Defer: defer { ... } — deferred cleanup block, runs at scope exit
    /// Yoruba: firanṣẹ (defer/put off), gbe (keep/preserve)
    Defer { body: Vec<Statement>, span: Span },

    /// Update: x += 5; x++;
    Update {
        target: AssignTarget,
        op: UpdateOp,
        value: Option<Expression>,
        span: Span,
    },

    /// Match statement: yàn (condition) { arm1, arm2, ... }
    Match {
        condition: Expression,
        arms: Vec<MatchArm>,
        span: Span,
    },

    /// Expression statement (for calls without semicolon handling)
    Expr { expr: Expression, span: Span },

    /// Ailewu (unsafe) block - allows low-level operations
    /// Dual lexicon: ailewu { } or unsafe { }
    /// Yoruba: àìléwu = without danger (ironic - actually means "this is dangerous")
    Ailewu { body: Vec<Statement>, span: Span },

    /// Yield execution: jowo 1000; or yield 1000;
    Yield { duration: Expression, span: Span },

    /// Try/Catch/Finally block: gbiyanju { ... } gba (err) { ... } nipari { ... }
    ///
    /// The `finally_body` is OPTIONAL. When present, it MUST execute on all
    /// exit paths: normal completion, caught error, or error propagation.
    /// This implements the guarantee in §12.4 of the spec.
    Try {
        try_body: Vec<Statement>,
        catch_var: String,
        catch_body: Vec<Statement>,
        finally_body: Option<Vec<Statement>>,
        span: Span,
    },

    /// Break out of the nearest loop: da;
    /// Dual lexicon: da; or break;
    Break { span: Span },

    /// Continue to the next loop iteration: tesiwaju;
    /// Dual lexicon: tesiwaju; or bayan; or continue;
    Continue { span: Span },

    /// Throw an exception: ta expr;
    /// Dual lexicon: ta; or throw;
    Throw { value: Expression, span: Span },
}

/// A struct field definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructField {
    pub name: String,
    pub type_hint: TypeHint,
}

/// Enum variant definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnumVariant {
    pub name: String,
    pub fields: Vec<TypeHint>,
}

/// Match arm: pattern (if guard)? => body
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchArm {
    pub pattern: MatchPattern,
    pub guard: Option<Expression>,
    pub body: Vec<Statement>,
}

/// Match pattern
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MatchPattern {
    /// Literal pattern: 200, "hello"
    Literal(Expression),
    /// Range pattern: 90..99
    Range {
        start: Box<Expression>,
        end: Box<Expression>,
    },
    /// Success result pattern: Ire(v) or Ire(_)
    Ire(Option<String>),
    /// Error result pattern: Ibi(e) or Ibi(_)
    Ibi(Option<String>),
    /// List destructuring pattern: [a, b, _]
    List(Vec<Option<String>>),
    /// Enum variant pattern: Color.Red or Color.Rgb(r, g, b)
    Variant {
        enum_name: String,
        variant_name: String,
        bindings: Vec<Option<String>>,
    },
    /// Wildcard pattern: _
    Wildcard,
}

/// Assignment target
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AssignTarget {
    Variable(String),
    Index {
        name: String,
        index: Box<Expression>,
    },
    Field {
        object: String,
        fields: Vec<String>,
    },
    Dereference(Box<Expression>),
}

/// Update operator for augmented assignments
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateOp {
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
    /// `%=` modulo-assign
    ModAssign,
}

/// Function parameter
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub type_hint: Option<TypeHint>,
    pub default_value: Option<Expression>,
}

/// Type hints for optional static typing
/// Supports both high-level dynamic types and low-level static types
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TypeHint {
    // ═══════════════════════════════════════════════════════════════════
    // High-Level (Dynamic) Types
    // ═══════════════════════════════════════════════════════════════════
    /// Dynamic integer (IfaValue::Int)
    Int,
    /// Dynamic float (IfaValue::Float)
    Float,
    /// Dynamic string (IfaValue::Str)
    Str,
    /// Dynamic boolean (IfaValue::Bool)
    Bool,
    /// Dynamic list (IfaValue::List)
    List,
    /// Dynamic map (IfaValue::Map)
    Map,
    /// Any type (fully dynamic)
    Any,
    /// Function with specified parameters, return type, and effects
    Function {
        params: Vec<TypeHint>,
        ret: Box<TypeHint>,
        effects: Vec<Effect>,
    },
    /// Custom/user-defined type
    Custom(String),
    /// Generic/parameterized type: Result<T, E>, List<T>, Map<K, V>
    Generic {
        name: String,
        params: Vec<TypeHint>,
    },
    /// Iwa structural type (protocol/trait)
    Iwa(String),

    // ═══════════════════════════════════════════════════════════════════
    // Low-Level (Static) Types - Requires ailewu or static context
    // ═══════════════════════════════════════════════════════════════════
    /// Signed integers with explicit size
    I8,
    I16,
    I32,
    I64,
    /// Unsigned integers with explicit size
    U8,
    U16,
    U32,
    U64,
    /// Floating point with explicit size
    F32,
    F64,
    /// Raw pointer: *T (e.g., *i32, *u8)
    /// Yoruba: àmì (pointer/sign)
    Ptr(Box<TypeHint>),
    /// Reference: &T (borrowed, tracked by IwaEngine)
    /// Yoruba: ìtọ́kasí (reference)
    Ref(Box<TypeHint>),
    /// Mutable reference: &mut T
    RefMut(Box<TypeHint>),
    /// Fixed-size array: [T; N]
    Array {
        element: Box<TypeHint>,
        size: usize,
    },
    /// Void/unit type (for function returns)
    Void,
}

impl TypeHint {
    /// Check if this is a low-level (static) type requiring strict checking
    pub fn is_low_level(&self) -> bool {
        matches!(
            self,
            TypeHint::I8
                | TypeHint::I16
                | TypeHint::I32
                | TypeHint::I64
                | TypeHint::U8
                | TypeHint::U16
                | TypeHint::U32
                | TypeHint::U64
                | TypeHint::F32
                | TypeHint::F64
                | TypeHint::Ptr(_)
                | TypeHint::Ref(_)
                | TypeHint::RefMut(_)
                | TypeHint::Array { .. }
                | TypeHint::Void
        )
    }

    /// Check if this is a pointer or reference type (requires borrow tracking)
    pub fn is_pointer_like(&self) -> bool {
        matches!(
            self,
            TypeHint::Ptr(_) | TypeHint::Ref(_) | TypeHint::RefMut(_)
        )
    }

    /// Check if this type requires ailewu (unsafe) context
    pub fn requires_ailewu(&self) -> bool {
        matches!(self, TypeHint::Ptr(_))
    }

    /// Get the size in bytes for primitive types (None for dynamic/composite)
    pub fn size_bytes(&self) -> Option<usize> {
        match self {
            TypeHint::I8 | TypeHint::U8 => Some(1),
            TypeHint::I16 | TypeHint::U16 => Some(2),
            TypeHint::I32 | TypeHint::U32 | TypeHint::F32 => Some(4),
            TypeHint::I64 | TypeHint::U64 | TypeHint::F64 => Some(8),
            TypeHint::Bool => Some(1),
            TypeHint::Void => Some(0),
            _ => None,
        }
    }
}

/// An expression with source location
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Expression {
    pub kind: ExprKind,
    pub span: Span,
}

impl Expression {
    pub fn new(kind: ExprKind, span: Span) -> Self {
        Self { kind, span }
    }
}

/// All expression types
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ExprKind {
    /// Integer literal
    Int(i64),

    /// Float literal
    Float(f64),

    /// String literal
    String(String),

    /// Boolean literal
    Bool(bool),

    /// Nil/null
    Nil,

    /// Variable reference
    Identifier(String),

    /// Binary operation
    BinaryOp {
        left: Box<Expression>,
        op: BinaryOperator,
        right: Box<Expression>,
    },

    /// Unary operation
    UnaryOp {
        op: UnaryOperator,
        expr: Box<Expression>,
    },

    /// Odù domain call: Obara.fikun(10)
    OduCall(OduCall),

    /// Method call: obj.method(args)
    MethodCall {
        object: Box<Expression>,
        method: String,
        args: Vec<Expression>,
        is_optional: bool,
    },

    /// Property access: obj.field
    Get {
        object: Box<Expression>,
        name: String,
        is_optional: bool,
    },

    /// Function call: func(args)
    Call { name: String, args: Vec<Expression> },

    /// Await expression: reti expr
    Await(Box<Expression>),

    /// List literal: [1, 2, 3]
    List(Vec<Expression>),

    /// Map literal: { "key": value }
    Map(Vec<(Expression, Expression)>),

    /// Set literal: Set { 1, 2, 3 }
    Set(Vec<Expression>),

    /// Index access: arr\[0\]
    Index {
        object: Box<Expression>,
        index: Box<Expression>,
        is_optional: bool,
    },

    /// Error propagation operator: `expr?`
    /// §12.3: If `expr` evaluates to an error value, immediately return it from
    /// the enclosing function. Otherwise, unwrap and yield the Ok value.
    Try(Box<Expression>),

    /// Interpolated string literal: $"Count: {x}"
    InterpolatedString { parts: Vec<InterpolatedPart> },

    /// Anonymous function (lambda): ese(params) { body }
    /// Captures enclosing scope as a closure.
    Lambda {
        params: Vec<Param>,
        body: Vec<Statement>,
    },

    /// Explicit ownership transfer (zero-copy messaging)
    /// Yoruba: yanda (surrender) or move
    MoveExpr(Box<Expression>),

    /// Isolated object graph
    Iso(Box<Expression>),
}

/// A part of an interpolated string
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InterpolatedPart {
    Literal(String),
    Expression(Box<Expression>),
}

/// Odù domain method call
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OduCall {
    pub domain: OduDomain,
    pub method: String,
    pub args: Vec<Expression>,
    pub is_optional: bool,
    /// E6: Set by semantic analyzer if the domain ID is known statically
    pub resolved_domain: Option<u8>,
    /// E6: Set by semantic analyzer if the method ID is known statically (for CallOduFast)
    pub resolved_method_id: Option<u16>,
    pub span: Span,
}

/// Binary operators
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BinaryOperator {
    // Arithmetic
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    /// `**` exponentiation (right-associative)
    Power,

    // Comparison
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,

    // Logical
    And,
    Or,

    // Bitwise
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,

    /// `??` null coalescing: evaluates to rhs if lhs is null/nil
    NullCoalesce,
}

/// Unary operators
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnaryOperator {
    Neg,
    Not,
    AddressOf,    // &x
    AddressOfMut, // &mut x
    Dereference,  // *x
}

impl std::fmt::Display for BinaryOperator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Add => write!(f, "+"),
            Self::Sub => write!(f, "-"),
            Self::Mul => write!(f, "*"),
            Self::Div => write!(f, "/"),
            Self::Mod => write!(f, "%"),
            Self::Power => write!(f, "**"),
            Self::Eq => write!(f, "=="),
            Self::NotEq => write!(f, "!="),
            Self::Lt => write!(f, "<"),
            Self::LtEq => write!(f, "<="),
            Self::Gt => write!(f, ">"),
            Self::GtEq => write!(f, ">="),
            Self::And => write!(f, "&&"),
            Self::Or => write!(f, "||"),
            Self::BitAnd => write!(f, "&"),
            Self::BitOr => write!(f, "|"),
            Self::BitXor => write!(f, "^"),
            Self::Shl => write!(f, "<<"),
            Self::Shr => write!(f, ">>"),
            Self::NullCoalesce => write!(f, "??"),
        }
    }
}

impl Statement {
    pub fn span(&self) -> &Span {
        match self {
            Statement::IwaDef(def) => &def.span,
            Statement::VarDecl { span, .. }
            | Statement::Assignment { span, .. }
            | Statement::Import { span, .. }
            | Statement::Const { span, .. }
            | Statement::Alias { span, .. }
            | Statement::Instruction { span, .. }
            | Statement::EnumDef { span, .. }
            | Statement::StructDef { span, .. }
            | Statement::EseDef { span, .. }
            | Statement::If { span, .. }
            | Statement::While { span, .. }
            | Statement::For { span, .. }
            | Statement::Return { span, .. }
            | Statement::Ase { span }
            | Statement::Abo { span }
            | Statement::Taboo { span, .. }
            | Statement::Ewo { span, .. }
            | Statement::AssertType { span, .. }
            | Statement::Opon { span, .. }
            | Statement::Ori { span, .. }
            | Statement::Ebo { span, .. }
            | Statement::Defer { span, .. }
            | Statement::Update { span, .. }
            | Statement::Match { span, .. }
            | Statement::Expr { span, .. }
            | Statement::Ailewu { span, .. }
            | Statement::Yield { span, .. }
            | Statement::Try { span, .. }
            | Statement::Break { span }
            | Statement::Continue { span }
            | Statement::Throw { span, .. } => span,
        }
    }
}
