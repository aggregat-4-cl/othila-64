//! Compilador Othila 64 -> Othila ISA (`.hisa`) e imagen Othila (`.himg`).
//!
//! Módulo `#![no_std]` sin asignación dinámica: el lexer, el AST, el asignador
//! de SRAM/registros y el emisor trabajan sobre arreglos de tamaño fijo y
//! buffers prestados por el llamador. Hipatia 64 reutiliza el ensamblador
//! determinista de `assembler.rs` para materializar el `.himg` final.

#![allow(dead_code)]

use crate::assembler::{assemble, DEFAULT_CODE_BASE};
use crate::diag::*;
use crate::isa::{Act, DType};
use crate::qprofile::{Mobility, NativeGate, QProfile};

// Códigos de diagnóstico propios del compilador Othila 64 / Hipatia LSP.
pub const E_OTH_SYNTAX: u16 = 2001;
pub const E_OTH_TYPE: u16 = 2002;
pub const E_OTH_PRIVILEGE: u16 = 2003;
pub const E_OTH_SRAM_OVERFLOW: u16 = 2004;
pub const E_OTH_COHERENCE: u16 = 2005;
pub const E_OTH_LIMIT: u16 = 2006;
pub const E_OTH_UNSUPPORTED: u16 = 2007;
/// W2010: advertencia del contrato NoC de 128 B por trama.
pub const W_OTH_NOC_CONTRACT: u16 = 2010;

/// Tamaño físico de una trama del bus NoC (1024 bits) y ventana de `noc.tx`.
pub const OTH_NOC_FRAME_BYTES: u32 = 128;
/// Dirección del metadato `tag` de `noc::send` (8 B adyacentes a la trama).
pub const OTH_NOC_TAG_ADDR: u32 = 0x0003_2000;

pub const OTH_CODE_BASE: u32 = DEFAULT_CODE_BASE as u32;
pub const OTH_DATA_BASE: u32 = 0x0001_0000;
/// Reserva máxima del código (4096 instrucciones de 8 B) por encima de la base.
pub const OTH_CODE_RESERVE: u32 = 0x0000_8000;
pub const OTH_SRAM_SIZE: u32 = 0x0020_0000;
pub const OTH_PAGE_SIZE: u32 = 0x0001_0000;

const MAX_TOKENS: usize = 8192;
const MAX_EXPRS: usize = 4096;
const MAX_STMTS: usize = 2048;
const MAX_BLOCKS: usize = 256;
const MAX_FUNCS: usize = 64;
const MAX_STATICS: usize = 512;
const MAX_CONSTS: usize = 64;
const MAX_PARAMS: usize = 8;
const MAX_ARGS: usize = 8;
const MAX_SYMS: usize = 160;
const MAX_INIT_VALUES: usize = 32768;
const MAX_CALL_DEPTH: u8 = 16;
const MAX_UNROLL: usize = 128;
const MAX_NOTES: usize = 256;

const NONE: u16 = u16::MAX;

fn default_help(code: u16) -> &'static str {
    match code {
        E_OTH_SYNTAX => "revisa la sintaxis de la sentencia; el compilador se recupera en el siguiente ';'",
        E_OTH_TYPE => "revisa tipos, dtypes, rangos de ScalarTy y compatibilidad de Tensor<dtype, 64, 64>",
        E_OTH_PRIVILEGE => "usa #![cluster(3)] para mmu::seal/isolate y clk::gate, o elimina la operación privilegiada",
        E_OTH_SRAM_OVERFLOW => "reduce pesos/tensores o revisa la forma física y la región SRAM declarada",
        E_OTH_COHERENCE => "reduce puertas/mediciones, acorta el bucle o usa un perfil con mayor COHERENCE_NS",
        E_OTH_LIMIT => "reduce el tamaño del programa o el número de elementos de la expresión",
        E_OTH_UNSUPPORTED => "consulta las primitivas y construcciones soportadas por Othila 64",
        W_OTH_NOC_CONTRACT => "divide el tensor en tramas de 128 B; el tag viaja en el metadato SRAM 0x32000",
        _ => "consulta la guía de lenguaje Othila 64 (docs/04_guia_lenguaje_othila64.md)",
    }
}

fn oth_err(line: u32, col: u32, code: u16, msg: &str) -> Diagnostic {
    Diagnostic::error(line, col, code, msg).with_help(default_help(code))
}

fn oth_err_range(line: u32, col: u32, end_line: u32, end_col: u32,
                 code: u16, msg: &str) -> Diagnostic {
    Diagnostic::error_range(line, col, end_line, end_col, code, msg)
        .with_help(default_help(code))
}

struct FixedBuf {
    buf: [u8; 160],
    len: usize,
}
impl FixedBuf {
    fn new() -> Self { Self { buf: [0u8; 160], len: 0 } }
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}
impl core::fmt::Write for FixedBuf {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let b = s.as_bytes();
        let n = (self.buf.len() - self.len).min(b.len());
        self.buf[self.len..self.len + n].copy_from_slice(&b[..n]);
        self.len += n;
        Ok(())
    }
}

fn scalar_range_diagnostic(v: i64, ty: ScalarTy, line: u32, col: u32) -> Diagnostic {
    use core::fmt::Write as _;
    let mut b = FixedBuf::new();
    let _ = write!(b, "valor {} fuera de rango: tipo esperado {} (rango {}..{}) y recibido entero literal/constante {}",
        v, ty.name(), ty.min(), ty.max(), v);
    oth_err(line, col, E_OTH_TYPE, b.as_str())
        .with_help("ajusta el valor al rango del tipo declarado o usa un cast explícito `expr as Tipo`")
}

fn coherence_diagnostic(available: u32, worst: u64, line: u32, col: u32) -> Diagnostic {
    use core::fmt::Write as _;
    let mut b = FixedBuf::new();
    let _ = write!(b, "presupuesto QPU excedido en peor caso: COHERENCE_NS disponible {} ns, peor caso acumulado {} ns",
        available, worst);
    oth_err(line, col, E_OTH_COHERENCE, b.as_str())
        .with_help("reduce puertas/mediciones, acorta el bucle o usa un perfil con mayor COHERENCE_NS")
}

fn noc_contract_diagnostic(bytes: u32, line: u32, col: u32) -> Diagnostic {
    use core::fmt::Write as _;
    let mut b = FixedBuf::new();
    let _ = write!(b, "tensor de {} B excede la ventana NoC de 128 B: noc.tx envía sólo una cabecera/trama de 128 B", bytes);
    Diagnostic::warning_range(line, col, line, col.saturating_add(1),
        W_OTH_NOC_CONTRACT, b.as_str())
        .with_help("el tag viaja en el metadato SRAM 0x32000 (8 B), no en la trama; divide el tensor en tramas de 128 B")
}

fn dtype_name(dt: DType) -> &'static str {
    match dt {
        DType::None => "none", DType::Fp8 => "fp8", DType::I8 => "i8",
        DType::I4 => "i4", DType::T2 => "t2", DType::Ci8 => "ci8", DType::Cfp16 => "cfp16",
    }
}

const NOTE_TEXT_MAX: usize = 64;
/// Metadato de origen/expresión recogido al verificar un fuente Othila 64.
/// Lo consume Hipatia LSP para hover y puede usarse como mapa de fuentes.
#[derive(Copy, Clone)]
pub struct OthHoverInfo {
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub cycles: u64,
    kind_len: u8,
    kind: [u8; NOTE_TEXT_MAX],
    ty_len: u8,
    ty: [u8; NOTE_TEXT_MAX],
}
pub const EMPTY_HOVER_INFO: OthHoverInfo = OthHoverInfo {
    line: 0, col: 0, end_line: 0, end_col: 0, cycles: 0,
    kind_len: 0, kind: [0u8; NOTE_TEXT_MAX],
    ty_len: 0, ty: [0u8; NOTE_TEXT_MAX],
};
impl OthHoverInfo {
    pub fn kind(&self) -> &str {
        core::str::from_utf8(&self.kind[..self.kind_len as usize]).unwrap_or("")
    }
    pub fn ty(&self) -> &str {
        core::str::from_utf8(&self.ty[..self.ty_len as usize]).unwrap_or("")
    }
}
fn copy_note_text<const N: usize>(dst: &mut [u8; N], src: &str) -> u8 {
    let b = src.as_bytes();
    let n = if b.len() > N { N } else { b.len() };
    dst[..n].copy_from_slice(&b[..n]);
    n as u8
}
fn type_desc<const N: usize>(ty: Type) -> ([u8; N], u8) {
    use core::fmt::Write as _;
    let mut b = FixedBuf::new();
    match ty {
        Type::Scalar(t) => { let _ = write!(b, "{}", t.name()); }
        Type::Tensor(dt) => { let _ = write!(b, "Tensor<{}>", dtype_name(dt)); }
        Type::Acc => { let _ = write!(b, "Acc"); }
        Type::Bool => { let _ = write!(b, "bool"); }
        Type::Void => { let _ = write!(b, "void"); }
        Type::Unknown => { let _ = write!(b, "desconocido"); }
    }
    let mut out = [0u8; N];
    let n = copy_note_text(&mut out, b.as_str()) as usize;
    (out, n as u8)
}

// -------------------------------------------------------------------------
// Tokens y lexer
// -------------------------------------------------------------------------

#[derive(Copy, Clone, PartialEq, Eq)]
enum Tk { Ident, Num, Str, Sym, Eof }

#[derive(Copy, Clone)]
struct Tok<'a> {
    kind: Tk,
    text: &'a str,
    line: u32,
    col: u32,
    end_line: u32,
    end_col: u32,
}

/// Tipo escalar real de Othila 64. Los anchos y signos se validan en
/// compilación para literales, constantes, `let` y asignaciones.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ScalarTy { I64, U64, I32, U32, I16, U16, I8, U8 }

impl ScalarTy {
    pub fn parse(name: &str) -> Option<ScalarTy> {
        Some(match name {
            "i64" | "Scalar" | "Page" | "Qubit" => ScalarTy::I64,
            "u64" | "usize" => ScalarTy::U64,
            "i32" => ScalarTy::I32,
            "u32" => ScalarTy::U32,
            "i16" => ScalarTy::I16,
            "u16" => ScalarTy::U16,
            "i8" | "i4" => ScalarTy::I8,
            "u8" => ScalarTy::U8,
            _ => return None,
        })
    }
    pub const fn name(self) -> &'static str {
        match self {
            ScalarTy::I64 => "i64", ScalarTy::U64 => "u64",
            ScalarTy::I32 => "i32", ScalarTy::U32 => "u32",
            ScalarTy::I16 => "i16", ScalarTy::U16 => "u16",
            ScalarTy::I8 => "i8", ScalarTy::U8 => "u8",
        }
    }
    pub const fn min(self) -> i64 {
        match self {
            ScalarTy::I64 => i64::MIN,
            ScalarTy::I32 => i32::MIN as i64,
            ScalarTy::I16 => i16::MIN as i64,
            ScalarTy::I8 => i8::MIN as i64,
            ScalarTy::U64 | ScalarTy::U32 | ScalarTy::U16 | ScalarTy::U8 => 0,
        }
    }
    pub const fn max(self) -> i64 {
        match self {
            ScalarTy::I64 => i64::MAX,
            ScalarTy::U64 => i64::MAX, // representación de literales Othila en i64
            ScalarTy::I32 => i32::MAX as i64,
            ScalarTy::U32 => u32::MAX as i64,
            ScalarTy::I16 => i16::MAX as i64,
            ScalarTy::U16 => u16::MAX as i64,
            ScalarTy::I8 => i8::MAX as i64,
            ScalarTy::U8 => u8::MAX as i64,
        }
    }
    pub fn contains(self, v: i64) -> bool { v >= self.min() && v <= self.max() }
    /// Conversión de cast explícito con truncado/wrapping a la anchura destino.
    pub fn cast_value(self, v: i64) -> i64 {
        match self {
            ScalarTy::I64 => v,
            ScalarTy::U64 => v as u64 as i64,
            ScalarTy::I32 => v as i32 as i64,
            ScalarTy::U32 => v as u32 as i64,
            ScalarTy::I16 => v as i16 as i64,
            ScalarTy::U16 => v as u16 as i64,
            ScalarTy::I8 => v as i8 as i64,
            ScalarTy::U8 => v as u8 as i64,
        }
    }
}

// -------------------------------------------------------------------------
// Tokens y lexer
// -------------------------------------------------------------------------

fn is_ident_start(b: u8) -> bool { b.is_ascii_alphabetic() || b == b'_' }
fn is_ident_cont(b: u8) -> bool { b.is_ascii_alphanumeric() || b == b'_' }

fn tokenize<'a>(src: &'a str, out: &mut [Tok<'a>]) -> Result<usize, Diagnostic> {
    let b = src.as_bytes();
    let mut i = 0usize;
    let mut line = 1u32;
    let mut col = 1u32;
    let mut n = 0usize;
    while i < b.len() {
        let c = b[i];
        if c == b' ' || c == b'\t' || c == b'\r' {
            i += 1; col += 1; continue;
        }
        if c == b'\n' {
            i += 1; line += 1; col = 1; continue;
        }
        // Comentarios Othila: // ... y /* ... */.
        if c == b'/' && i + 1 < b.len() && b[i + 1] == b'/' {
            while i < b.len() && b[i] != b'\n' { i += 1; col += 1; }
            continue;
        }
        if c == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            i += 2; col += 2;
            let mut closed = false;
            while i < b.len() {
                if b[i] == b'*' && i + 1 < b.len() && b[i + 1] == b'/' {
                    i += 2; col += 2; closed = true; break;
                }
                if b[i] == b'\n' { i += 1; line += 1; col = 1; }
                else { i += 1; col += 1; }
            }
            if !closed { return Err(oth_err(line, col, E_OTH_SYNTAX, "comentario de bloque sin cerrar")); }
            continue;
        }
        if n >= out.len() {
            return Err(oth_err(line, col, E_OTH_LIMIT, "demasiados tokens en el fuente Othila"));
        }
        let start = i;
        let start_col = col;
        let kind;
        if is_ident_start(c) {
            i += 1; col += 1;
            loop {
                while i < b.len() && is_ident_cont(b[i]) { i += 1; col += 1; }
                // Absorbe `::ident` en un único token de camino (geo::quad).
                if i + 2 < b.len() && b[i] == b':' && b[i + 1] == b':' && is_ident_start(b[i + 2]) {
                    i += 2; col += 2;
                    while i < b.len() && is_ident_cont(b[i]) { i += 1; col += 1; }
                } else { break; }
            }
            kind = Tk::Ident;
        } else if c.is_ascii_digit() {
            if c == b'0' && i + 1 < b.len() && (b[i + 1] == b'x' || b[i + 1] == b'X') {
                i += 2; col += 2;
                while i < b.len() && (b[i].is_ascii_hexdigit() || b[i] == b'_') { i += 1; col += 1; }
            } else if c == b'0' && i + 1 < b.len() && (b[i + 1] == b'b' || b[i + 1] == b'B') {
                i += 2; col += 2;
                while i < b.len() && (b[i] == b'0' || b[i] == b'1' || b[i] == b'_') { i += 1; col += 1; }
            } else {
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'_') { i += 1; col += 1; }
            }
            kind = Tk::Num;
        } else if c == b'"' {
            i += 1; col += 1;
            let inner = i;
            let mut closed = false;
            while i < b.len() {
                if b[i] == b'\\' && i + 1 < b.len() { i += 2; col += 2; continue; }
                if b[i] == b'"' { closed = true; break; }
                if b[i] == b'\n' { return Err(oth_err(line, col, E_OTH_SYNTAX, "cadena sin cerrar")); }
                i += 1; col += 1;
            }
            if !closed { return Err(oth_err(line, start_col, E_OTH_SYNTAX, "cadena sin cerrar")); }
            let text = &src[inner..i];
            i += 1; col += 1;
            out[n] = Tok { kind: Tk::Str, text, line, col: start_col,
                end_line: line, end_col: col };
            n += 1;
            continue;
        } else {
            // Símbolos de uno o dos caracteres.
            let two = i + 1 < b.len();
            let len = if two {
                let a = c; let d = b[i + 1];
                match (a, d) {
                    (b':', b':') | (b'.', b'.') | (b'-', b'>') | (b'=', b'>') |
                    (b'=', b'=') | (b'!', b'=') | (b'<', b'=') | (b'>', b'=') |
                    (b'&', b'&') | (b'|', b'|') => 2usize,
                    _ => 1usize,
                }
            } else { 1usize };
            if c != b':' && c != b'.' && c != b'-' && c != b'=' && c != b'!' &&
               c != b'<' && c != b'>' && c != b'&' && c != b'|' && c != b'@' &&
               c != b'+' && c != b'*' && c != b'/' && c != b'%' && c != b'#' &&
               c != b'[' && c != b']' && c != b'(' && c != b')' && c != b'{' &&
               c != b'}' && c != b',' && c != b';' {
                return Err(oth_err(line, col, E_OTH_SYNTAX, "carácter inválido en Othila 64"));
            }
            i += len; col += len as u32;
            kind = Tk::Sym;
        }
        out[n] = Tok { kind, text: &src[start..i], line, col: start_col,
            end_line: line, end_col: col };
        n += 1;
    }
    if n >= out.len() { return Err(oth_err(line, col, E_OTH_LIMIT, "demasiados tokens en el fuente Othila")); }
    out[n] = Tok { kind: Tk::Eof, text: "", line, col, end_line: line, end_col: col };
    Ok(n + 1)
}

fn parse_u64_text(s: &str) -> Option<u64> {
    let mut clean = [0u8; 32];
    let mut n = 0usize;
    for &b in s.as_bytes() {
        if b == b'_' { continue; }
        if n >= clean.len() { return None; }
        clean[n] = b; n += 1;
    }
    let t = core::str::from_utf8(&clean[..n]).ok()?;
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        u64::from_str_radix(h, 16).ok()
    } else if let Some(h) = t.strip_prefix("0b").or_else(|| t.strip_prefix("0B")) {
        u64::from_str_radix(h, 2).ok()
    } else {
        t.parse::<u64>().ok()
    }
}

// -------------------------------------------------------------------------
// AST de tamaño fijo
// -------------------------------------------------------------------------

#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Type {
    Scalar(ScalarTy), Tensor(DType), Acc, Bool, Void, Unknown,
}

impl Type {
    fn same_kind(self, other: Type) -> bool {
        match (self, other) {
            (Type::Scalar(a), Type::Scalar(b)) => a == b,
            (Type::Acc, Type::Acc) | (Type::Bool, Type::Bool) |
            (Type::Void, Type::Void) | (Type::Unknown, Type::Unknown) => true,
            (Type::Tensor(a), Type::Tensor(b)) => a == b,
            _ => false,
        }
    }
    fn display_scalar(self) -> &'static str {
        match self {
            Type::Scalar(t) => t.name(), Type::Bool => "bool", Type::Acc => "Acc",
            Type::Void => "void", Type::Unknown => "desconocido", Type::Tensor(_) => "Tensor",
        }
    }
}

#[derive(Copy, Clone)]
struct Param<'a> { name: &'a str, ty: Type }

#[derive(Copy, Clone)]
struct Func<'a> {
    name: &'a str,
    params: [Param<'a>; MAX_PARAMS],
    nparams: u8,
    ret: Type,
    body: u16,
    line: u32,
    col: u32,
    template: bool,
}

#[derive(Copy, Clone)]
struct StaticDecl<'a> {
    name: &'a str,
    ty: Type,
    region: &'a str,
    align: u32,
    init_start: u32,
    init_len: u32,
    line: u32,
    col: u32,
}

#[derive(Copy, Clone)]
struct ConstDecl<'a> {
    name: &'a str,
    expr: u16,
    ty: Type,
    has_ty: bool,
    line: u32,
    col: u32,
}

#[derive(Copy, Clone)]
struct Block { head: u16, tail: u16, len: u16 }

#[derive(Copy, Clone)]
enum ExprKind<'a> {
    Dummy,
    Int(i64),
    Bool(bool),
    Str(&'a str),
    Ident(&'a str),
    Unary(&'a str, u16),
    Binary(&'a str, u16, u16),
    Call(&'a str, [u16; MAX_ARGS], u8),
    MemberCall(&'a str, &'a str, [u16; 4], u8),
    Cast(u16, ScalarTy),
}

#[derive(Copy, Clone)]
struct Expr<'a> { kind: ExprKind<'a>, line: u32, col: u32 }

#[derive(Copy, Clone)]
enum StmtKind<'a> {
    Dummy,
    Let { name: &'a str, ty: Type, has_ty: bool, init: u16 },
    Expr(u16),
    TailExpr(u16),
    Assign { name: &'a str, value: u16 },
    Return(u16),
    If { cond: u16, then_b: u16, else_b: u16 },
    For { var: &'a str, start: u16, end: u16, body: u16 },
    Nested(u16),
}

#[derive(Copy, Clone)]
struct Stmt<'a> {
    kind: StmtKind<'a>,
    next: u16,
    line: u32,
    col: u32,
    end_line: u32,
    end_col: u32,
}

struct Ast<'a> {
    exprs: [Expr<'a>; MAX_EXPRS],
    expr_len: usize,
    stmts: [Stmt<'a>; MAX_STMTS],
    stmt_len: usize,
    blocks: [Block; MAX_BLOCKS],
    block_len: usize,
    funcs: [Func<'a>; MAX_FUNCS],
    func_len: usize,
    statics: [StaticDecl<'a>; MAX_STATICS],
    static_len: usize,
    consts: [ConstDecl<'a>; MAX_CONSTS],
    const_len: usize,
    init_vals: [i8; MAX_INIT_VALUES],
    init_len: usize,
    cluster: u8,
    cluster_set: bool,
    import_neural: bool,
    import_geo: bool,
    has_main_fn: bool,
    line_count: u32,
}

const DUMMY_EXPR: Expr<'static> = Expr { kind: ExprKind::Dummy, line: 0, col: 0 };
const DUMMY_STMT: Stmt<'static> = Stmt {
    kind: StmtKind::Dummy, next: NONE, line: 0, col: 0, end_line: 0, end_col: 0,
};
const DUMMY_BLOCK: Block = Block { head: NONE, tail: NONE, len: 0 };
const DUMMY_FUNC: Func<'static> = Func {
    name: "", params: [Param { name: "", ty: Type::Void }; MAX_PARAMS], nparams: 0,
    ret: Type::Void, body: NONE, line: 0, col: 0, template: false,
};
const DUMMY_STATIC: StaticDecl<'static> = StaticDecl {
    name: "", ty: Type::Void, region: "", align: 0, init_start: 0, init_len: 0, line: 0, col: 0,
};
const DUMMY_CONST: ConstDecl<'static> = ConstDecl {
    name: "", expr: NONE, ty: Type::Unknown, has_ty: false, line: 0, col: 0,
};

impl<'a> Ast<'a> {
    fn new() -> Self {
        Self {
            exprs: [DUMMY_EXPR; MAX_EXPRS], expr_len: 0,
            stmts: [DUMMY_STMT; MAX_STMTS], stmt_len: 0,
            blocks: [DUMMY_BLOCK; MAX_BLOCKS], block_len: 0,
            funcs: [DUMMY_FUNC; MAX_FUNCS], func_len: 0,
            statics: [DUMMY_STATIC; MAX_STATICS], static_len: 0,
            consts: [DUMMY_CONST; MAX_CONSTS], const_len: 0,
            init_vals: [0i8; MAX_INIT_VALUES], init_len: 0,
            cluster: 3, cluster_set: false, import_neural: false, import_geo: false,
            has_main_fn: false, line_count: 1,
        }
    }
    fn add_expr(&mut self, kind: ExprKind<'a>, line: u32, col: u32) -> Result<u16, Diagnostic> {
        if self.expr_len >= MAX_EXPRS {
            return Err(oth_err(line, col, E_OTH_LIMIT, "demasiadas expresiones en Othila 64"));
        }
        let id = self.expr_len as u16;
        self.exprs[self.expr_len] = Expr { kind, line, col };
        self.expr_len += 1;
        Ok(id)
    }
    fn add_stmt(&mut self, kind: StmtKind<'a>, line: u32, col: u32,
                end_line: u32, end_col: u32) -> Result<u16, Diagnostic> {
        if self.stmt_len >= MAX_STMTS {
            return Err(oth_err(line, col, E_OTH_LIMIT, "demasiadas sentencias en Othila 64"));
        }
        let id = self.stmt_len as u16;
        self.stmts[self.stmt_len] = Stmt {
            kind, next: NONE, line, col,
            end_line: if end_line < line { line } else { end_line },
            end_col,
        };
        self.stmt_len += 1;
        Ok(id)
    }
    fn add_block(&mut self, head: u16, tail: u16, len: u16, line: u32, col: u32) -> Result<u16, Diagnostic> {
        if self.block_len >= MAX_BLOCKS {
            return Err(oth_err(line, col, E_OTH_LIMIT, "demasiados bloques en Othila 64"));
        }
        let id = self.block_len as u16;
        self.blocks[self.block_len] = Block { head, tail, len };
        self.block_len += 1;
        Ok(id)
    }
    fn add_func(&mut self, mut f: Func<'a>) -> Result<(), Diagnostic> {
        if self.func_len >= MAX_FUNCS {
            return Err(oth_err(f.line, f.col, E_OTH_LIMIT, "demasiadas funciones en Othila 64"));
        }
        if f.name == "main" { self.has_main_fn = true; }
        f.body = f.body;
        self.funcs[self.func_len] = f;
        self.func_len += 1;
        Ok(())
    }
    fn add_static(&mut self, s: StaticDecl<'a>) -> Result<(), Diagnostic> {
        if self.static_len >= MAX_STATICS {
            return Err(oth_err(s.line, s.col, E_OTH_LIMIT, "demasiados tensores estáticos"));
        }
        self.statics[self.static_len] = s;
        self.static_len += 1;
        Ok(())
    }
    fn add_const(&mut self, c: ConstDecl<'a>) -> Result<(), Diagnostic> {
        if self.const_len >= MAX_CONSTS {
            return Err(oth_err(c.line, c.col, E_OTH_LIMIT, "demasiadas constantes"));
        }
        self.consts[self.const_len] = c;
        self.const_len += 1;
        Ok(())
    }
}

// -------------------------------------------------------------------------
// Parser descendente recursivo
// -------------------------------------------------------------------------

#[derive(Copy, Clone)]
struct Attr {
    region: Option<&'static str>,
    align: Option<u32>,
    template: bool,
}

impl Attr {
    const fn new() -> Self { Self { region: None, align: None, template: false } }
}

struct Parser<'a, 'b> {
    toks: &'b [Tok<'a>],
    pos: usize,
    ast: &'b mut Ast<'a>,
    line_count: u32,
    collect: bool,
    diags: Diagnostics,
    prev_end_line: u32,
    prev_end_col: u32,
}

impl<'a, 'b> Parser<'a, 'b> {
    fn new(toks: &'b [Tok<'a>], ast: &'b mut Ast<'a>, collect: bool) -> Self {
        Self {
            toks, pos: 0, ast, line_count: 1, collect,
            diags: Diagnostics::new(), prev_end_line: 1, prev_end_col: 1,
        }
    }
    fn prev_end(&self) -> (u32, u32) { (self.prev_end_line, self.prev_end_col) }
    fn cur(&self) -> &Tok<'a> { &self.toks[self.pos] }
    fn peek(&self, off: usize) -> &Tok<'a> {
        let p = self.pos + off;
        if p >= self.toks.len() { &self.toks[self.toks.len() - 1] } else { &self.toks[p] }
    }
    fn at_eof(&self) -> bool { self.cur().kind == Tk::Eof }
    fn at(&self, s: &str) -> bool { self.cur().text == s && self.cur().kind != Tk::Eof }
    fn at_kind(&self, k: Tk) -> bool { self.cur().kind == k }
    fn bump(&mut self) -> Tok<'a> {
        let t = self.toks[self.pos];
        if t.kind != Tk::Eof {
            self.prev_end_line = t.end_line;
            self.prev_end_col = t.end_col;
        }
        if self.pos + 1 < self.toks.len() { self.pos += 1; }
        t
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.at(s) { self.bump(); true } else { false }
    }
    fn cur_tok_err(&self, code: u16, msg: &str) -> Diagnostic {
        let t = self.cur();
        oth_err_range(t.line, t.col, t.end_line, t.end_col, code, msg)
    }
    fn expect(&mut self, s: &str, msg: &'static str) -> Result<Tok<'a>, Diagnostic> {
        if self.at(s) { Ok(self.bump()) }
        else { Err(self.cur_tok_err(E_OTH_SYNTAX, msg)) }
    }
    fn expect_ident(&mut self, msg: &'static str) -> Result<Tok<'a>, Diagnostic> {
        if self.cur().kind == Tk::Ident { Ok(self.bump()) }
        else { Err(self.cur_tok_err(E_OTH_SYNTAX, msg)) }
    }
    fn num_token(&self, t: &Tok<'a>) -> Option<i64> {
        if t.kind != Tk::Num { return None; }
        let v = parse_u64_text(t.text)?;
        if v > i64::MAX as u64 { None } else { Some(v as i64) }
    }
    fn signed_int(&mut self) -> Result<i64, Diagnostic> {
        let line = self.cur().line; let col = self.cur().col;
        let neg = self.eat("-");
        let t = self.cur();
        let v = self.num_token(t).ok_or_else(|| oth_err(line, col, E_OTH_SYNTAX, "se esperaba literal entero"))?;
        self.bump();
        Ok(if neg { -v } else { v })
    }

    fn parse_type(&mut self) -> Result<Type, Diagnostic> {
        let start = *self.cur();
        let line = start.line; let col = start.col;
        let name = self.expect_ident("se esperaba un tipo Othila")?.text;
        if name == "Tensor" {
            self.expect("<", "Tensor exige <dtype>")?;
            let dt_tok = self.expect_ident("se esperaba dtype del tensor")?;
            let dt = match dt_tok.text {
                "fp8" => DType::Fp8, "i8" => DType::I8, "i4" => DType::I4,
                "t2" => DType::T2, "ci8" => DType::Ci8, "cfp16" => DType::Cfp16,
                _ => return Err(oth_err_range(dt_tok.line, dt_tok.col, dt_tok.end_line,
                    dt_tok.end_col, E_OTH_TYPE, "dtype de Tensor inválido")),
            };
            // Forma física soportada: exactamente 64x64. Se aceptan 0 o 2
            // dimensiones explícitas; cualquier otra forma es E2004.
            let mut dims: [i64; 2] = [64, 64];
            let mut ndims = 0usize;
            while !self.at(">") && !self.at_eof() {
                if self.eat(",") {
                    if ndims >= 2 {
                        return Err(self.cur_tok_err(E_OTH_SRAM_OVERFLOW,
                            "Tensor<dtype, M, N> admite como máximo 2 dimensiones"));
                    }
                    let v = self.signed_int().map_err(|_| self.cur_tok_err(
                        E_OTH_SRAM_OVERFLOW, "dimensión de Tensor debe ser entero"))?;
                    dims[ndims] = v; ndims += 1;
                } else {
                    return Err(self.cur_tok_err(E_OTH_SRAM_OVERFLOW,
                        "sintaxis de forma: Tensor<dtype, 64, 64>"));
                }
            }
            let close = self.expect(">", "Tensor<...> sin cerrar")?;
            if ndims != 0 && (ndims != 2 || dims[0] != 64 || dims[1] != 64) {
                return Err(oth_err_range(line, col, close.end_line, close.end_col,
                    E_OTH_SRAM_OVERFLOW,
                    "Tensor<dtype, M, N> exige forma física 64x64 del arreglo sistólico")
                    .with_help("la única forma soportada por el hardware es Tensor<dtype, 64, 64> (64x64)"));
            }
            return Ok(Type::Tensor(dt));
        }
        let t = self.prev_end();
        let _ = t;
        if let Some(st) = ScalarTy::parse(name) { return Ok(Type::Scalar(st)); }
        match name {
            "Acc" => Ok(Type::Acc),
            "bool" => Ok(Type::Bool),
            "void" => Ok(Type::Void),
            _ => Err(oth_err_range(line, col, start.end_line, start.end_col,
                E_OTH_TYPE, "tipo Othila desconocido")
                .with_help("tipos válidos: i8..i64, u8..u64, usize, Scalar, bool, Acc, Tensor<dtype, 64, 64>")),
        }
    }

    fn parse_attributes(&mut self, pending: &mut Attr) -> Result<(), Diagnostic> {
        let hash_line = self.cur().line; let hash_col = self.cur().col;
        self.bump(); // '#'
        let _inner = self.eat("!");
        self.expect("[", "atributo Othila exige [" )?;
        let start = self.pos;
        let mut depth = 1i32;
        while !self.at_eof() {
            if self.at("[") { depth += 1; self.bump(); }
            else if self.at("]") {
                depth -= 1;
                if depth == 0 { break; }
                self.bump();
            } else { self.bump(); }
        }
        let end = self.pos;
        self.expect("]", "atributo Othila sin cerrar")?;
        // Algunos atributos de item llevan ';' opcional.
        let _ = self.eat(";");
        if start >= end { return Ok(()); }
        // Interpreta los atributos conocidos.
        let mut i = start;
        while i < end {
            let name = self.toks[i].text;
            if name == "cluster" {
                if i + 2 < end && self.toks[i + 1].text == "(" {
                    let nt = &self.toks[i + 2];
                    let v = self.num_token(nt).ok_or_else(|| oth_err(hash_line, hash_col, E_OTH_SYNTAX, "cluster exige literal 0..3"))?;
                    if v < 0 || v > 3 { return Err(oth_err(hash_line, hash_col, E_OTH_SYNTAX, "cluster fuera de rango (0..3)")); }
                    self.ast.cluster = v as u8; self.ast.cluster_set = true;
                } else {
                    return Err(oth_err(hash_line, hash_col, E_OTH_SYNTAX, "sintaxis: #![cluster(N)]"));
                }
            } else if name == "sram" {
                let mut j = i + 1;
                if j < end && self.toks[j].text == "(" { j += 1; }
                if j < end && self.toks[j].kind == Tk::Ident {
                    let reg = self.toks[j].text;
                    pending.region = Some(if reg == "RO_WEIGHTS" { "RO_WEIGHTS" } else if reg == "RO_TOPOLOGY" { "RO_TOPOLOGY" } else { "SCRATCH" });
                }
                while j < end {
                    if self.toks[j].text == "align" {
                        let mut k = j + 1;
                        if k < end && self.toks[k].text == "=" { k += 1; }
                        if k < end {
                            if let Some(v) = self.num_token(&self.toks[k]) {
                                if v <= 0 || v > 65536 || (v & (v - 1)) != 0 {
                                    return Err(oth_err(hash_line, hash_col, E_OTH_SYNTAX, "align debe ser potencia de 2"));
                                }
                                pending.align = Some(v as u32);
                            }
                        }
                    }
                    j += 1;
                }
            } else if name == "template" || name == "inline" {
                pending.template = true;
            }
            i += 1;
        }
        Ok(())
    }

    fn parse_use(&mut self) -> Result<(), Diagnostic> {
        self.bump(); // use
        let mut saw_prelude = false;
        let mut saw_specific = false;
        while !self.at_eof() && !self.at(";") {
            let t = self.bump();
            if t.text == "prelude" || t.text.starts_with("prelude::") { saw_prelude = true; }
            if t.text.contains("neural_blocks") || t.text == "neural_blocks" {
                self.ast.import_neural = true; saw_specific = true;
            }
            if t.text.contains("geo_quantum") || t.text == "geo_quantum" {
                self.ast.import_geo = true; saw_specific = true;
            }
            if t.text == "*" && saw_prelude && !saw_specific {
                self.ast.import_neural = true;
                self.ast.import_geo = true;
            }
        }
        self.expect(";", "use exige ';'")?;
        Ok(())
    }

    fn parse_const(&mut self) -> Result<(), Diagnostic> {
        let line = self.cur().line; let col = self.cur().col;
        self.bump(); // const
        let name = self.expect_ident("const exige nombre")?.text;
        let mut ty = Type::Unknown; let mut has_ty = false;
        if self.eat(":") { ty = self.parse_type()?; has_ty = true; }
        self.expect("=", "const exige '='")?;
        let expr = self.parse_expr()?;
        self.expect(";", "const exige ';'")?;
        self.ast.add_const(ConstDecl { name, expr, ty, has_ty, line, col })
    }

    fn parse_static(&mut self, attr: Attr) -> Result<(), Diagnostic> {
        let line = self.cur().line; let col = self.cur().col;
        self.bump(); // static
        let name = self.expect_ident("static exige nombre")?.text;
        self.expect(":", "static exige ':' y tipo Tensor")?;
        let ty = self.parse_type()?;
        let (e_bytes, e_count) = match ty {
            Type::Tensor(dt) => (dt.tile_bytes(), 4096u32),
            _ => return Err(oth_err(line, col, E_OTH_TYPE, "static Othila debe ser Tensor<...>")),
        };
        let mut init_start = 0u32;
        let mut init_len = 0u32;
        if self.eat("=") {
            if !matches!(ty, Type::Tensor(DType::I4)) {
                return Err(oth_err(line, col, E_OTH_UNSUPPORTED, "inicializador estático soportado para Tensor<i4>"));
            }
            if self.ast.init_len >= MAX_INIT_VALUES {
                return Err(oth_err(line, col, E_OTH_LIMIT, "pool de inicializadores agotado"));
            }
            init_start = self.ast.init_len as u32;
            if self.at("[") {
                self.bump();
                if self.at("]") {
                    self.bump();
                } else {
                    let first = self.signed_int()?;
                    if self.eat(";") {
                        let count = self.signed_int()?;
                        if count < 0 || count as u32 > e_count {
                            return Err(oth_err(line, col, E_OTH_TYPE, "longitud de inicializador inválida"));
                        }
                        self.expect("]", "inicializador sin ']'")?;
                        let mut k = 0i64;
                        while k < count { self.push_init(first, line, col)?; k += 1; }
                    } else {
                        self.push_init(first, line, col)?;
                        while self.eat(",") {
                            if self.at("]") { break; }
                            let v = self.signed_int()?;
                            self.push_init(v, line, col)?;
                            if self.ast.init_len - init_start as usize > 4096 {
                                return Err(oth_err(line, col, E_OTH_TYPE, "demasiados elementos en inicializador"));
                            }
                        }
                        self.expect("]", "inicializador sin ']'")?;
                    }
                }
            } else if self.at("fill") {
                self.bump();
                self.expect("(", "fill exige '('")?;
                let v = self.signed_int()?;
                self.expect(")", "fill exige ')'")?;
                let mut k = 0u32;
                while k < e_count { self.push_init(v, line, col)?; k += 1; }
            } else {
                return Err(oth_err(line, col, E_OTH_SYNTAX, "inicializador estático debe ser [..] o fill(n)"));
            }
            init_len = self.ast.init_len as u32 - init_start;
            if init_len == 0 && e_bytes == 0 { init_start = 0; }
        }
        self.expect(";", "static exige ';'")?;
        let s = StaticDecl {
            name, ty, region: attr.region.unwrap_or("SCRATCH"), align: attr.align.unwrap_or(0),
            init_start, init_len, line, col,
        };
        self.ast.add_static(s)
    }

    fn push_init(&mut self, v: i64, line: u32, col: u32) -> Result<(), Diagnostic> {
        if v < -8 || v > 7 {
            return Err(oth_err(line, col, E_OTH_TYPE, "valor i4 fuera de rango [-8, 7]"));
        }
        if self.ast.init_len >= MAX_INIT_VALUES {
            return Err(oth_err(line, col, E_OTH_LIMIT, "pool de inicializadores agotado"));
        }
        self.ast.init_vals[self.ast.init_len] = v as i8;
        self.ast.init_len += 1;
        Ok(())
    }

    fn parse_fn(&mut self, attr: Attr) -> Result<(), Diagnostic> {
        let line = self.cur().line; let col = self.cur().col;
        self.bump(); // fn
        let name = self.expect_ident("fn exige nombre")?.text;
        self.expect("(", "fn exige '('")?;
        let mut params = [Param { name: "", ty: Type::Void }; MAX_PARAMS];
        let mut nparams = 0usize;
        while !self.at(")") {
            let pline = self.cur().line; let pcol = self.cur().col;
            if self.eat("mut") {}
            let pname = self.expect_ident("se esperaba nombre de parámetro")?.text;
            self.expect(":", "parámetro exige ':' y tipo")?;
            let pty = self.parse_type()?;
            if nparams >= MAX_PARAMS {
                return Err(oth_err(pline, pcol, E_OTH_LIMIT, "demasiados parámetros (máx 8)"));
            }
            params[nparams] = Param { name: pname, ty: pty };
            nparams += 1;
            if !self.eat(",") { break; }
        }
        self.expect(")", "fn exige ')'")?;
        let mut ret = Type::Void;
        if self.eat("->") { ret = self.parse_type()?; }
        let body = self.parse_block()?;
        self.ast.add_func(Func { name, params, nparams: nparams as u8, ret, body, line, col, template: attr.template })
    }

    fn recover_stmt(&mut self) {
        let mut depth = 0i32;
        while !self.at_eof() {
            if self.at("{") { depth += 1; self.bump(); continue; }
            if self.at("}") {
                if depth <= 0 { return; }
                depth -= 1; self.bump(); continue;
            }
            if self.at(";") && depth <= 0 { self.bump(); return; }
            self.bump();
        }
    }

    fn parse_block(&mut self) -> Result<u16, Diagnostic> {
        let line = self.cur().line; let col = self.cur().col;
        self.expect("{", "se esperaba '{'")?;
        let mut head = NONE; let mut tail = NONE; let mut len = 0u16;
        while !self.at("}") && !self.at_eof() {
            let before = self.pos;
            match self.parse_stmt_into(&mut head, &mut tail, &mut len, true) {
                Ok(()) => {}
                Err(d) if self.collect => {
                    self.diags.push(d);
                    self.recover_stmt();
                    if self.pos == before && !self.at_eof() && !self.at("}") {
                        self.bump();
                    }
                }
                Err(d) => return Err(d),
            }
        }
        self.expect("}", "bloque sin '}'")?;
        self.ast.add_block(head, tail, len, line, col)
    }

    fn append_stmt(&mut self, head: &mut u16, tail: &mut u16, len: &mut u16, kind: StmtKind<'a>, line: u32, col: u32) -> Result<(), Diagnostic> {
        let (end_line, end_col) = self.prev_end();
        let sid = self.ast.add_stmt(kind, line, col, end_line, end_col)?;
        if *head == NONE { *head = sid; } else { self.ast.stmts[*tail as usize].next = sid; }
        *tail = sid; *len += 1;
        if *len > 512 { return Err(oth_err(line, col, E_OTH_LIMIT, "bloque demasiado largo")); }
        Ok(())
    }

    fn parse_stmt(&mut self) -> Result<u16, Diagnostic> {
        let mut head = NONE; let mut tail = NONE; let mut len = 0u16;
        self.parse_stmt_into(&mut head, &mut tail, &mut len, false)?;
        if len == 0 { return Err(oth_err(self.cur().line, self.cur().col, E_OTH_SYNTAX, "sentencia vacía")); }
        Ok(head)
    }

    fn parse_stmt_into(&mut self, head: &mut u16, tail: &mut u16, len: &mut u16, in_block: bool) -> Result<(), Diagnostic> {
        let line = self.cur().line; let col = self.cur().col;
        if self.at("let") {
            self.bump();
            let _ = self.eat("mut");
            let name = self.expect_ident("let exige nombre")?.text;
            let mut ty = Type::Unknown; let mut has_ty = false;
            if self.eat(":") { ty = self.parse_type()?; has_ty = true; }
            self.expect("=", "let exige '='")?;
            let init = self.parse_expr()?;
            self.expect(";", "let exige ';'")?;
            return self.append_stmt(head, tail, len, StmtKind::Let { name, ty, has_ty, init }, line, col);
        }
        if self.at("return") {
            self.bump();
            let e = if self.at(";") {
                self.ast.add_expr(ExprKind::Ident(""), line, col)?
            } else { self.parse_expr()? };
            self.expect(";", "return exige ';'")?;
            return self.append_stmt(head, tail, len, StmtKind::Return(e), line, col);
        }
        if self.at("if") {
            let kind = self.parse_if_kind()?;
            return self.append_stmt(head, tail, len, kind, line, col);
        }
        if self.at("when") {
            self.bump();
            let base = self.expect_ident("when exige 'decision.exceeds(..)'")?.text;
            self.expect(".", "when exige .exceeds")?;
            let method = self.expect_ident("when exige .exceeds")?.text;
            if method != "exceeds" { return Err(oth_err(line, col, E_OTH_SYNTAX, "when sólo soporta .exceeds(umbral)")); }
            self.expect("(", "exceeds exige '('")?;
            let thr = self.parse_expr()?;
            self.expect(")", "exceeds exige ')'")?;
            let body = self.parse_block()?;
            let mut args = [NONE; 4]; args[0] = thr;
            let cond = self.ast.add_expr(ExprKind::MemberCall(base, "exceeds", args, 1), line, col)?;
            return self.append_stmt(head, tail, len, StmtKind::If { cond, then_b: body, else_b: NONE }, line, col);
        }
        if self.at("for") {
            self.bump();
            let var = self.expect_ident("for exige variable")?.text;
            self.expect("in", "for exige 'in'")?;
            let start = self.parse_expr()?;
            self.expect("..", "for exige rango a..b")?;
            let end = self.parse_expr()?;
            let body = self.parse_block()?;
            return self.append_stmt(head, tail, len, StmtKind::For { var, start, end, body }, line, col);
        }
        if self.at("{") {
            let b = self.parse_block()?;
            return self.append_stmt(head, tail, len, StmtKind::Nested(b), line, col);
        }
        // Asignación simple `x = expr;` o expresión / tail expression.
        let e = self.parse_expr()?;
        if self.at("=") {
            self.bump();
            let name = match self.ast.exprs[e as usize].kind {
                ExprKind::Ident(n) => n,
                _ => return Err(oth_err(line, col, E_OTH_SYNTAX, "asignación exige identificador a la izquierda")),
            };
            let value = self.parse_expr()?;
            self.expect(";", "asignación exige ';'")?;
            return self.append_stmt(head, tail, len, StmtKind::Assign { name, value }, line, col);
        }
        if self.eat(";") {
            return self.append_stmt(head, tail, len, StmtKind::Expr(e), line, col);
        }
        if in_block && self.at("}") {
            return self.append_stmt(head, tail, len, StmtKind::TailExpr(e), line, col);
        }
        Err(oth_err(self.cur().line, self.cur().col, E_OTH_SYNTAX, "se esperaba ';' o '}'"))
    }

    fn parse_if_kind(&mut self) -> Result<StmtKind<'a>, Diagnostic> {
        self.expect("if", "se esperaba if")?;
        let cond = self.parse_expr()?;
        let then_b = self.parse_block()?;
        let mut else_b = NONE;
        if self.at("else") {
            self.bump();
            if self.at("if") {
                let nline = self.cur().line; let ncol = self.cur().col;
                let inner = self.parse_if_kind()?;
                let (el, ec) = self.prev_end();
                let sid = self.ast.add_stmt(inner, nline, ncol, el, ec)?;
                else_b = self.ast.add_block(sid, sid, 1, nline, ncol)?;
            } else {
                else_b = self.parse_block()?;
            }
        }
        Ok(StmtKind::If { cond, then_b, else_b })
    }

    // ---- Expresiones -----------------------------------------------------
    fn parse_expr(&mut self) -> Result<u16, Diagnostic> { self.parse_or() }

    fn parse_or(&mut self) -> Result<u16, Diagnostic> {
        let mut lhs = self.parse_and()?;
        while self.at("||") {
            let t = self.bump();
            let rhs = self.parse_and()?;
            lhs = self.ast.add_expr(ExprKind::Binary(t.text, lhs, rhs), t.line, t.col)?;
        }
        Ok(lhs)
    }
    fn parse_and(&mut self) -> Result<u16, Diagnostic> {
        let mut lhs = self.parse_cmp()?;
        while self.at("&&") {
            let t = self.bump();
            let rhs = self.parse_cmp()?;
            lhs = self.ast.add_expr(ExprKind::Binary(t.text, lhs, rhs), t.line, t.col)?;
        }
        Ok(lhs)
    }
    fn parse_cmp(&mut self) -> Result<u16, Diagnostic> {
        let mut lhs = self.parse_add()?;
        while self.at("==") || self.at("!=") || self.at("<") || self.at("<=") || self.at(">") || self.at(">=") {
            let t = self.bump();
            let rhs = self.parse_add()?;
            lhs = self.ast.add_expr(ExprKind::Binary(t.text, lhs, rhs), t.line, t.col)?;
        }
        Ok(lhs)
    }
    fn parse_add(&mut self) -> Result<u16, Diagnostic> {
        let mut lhs = self.parse_mul()?;
        while self.at("+") || self.at("-") {
            let t = self.bump();
            let rhs = self.parse_mul()?;
            lhs = self.ast.add_expr(ExprKind::Binary(t.text, lhs, rhs), t.line, t.col)?;
        }
        Ok(lhs)
    }
    fn parse_mul(&mut self) -> Result<u16, Diagnostic> {
        let mut lhs = self.parse_cast()?;
        while self.at("*") || self.at("/") || self.at("%") || self.at("@") {
            let t = self.bump();
            let rhs = self.parse_cast()?;
            lhs = self.ast.add_expr(ExprKind::Binary(t.text, lhs, rhs), t.line, t.col)?;
        }
        Ok(lhs)
    }
    fn parse_unary(&mut self) -> Result<u16, Diagnostic> {
        if self.at("-") || self.at("!") {
            let t = self.bump();
            let rhs = self.parse_unary()?;
            return self.ast.add_expr(ExprKind::Unary(t.text, rhs), t.line, t.col);
        }
        self.parse_postfix()
    }
    fn parse_cast(&mut self) -> Result<u16, Diagnostic> {
        let mut e = self.parse_unary()?;
        while self.at("as") {
            let t = self.bump();
            let ty = self.expect_ident("cast 'as' exige un tipo escalar (u8, i16, u32, ...)")?;
            let st = ScalarTy::parse(ty.text).ok_or_else(||
                oth_err_range(ty.line, ty.col, ty.end_line, ty.end_col, E_OTH_TYPE,
                    "destino de cast inválido: se esperaba tipo escalar (i8..i64, u8..u64)")
                    .with_help("ejemplos válidos: expr as u8, expr as i32, expr as i64"))?;
            e = self.ast.add_expr(ExprKind::Cast(e, st), t.line, t.col)?;
        }
        Ok(e)
    }
    fn parse_postfix(&mut self) -> Result<u16, Diagnostic> {
        let base = self.parse_primary()?;
        if self.at(".") {
            let t = self.bump();
            let method = self.expect_ident("se esperaba método tras '.'")?.text;
            let base_name = match self.ast.exprs[base as usize].kind {
                ExprKind::Ident(n) => n,
                _ => return Err(oth_err(t.line, t.col, E_OTH_SYNTAX, "método Othila exige identificador")),
            };
            let mut args = [NONE; 4]; let mut nargs = 0u8;
            if self.eat("(") {
                if !self.at(")") {
                    loop {
                        if nargs as usize >= 4 { return Err(oth_err(t.line, t.col, E_OTH_LIMIT, "demasiados argumentos")); }
                        let a = self.parse_expr()?;
                        args[nargs as usize] = a; nargs += 1;
                        if !self.eat(",") { break; }
                    }
                }
                self.expect(")", "llamada sin ')'")?;
            }
            let line = self.ast.exprs[base as usize].line;
            let col = self.ast.exprs[base as usize].col;
            return self.ast.add_expr(ExprKind::MemberCall(base_name, method, args, nargs), line, col);
        }
        Ok(base)
    }
    fn parse_primary(&mut self) -> Result<u16, Diagnostic> {
        let t = self.cur();
        let line = t.line; let col = t.col;
        if t.kind == Tk::Num {
            let v = self.num_token(t).ok_or_else(|| oth_err(line, col, E_OTH_SYNTAX, "literal entero inválido"))?;
            self.bump();
            return self.ast.add_expr(ExprKind::Int(v), line, col);
        }
        if t.kind == Tk::Str {
            let s = t.text; self.bump();
            return self.ast.add_expr(ExprKind::Str(s), line, col);
        }
        if self.at("true") || self.at("false") {
            let v = self.at("true"); self.bump();
            return self.ast.add_expr(ExprKind::Bool(v), line, col);
        }
        if self.at("(") {
            self.bump();
            let e = self.parse_expr()?;
            self.expect(")", "expresión sin ')'")?;
            return Ok(e);
        }
        if t.kind == Tk::Ident {
            let name = t.text; self.bump();
            if self.eat("(") {
                let mut args = [NONE; MAX_ARGS]; let mut nargs = 0u8;
                if !self.at(")") {
                    loop {
                        if nargs as usize >= MAX_ARGS { return Err(oth_err(line, col, E_OTH_LIMIT, "demasiados argumentos")); }
                        let a = self.parse_expr()?;
                        args[nargs as usize] = a; nargs += 1;
                        if !self.eat(",") { break; }
                    }
                }
                self.expect(")", "llamada sin ')'")?;
                return self.ast.add_expr(ExprKind::Call(name, args, nargs), line, col);
            }
            return self.ast.add_expr(ExprKind::Ident(name), line, col);
        }
        Err(oth_err(line, col, E_OTH_SYNTAX, "expresión Othila inválida"))
    }
}

fn recover_top_filter(toks: &[Tok<'_>], mut pos: usize) -> usize {
    let mut depth = 0i32;
    while pos < toks.len() && toks[pos].kind != Tk::Eof {
        let t = toks[pos].text;
        if t == "{" { depth += 1; pos += 1; continue; }
        if t == "}" {
            if depth > 0 {
                depth -= 1; pos += 1;
                if depth == 0 { return pos; }
                continue;
            }
            return pos;
        }
        if t == ";" && depth == 0 { return pos + 1; }
        pos += 1;
    }
    pos
}

/// Parsea un fuente Othila 64 y, si se solicita, añade los preludes importados.
/// En modo `collect` recupera a nivel de sentencia (`;`) y de elemento
/// superior para acumular varios diagnósticos en `diags`.
fn parse_source<'a>(src: &'a str, ast: &mut Ast<'a>, allow_statements: bool, prelude: bool,
                    diags: &mut Diagnostics, collect: bool) -> Result<(), Diagnostic> {
    let mut toks = [Tok {
        kind: Tk::Eof, text: "", line: 1, col: 1, end_line: 1, end_col: 1,
    }; MAX_TOKENS];
    let n = match tokenize(src, &mut toks) {
        Ok(n) => n,
        Err(d) => {
            if collect { diags.push(d); return Ok(()); }
            return Err(d);
        }
    };
    let mut p = Parser::new(&toks[..n], ast, collect);
    let mut pending = Attr::new();
    let mut implicit_head = NONE; let mut implicit_tail = NONE; let mut implicit_len = 0u16;
    let mut implicit_line = 0u32; let mut implicit_col = 0u32;
    while !p.at_eof() {
        let before = p.pos;
        let res: Result<(), Diagnostic> = (|| {
            if p.at("#") { return p.parse_attributes(&mut pending); }
            if p.at("use") { p.parse_use()?; pending = Attr::new(); return Ok(()); }
            if p.at("const") { p.parse_const()?; pending = Attr::new(); return Ok(()); }
            if p.at("pub") { p.bump(); return Ok(()); }
            if p.at("template") { p.bump(); pending.template = true; return Ok(()); }
            if p.at("static") {
                let a = pending; pending = Attr::new();
                return p.parse_static(a);
            }
            if p.at("fn") {
                let a = pending; pending = Attr::new();
                return p.parse_fn(a);
            }
            if allow_statements && !prelude {
                if implicit_head == NONE {
                    implicit_line = p.cur().line; implicit_col = p.cur().col;
                }
                p.parse_stmt_into(&mut implicit_head, &mut implicit_tail, &mut implicit_len, true)?;
                return Ok(());
            }
            let t = p.cur();
            Err(oth_err_range(t.line, t.col, t.end_line, t.end_col,
                E_OTH_SYNTAX, "elemento Othila inesperado en nivel superior"))
        })();
        if let Err(d) = res {
            if !collect { return Err(d); }
            p.diags.push(d);
            let next = recover_top_filter(&toks[..n], p.pos);
            if next > p.pos { p.pos = if next >= n { n - 1 } else { next }; }
            else if !p.at_eof() { p.bump(); }
            if p.pos == before && !p.at_eof() { p.bump(); }
            pending = Attr::new();
        }
    }
    let pd = p.diags;
    if implicit_head != NONE && !ast.has_main_fn {
        let body = ast.add_block(implicit_head, implicit_tail, implicit_len, implicit_line, implicit_col)?;
        ast.add_func(Func {
            name: "main", params: [Param { name: "", ty: Type::Void }; MAX_PARAMS], nparams: 0,
            ret: Type::Void, body, line: implicit_line, col: implicit_col, template: false,
        })?;
    }
    for i in 0..pd.len { diags.push(pd.items[i]); }
    if pd.has_errors() && !collect {
        return Err(pd.first_error().unwrap());
    }
    Ok(())
}

pub const PRELUDE_NEURAL: &str = include_str!("../../../prelude/neural_blocks.oth");
pub const PRELUDE_GEO_QUANTUM: &str = include_str!("../../../prelude/geo_quantum.oth");

// =========================================================================
// Emisión .hisa, asignación de recursos y descenso semántico
// =========================================================================

const OTH_SCRATCH_BASE: u32 = 0x0004_0000;
const OTH_TELEM_BUF: u32 = 0x0002_8000;
const OTH_NOC_BUF: u32 = 0x0003_0000;
const OTH_COPY_BUF: u32 = 0x0003_8000;
const OTH_MAX_WEIGHT_BYTES: u32 = 65536;
const MAX_BINDS: usize = 96;

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Region { RoWeights, RoTopology, Scratch }

#[derive(Copy, Clone)]
struct StaticInfo {
    addr: u32,
    dtype: DType,
    size: u32,
    weight_off: u32,
    in_weight: bool,
    init_start: u32,
    init_len: u32,
}

#[derive(Copy, Clone, Default)]
struct Marks { r: u16, t: u8, a: u8 }

#[derive(Copy, Clone)]
enum BindVal { R(u8), T(u8, DType), Acc(u8) }

#[derive(Copy, Clone)]
struct Bind<'a> {
    name: &'a str,
    val: BindVal,
    scalar_ty: Option<ScalarTy>,
    /// Valor plegable en compilación mientras no se asigne a la variable.
    const_val: Option<i64>,
}

#[derive(Copy, Clone)]
enum Dest { R(u8), T(u8, DType), Acc(u8) }

#[derive(Copy, Clone)]
enum Val {
    Imm(i64), BoolLit(bool), R(u8), T(u8, DType), StaticT(u16), Acc(u8), Void,
}

#[derive(Copy, Clone)]
struct RetCtx { label: u32, target: Option<Dest> }

struct Out<'a> {
    buf: &'a mut [u8],
    len: usize,
    sink: bool,
}
impl<'a> Out<'a> {
    fn new(buf: &'a mut [u8]) -> Self { Self { buf, len: 0, sink: false } }
    fn sink() -> Self { Self { buf: &mut [], len: 0, sink: true } }
    fn line(&mut self, args: core::fmt::Arguments) -> Result<(), core::fmt::Error> {
        use core::fmt::Write as _;
        self.write_fmt(args)?;
        self.write_char('\n')
    }
}
impl<'a> core::fmt::Write for Out<'a> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        if self.sink {
            self.len += s.len();
            return Ok(());
        }
        if self.len + s.len() > self.buf.len() { return Err(core::fmt::Error); }
        self.buf[self.len..self.len + s.len()].copy_from_slice(s.as_bytes());
        self.len += s.len();
        Ok(())
    }
}

macro_rules! wln {
    ($c:expr, $($arg:tt)*) => {{
        if $c.out.line(format_args!($($arg)*)).is_err() {
            return Err(oth_err(0, 0, E_OTH_LIMIT, "buffer .hisa insuficiente"));
        }
    }};
}

macro_rules! ins {
    ($c:expr, $cyc:expr, $($arg:tt)*) => {{
        wln!($c, $($arg)*);
        $c.note_ins($cyc);
    }};
}

fn align_up_u32(v: u32, align: u32) -> u32 {
    let a = if align < 256 { 256 } else { align };
    if a == 0 { return v; }
    (v + (a - 1)) & !(a - 1)
}

fn act_suffix(a: u8) -> &'static str {
    match a { 1 => ".relu", 2 => ".silu", 3 => ".gelu", _ => "" }
}
fn act_code_name(a: u8) -> Option<Act> {
    match a { 1 => Some(Act::RELU), 2 => Some(Act::SILU), 3 => Some(Act::GELU), _ => None }
}
fn norm_suffix(n: u8) -> &'static str {
    match n { 1 => ".rms", 2 => ".ln", _ => "" }
}

fn ci_eq(a: &str, b: &str) -> bool { a.eq_ignore_ascii_case(b) }

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct HisaReport {
    pub hisa_bytes: u32,
    pub cluster: u8,
    pub instructions: u32,
    pub sram_used: u32,
    pub weight_bytes: u32,
    pub scratch_bytes: u32,
    pub fusions: u32,
    pub barriers: u32,
    pub est_cycles: u64,
    pub qpu_ns: u32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CompileReport {
    pub hisa: HisaReport,
    pub image_words: u32,
    pub image_bytes: u32,
    pub weight_bytes: u32,
    pub entry_pc: u64,
    pub saved_cycles: u64,
}

struct Compiler<'s, 'b, 'o> {
    ast: &'b Ast<'s>,
    profile: QProfile,
    out: Out<'o>,
    statics: [StaticInfo; MAX_STATICS],
    static_len: usize,
    weight_len: u32,
    scratch_len: u32,
    binds: [Bind<'s>; MAX_BINDS],
    nbind: usize,
    r_used: u16,
    t_used: u8,
    a_used: u8,
    label_n: u32,
    instr_n: u32,
    fusion_n: u32,
    barrier_n: u32,
    est_cycles: u64,
    qpu_ns: u32,
    qpu_open: bool,
    qpu_topo_done: bool,
    noc_pending: bool,
    mem_dirty: bool,
    prev_tload: bool,
    prev_tload_dst: u8,
    call_depth: u8,
    ret: RetCtx,
    last_tensor: Option<u8>,
    diags: Diagnostics,
    collect: bool,
    notes: [OthHoverInfo; MAX_NOTES],
    note_len: usize,
    last_stmt_ty: [u8; NOTE_TEXT_MAX],
    last_stmt_ty_len: u8,
}

struct Checkpoint {
    out_len: usize,
    r_used: u16,
    t_used: u8,
    a_used: u8,
    label_n: u32,
    instr_n: u32,
    fusion_n: u32,
    barrier_n: u32,
    est_cycles: u64,
    qpu_ns: u32,
    qpu_open: bool,
    qpu_topo_done: bool,
    noc_pending: bool,
    mem_dirty: bool,
    prev_tload: bool,
    prev_tload_dst: u8,
    nbind: usize,
    call_depth: u8,
    ret: RetCtx,
    last_tensor: Option<u8>,
}

impl<'s, 'b, 'o> Compiler<'s, 'b, 'o> {
    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            out_len: self.out.len, r_used: self.r_used, t_used: self.t_used, a_used: self.a_used,
            label_n: self.label_n, instr_n: self.instr_n, fusion_n: self.fusion_n,
            barrier_n: self.barrier_n, est_cycles: self.est_cycles, qpu_ns: self.qpu_ns,
            qpu_open: self.qpu_open, qpu_topo_done: self.qpu_topo_done,
            noc_pending: self.noc_pending, mem_dirty: self.mem_dirty,
            prev_tload: self.prev_tload, prev_tload_dst: self.prev_tload_dst,
            nbind: self.nbind, call_depth: self.call_depth, ret: self.ret,
            last_tensor: self.last_tensor,
        }
    }
    fn restore_checkpoint(&mut self, cp: Checkpoint) {
        self.out.len = cp.out_len;
        self.r_used = cp.r_used; self.t_used = cp.t_used; self.a_used = cp.a_used;
        self.label_n = cp.label_n; self.instr_n = cp.instr_n; self.fusion_n = cp.fusion_n;
        self.barrier_n = cp.barrier_n; self.est_cycles = cp.est_cycles; self.qpu_ns = cp.qpu_ns;
        self.qpu_open = cp.qpu_open; self.qpu_topo_done = cp.qpu_topo_done;
        self.noc_pending = cp.noc_pending; self.mem_dirty = cp.mem_dirty;
        self.prev_tload = cp.prev_tload; self.prev_tload_dst = cp.prev_tload_dst;
        self.nbind = cp.nbind; self.call_depth = cp.call_depth; self.ret = cp.ret;
        self.last_tensor = cp.last_tensor;
    }
    fn new(ast: &'b Ast<'s>, profile: QProfile, out: Out<'o>, collect: bool) -> Self {
        let si = StaticInfo { addr: 0, dtype: DType::None, size: 0, weight_off: 0,
            in_weight: false, init_start: 0, init_len: 0 };
        let bd = Bind { name: "", val: BindVal::R(0), scalar_ty: None, const_val: None };
        Self {
            ast, profile, out,
            statics: [si; MAX_STATICS], static_len: 0,
            weight_len: 0, scratch_len: 0,
            binds: [bd; MAX_BINDS], nbind: 0,
            r_used: 0, t_used: 0, a_used: 0,
            label_n: 0, instr_n: 0, fusion_n: 0, barrier_n: 0,
            est_cycles: 0, qpu_ns: 0,
            qpu_open: false, qpu_topo_done: false, noc_pending: false,
            mem_dirty: false, prev_tload: false, prev_tload_dst: 0xFF,
            call_depth: 0,
            ret: RetCtx { label: 0, target: None },
            last_tensor: None,
            diags: Diagnostics::new(),
            collect,
            notes: [EMPTY_HOVER_INFO; MAX_NOTES],
            note_len: 0,
            last_stmt_ty: [0u8; NOTE_TEXT_MAX],
            last_stmt_ty_len: 0,
        }
    }

    fn note_ins(&mut self, cycles: u64) {
        self.instr_n += 1;
        self.est_cycles += cycles;
        self.prev_tload = false;
    }
    fn emit_tload(&mut self, dtype: DType, dst_t: u8, addr: u32) -> Result<(), Diagnostic> {
        let cy = if self.prev_tload && self.prev_tload_dst != dst_t { 1 } else { 16 };
        wln!(self, "tload{} T{}, [SP7, #0x{:X}]", dtype.suffix(), dst_t, addr);
        self.instr_n += 1;
        self.est_cycles += cy;
        self.prev_tload = true;
        self.prev_tload_dst = dst_t;
        Ok(())
    }
    fn emit_label(&mut self, id: u32) -> Result<(), Diagnostic> {
        wln!(self, "L{}:", id);
        self.prev_tload = false;
        Ok(())
    }
    fn new_label(&mut self) -> u32 { let l = self.label_n; self.label_n += 1; l }

    fn marks(&self) -> Marks { Marks { r: self.r_used, t: self.t_used, a: self.a_used } }
    fn restore(&mut self, m: Marks) { self.r_used = m.r; self.t_used = m.t; self.a_used = m.a; }
    fn restore_keep_new(&mut self, m: Marks, new: Option<Dest>) {
        self.restore(m);
        if let Some(d) = new {
            match d {
                Dest::R(r) => self.r_used |= 1u16 << r,
                Dest::T(t, _) => self.t_used |= 1u8 << t,
                Dest::Acc(a) => self.a_used |= 1u8 << a,
            }
        }
    }
    fn alloc_r(&mut self, line: u32, col: u32) -> Result<u8, Diagnostic> {
        for r in 0..16u8 {
            if self.r_used & (1u16 << r) == 0 { self.r_used |= 1u16 << r; return Ok(r); }
        }
        Err(oth_err(line, col, E_OTH_LIMIT, "registros escalares R0..R15 agotados"))
    }
    fn alloc_t(&mut self, line: u32, col: u32) -> Result<u8, Diagnostic> {
        for t in 0..8u8 {
            if self.t_used & (1u8 << t) == 0 { self.t_used |= 1u8 << t; return Ok(t); }
        }
        Err(oth_err(line, col, E_OTH_LIMIT, "registros tensoriales T0..T7 agotados"))
    }
    fn alloc_acc(&mut self, line: u32, col: u32) -> Result<u8, Diagnostic> {
        for a in 0..4u8 {
            if self.a_used & (1u8 << a) == 0 { self.a_used |= 1u8 << a; return Ok(a); }
        }
        Err(oth_err(line, col, E_OTH_LIMIT, "acumuladores ACC0..ACC3 agotados"))
    }
    fn release_r(&mut self, r: u8) { self.r_used &= !(1u16 << r); }
    fn release_t(&mut self, t: u8) { self.t_used &= !(1u8 << t); }

    fn bind(&mut self, name: &'s str, val: BindVal, line: u32, col: u32) -> Result<(), Diagnostic> {
        self.bind_typed(name, val, None, line, col)
    }
    fn bind_typed(&mut self, name: &'s str, val: BindVal, scalar_ty: Option<ScalarTy>,
                  line: u32, col: u32) -> Result<(), Diagnostic> {
        if self.nbind >= MAX_BINDS {
            return Err(oth_err(line, col, E_OTH_LIMIT, "demasiadas variables en ámbito"));
        }
        self.binds[self.nbind] = Bind { name, val, scalar_ty, const_val: None };
        self.nbind += 1;
        Ok(())
    }
    fn name_assigned_anywhere(&self, name: &str) -> bool {
        for i in 0..self.ast.stmt_len {
            if let StmtKind::Assign { name: n, .. } = self.ast.stmts[i].kind {
                if n == name { return true; }
            }
        }
        false
    }
    fn bind_const_typed(&mut self, name: &'s str, val: BindVal, scalar_ty: Option<ScalarTy>,
                        cval: i64, line: u32, col: u32) -> Result<(), Diagnostic> {
        self.bind_typed(name, val, scalar_ty, line, col)?;
        if !self.name_assigned_anywhere(name) {
            self.binds[self.nbind - 1].const_val = Some(cval);
        }
        Ok(())
    }
    fn find_bind_idx(&self, name: &str) -> Option<usize> {
        let mut i = self.nbind;
        while i > 0 {
            i -= 1;
            if self.binds[i].name == name { return Some(i); }
        }
        None
    }
    fn bind_const_val(&self, name: &str) -> Option<i64> {
        self.find_bind_idx(name).and_then(|i| self.binds[i].const_val)
    }
    fn invalidate_bind_const(&mut self, name: &str) {
        if let Some(i) = self.find_bind_idx(name) { self.binds[i].const_val = None; }
    }
    fn find_bind(&self, name: &str) -> Option<BindVal> {
        let mut i = self.nbind;
        while i > 0 {
            i -= 1;
            if self.binds[i].name == name { return Some(self.binds[i].val); }
        }
        None
    }
    fn find_bind_scalar_ty(&self, name: &str) -> Option<ScalarTy> {
        let mut i = self.nbind;
        while i > 0 {
            i -= 1;
            if self.binds[i].name == name { return self.binds[i].scalar_ty; }
        }
        None
    }
    fn find_static(&self, name: &str) -> Option<usize> {
        for i in 0..self.ast.static_len {
            if self.ast.statics[i].name == name { return Some(i); }
        }
        None
    }
    fn find_func(&self, name: &str) -> Option<usize> {
        for i in 0..self.ast.func_len {
            if self.ast.funcs[i].name == name { return Some(i); }
        }
        None
    }
    fn find_const(&self, name: &str) -> Option<usize> {
        for i in 0..self.ast.const_len {
            if self.ast.consts[i].name == name { return Some(i); }
        }
        None
    }

    // ---- Evaluación constante -------------------------------------------
    fn eval_const_expr(&self, eid: u16, depth: u8) -> Result<i64, Diagnostic> {
        self.eval_const_inner(eid, depth, false)
    }
    /// Evaluación constante que además propaga `let` inmutables con valor
    /// conocido; se usa sólo para plegar casts explícitos `expr as Tipo`.
    fn eval_cast_const(&self, eid: u16, depth: u8) -> Result<i64, Diagnostic> {
        self.eval_const_inner(eid, depth, true)
    }
    fn eval_const_inner(&self, eid: u16, depth: u8, allow_bind: bool) -> Result<i64, Diagnostic> {
        if depth > 48 { return Err(oth_err(0, 0, E_OTH_LIMIT, "expresión constante demasiado profunda")); }
        let e = self.ast.exprs[eid as usize];
        match e.kind {
            ExprKind::Int(v) => Ok(v),
            ExprKind::Bool(b) => Ok(if b { 1 } else { 0 }),
            ExprKind::Ident(name) => {
                if self.find_bind(name).is_some() {
                    if allow_bind {
                        if let Some(cv) = self.bind_const_val(name) { return Ok(cv); }
                    }
                    return Err(oth_err(e.line, e.col, E_OTH_TYPE, "variable no constante"));
                }
                if let Some(ci) = self.find_const(name) {
                    self.eval_const_inner(self.ast.consts[ci].expr, depth + 1, allow_bind)
                } else {
                    Err(oth_err(e.line, e.col, E_OTH_TYPE, "se esperaba constante Othila"))
                }
            }
            ExprKind::Unary(op, a) => {
                let v = self.eval_const_inner(a, depth + 1, allow_bind)?;
                if op == "-" { Ok(v.wrapping_neg()) }
                else if op == "!" { Ok(if v == 0 { 1 } else { 0 }) }
                else { Err(oth_err(e.line, e.col, E_OTH_UNSUPPORTED, "operador unario constante no soportado")) }
            }
            ExprKind::Binary(op, a, b) => {
                let x = self.eval_const_inner(a, depth + 1, allow_bind)?;
                let y = self.eval_const_inner(b, depth + 1, allow_bind)?;
                Ok(match op {
                    "+" => x.wrapping_add(y), "-" => x.wrapping_sub(y),
                    "*" => x.wrapping_mul(y),
                    "/" => if y == 0 { return Err(oth_err(e.line, e.col, E_OTH_TYPE, "división por cero")); } else { x / y },
                    "%" => if y == 0 { return Err(oth_err(e.line, e.col, E_OTH_TYPE, "módulo por cero")); } else { x % y },
                    "==" => (x == y) as i64, "!=" => (x != y) as i64,
                    "<" => (x < y) as i64, "<=" => (x <= y) as i64,
                    ">" => (x > y) as i64, ">=" => (x >= y) as i64,
                    "&&" => ((x != 0) && (y != 0)) as i64,
                    "||" => ((x != 0) || (y != 0)) as i64,
                    _ => return Err(oth_err(e.line, e.col, E_OTH_UNSUPPORTED, "operación constante no soportada")),
                })
            }
            ExprKind::Cast(inner, ty) => {
                let v = self.eval_const_inner(inner, depth + 1, allow_bind)?;
                Ok(ty.cast_value(v))
            }
            _ => Err(oth_err(e.line, e.col, E_OTH_TYPE, "expresión no constante")),
        }
    }
    fn try_const(&self, eid: u16) -> Option<i64> { self.eval_const_expr(eid, 0).ok() }

    /// Valida que un valor constante quepa en el tipo escalar declarado.
    fn check_scalar_range(&self, v: i64, ty: ScalarTy, line: u32, col: u32) -> Result<(), Diagnostic> {
        if ty.contains(v) { return Ok(()); }
        Err(scalar_range_diagnostic(v, ty, line, col))
    }

    // ---- Asignación SRAM ------------------------------------------------
    fn allocate_statics(&mut self) -> Result<(), Diagnostic> {
        self.static_len = self.ast.static_len;
        for i in 0..self.ast.static_len {
            let sd = self.ast.statics[i];
            let dtype = match sd.ty { Type::Tensor(dt) => dt, _ => {
                return Err(oth_err(sd.line, sd.col, E_OTH_TYPE, "static debe ser Tensor<...>"));
            }};
            let size = dtype.tile_bytes() as u32;
            let region = if sd.region == "RO_WEIGHTS" { Region::RoWeights }
                else if sd.region == "RO_TOPOLOGY" { Region::RoTopology }
                else { Region::Scratch };
            for j in 0..i {
                if self.ast.statics[j].name == sd.name {
                    return Err(oth_err(sd.line, sd.col, E_OTH_TYPE, "símbolo estático duplicado"));
                }
            }
            let initialized = sd.init_len > 0;
            let in_weight = matches!(region, Region::RoWeights | Region::RoTopology) || initialized;
            let align = if sd.align < 256 { 256 } else { sd.align };
            let (addr, weight_off) = if in_weight {
                let off = align_up_u32(self.weight_len, align);
                if off.saturating_add(size) > OTH_MAX_WEIGHT_BYTES {
                    return Err(oth_err(sd.line, sd.col, E_OTH_SRAM_OVERFLOW,
                        "desbordamiento de SRAM en sección de pesos Othila"));
                }
                let a = OTH_DATA_BASE + off;
                self.weight_len = off + size;
                (a, off)
            } else {
                let off = align_up_u32(self.scratch_len, align);
                let a = OTH_SCRATCH_BASE.saturating_add(off);
                if a.saturating_add(size) > OTH_CODE_BASE || a.saturating_add(size) > OTH_SRAM_SIZE {
                    return Err(oth_err(sd.line, sd.col, E_OTH_SRAM_OVERFLOW,
                        "desbordamiento de SRAM de 2 MiB en asignación estática"));
                }
                self.scratch_len = off + size;
                (a, 0)
            };
            self.statics[i] = StaticInfo {
                addr, dtype, size, weight_off, in_weight,
                init_start: sd.init_start, init_len: sd.init_len,
            };
        }
        // Comprobación global de colisión entre regiones fijas y ventana de código.
        let weight_end = OTH_DATA_BASE.saturating_add(self.weight_len);
        let scratch_end = OTH_SCRATCH_BASE.saturating_add(self.scratch_len);
        let code_end = OTH_CODE_BASE.saturating_add(OTH_CODE_RESERVE);
        if weight_end > OTH_SCRATCH_BASE || scratch_end > OTH_CODE_BASE || code_end > OTH_SRAM_SIZE {
            return Err(oth_err(0, 0, E_OTH_SRAM_OVERFLOW,
                "colisión o desbordamiento de regiones SRAM Othila"));
        }
        Ok(())
    }

    fn static_init_nibble(&self, si: usize, elem: usize) -> u8 {
        let info = self.statics[si];
        if elem < info.init_len as usize {
            let idx = info.init_start as usize + elem;
            let v = self.ast.init_vals[idx] as i8 as u8;
            v & 0x0F
        } else { 0 }
    }

    fn emit_weight_section(&mut self) -> Result<(), Diagnostic> {
        if self.weight_len == 0 { return Ok(()); }
        wln!(self, "; Sección de datos/RO_WEIGHTS asignada por Hipatia 64 ({} bytes)", self.weight_len);
        wln!(self, ".org 0x{:08X}", OTH_DATA_BASE);
        let rows = (self.weight_len + 31) / 32;
        let mut hex = [b'0'; 64];
        for row in 0..rows {
            let off = row * 32;
            let mut found: Option<usize> = None;
            for si in 0..self.static_len {
                let info = self.statics[si];
                if info.in_weight && off >= info.weight_off && off + 32 <= info.weight_off + info.size {
                    found = Some(si);
                    break;
                }
            }
            for k in 0..32usize {
                let mut b = 0u8;
                if let Some(si) = found {
                    let info = self.statics[si];
                    let local_byte = (off - info.weight_off) as usize + k;
                    let e0 = local_byte * 2;
                    let e1 = e0 + 1;
                    if info.dtype == DType::I4 {
                        b = self.static_init_nibble(si, e0) | (self.static_init_nibble(si, e1) << 4);
                    } else {
                        b = 0;
                    }
                }
                hex[2 * k] = HEX_DIGITS[(b >> 4) as usize];
                hex[2 * k + 1] = HEX_DIGITS[(b & 0x0F) as usize];
            }
            let row_s = core::str::from_utf8(&hex).unwrap_or("0000000000000000000000000000000000000000000000000000000000000000");
            wln!(self, ".i4row 0x{}", row_s);
        }
        Ok(())
    }

    // ---- Helpers de valores/registros -----------------------------------
    fn load_imm(&mut self, r: u8, v: i64, line: u32, col: u32) -> Result<(), Diagnostic> {
        if v >= 0 && v <= 0x1FFF_FFFF {
            ins!(self, 1, "mov R{}, #{}", r, v);
        } else if v < 0 && v >= -0x1FFF_FFFF {
            ins!(self, 1, "mov R{}, #0", r);
            ins!(self, 1, "sub R{}, R{}, #{}", r, r, -v);
        } else {
            return Err(oth_err(line, col, E_OTH_LIMIT, "inmediato escalar fuera de 29 bits"));
        }
        Ok(())
    }
    fn ensure_r(&mut self, v: Val, line: u32, col: u32) -> Result<u8, Diagnostic> {
        match v {
            Val::R(r) => Ok(r),
            Val::Imm(x) => { let r = self.alloc_r(line, col)?; self.load_imm(r, x, line, col)?; Ok(r) }
            Val::BoolLit(b) => { let r = self.alloc_r(line, col)?; self.load_imm(r, if b { 1 } else { 0 }, line, col)?; Ok(r) }
            _ => Err(oth_err(line, col, E_OTH_TYPE, "se esperaba valor escalar")),
        }
    }
    fn ensure_tensor(&mut self, v: Val, line: u32, col: u32) -> Result<(u8, DType), Diagnostic> {
        match v {
            Val::T(r, dt) => Ok((r, dt)),
            Val::StaticT(idx) => {
                let info = self.statics[idx as usize];
                let r = self.alloc_t(line, col)?;
                self.maybe_mem_barrier()?;
                self.emit_tload(info.dtype, r, info.addr)?;
                Ok((r, info.dtype))
            }
            _ => Err(oth_err(line, col, E_OTH_TYPE, "se esperaba un tensor Othila")),
        }
    }
    fn maybe_mem_barrier(&mut self) -> Result<(), Diagnostic> {
        if self.mem_dirty {
            ins!(self, 4, "sync.mem");
            self.barrier_n += 1;
            self.mem_dirty = false;
        }
        Ok(())
    }
    fn copy_tensor(&mut self, src: u8, dst: u8, dt: DType, line: u32, col: u32) -> Result<(), Diagnostic> {
        if src == dst { return Ok(()); }
        if dt == DType::None {
            return Err(oth_err(line, col, E_OTH_TYPE, "copia tensorial sin dtype"));
        }
        ins!(self, 16, "tstore{} [SP7, #0x{:X}], T{}", dt.suffix(), OTH_COPY_BUF, src);
        self.mem_dirty = true;
        self.maybe_mem_barrier()?;
        self.emit_tload(dt, dst, OTH_COPY_BUF)?;
        Ok(())
    }
    fn dest_t(&mut self, target: Option<Dest>, rdt: DType, line: u32, col: u32)
        -> Result<(u8, DType, Option<Dest>), Diagnostic>
    {
        match target {
            Some(Dest::T(r, dt)) => Ok((r, if dt == DType::None { rdt } else { dt }, None)),
            Some(_) => Err(oth_err(line, col, E_OTH_TYPE, "se esperaba destino tensorial")),
            None => { let r = self.alloc_t(line, col)?; Ok((r, rdt, Some(Dest::T(r, rdt)))) }
        }
    }
    fn dest_r(&mut self, target: Option<Dest>, line: u32, col: u32)
        -> Result<(u8, Option<Dest>), Diagnostic>
    {
        match target {
            Some(Dest::R(r)) => Ok((r, None)),
            Some(_) => Err(oth_err(line, col, E_OTH_TYPE, "se esperaba destino escalar")),
            None => { let r = self.alloc_r(line, col)?; Ok((r, Some(Dest::R(r)))) }
        }
    }
    fn dest_acc(&mut self, target: Option<Dest>, line: u32, col: u32)
        -> Result<(u8, Option<Dest>), Diagnostic>
    {
        match target {
            Some(Dest::Acc(a)) => Ok((a, None)),
            Some(_) => Err(oth_err(line, col, E_OTH_TYPE, "se esperaba destino ACC")),
            None => { let a = self.alloc_acc(line, col)?; Ok((a, Some(Dest::Acc(a)))) }
        }
    }

    // ---- Entrada y bloques ----------------------------------------------
    fn compile_entry(&mut self) -> Result<(), Diagnostic> {
        self.validate_consts()?;
        self.allocate_statics()?;
        wln!(self, "; Othila 64 -> Othila ISA (.hisa) generado por Hipatia 64");
        wln!(self, "; perfil={} cluster={}", self.profile.name(), self.ast.cluster);
        wln!(self, "; SP7 se mantiene en 0 como base de direcciones globales SRAM");
        self.emit_weight_section()?;
        wln!(self, ".org 0x{:08X}", OTH_CODE_BASE);
        wln!(self, "_start:");
        let mi = self.find_func("main").ok_or_else(|| oth_err(1, 1, E_OTH_SYNTAX, "falta fn main() en Othila 64"))?;
        let mf = self.ast.funcs[mi];
        if mf.nparams != 0 {
            return Err(oth_err(mf.line, mf.col, E_OTH_TYPE, "main no admite parámetros"));
        }
        let end_label = self.new_label();
        let saved_ret = self.ret;
        self.ret = RetCtx { label: end_label, target: None };
        self.lower_block(mf.body)?;
        self.emit_label(end_label)?;
        if self.noc_pending {
            ins!(self, 16, "sync.noc");
            self.barrier_n += 1;
            self.noc_pending = false;
        }
        if self.qpu_open {
            self.emit_qpu_sync(0, 0)?;
        }
        ins!(self, 1, "halt");
        self.ret = saved_ret;
        Ok(())
    }

    fn val_type_desc(&self, v: Val, _init: u16, name: Option<&str>) -> Type {
        match v {
            Val::Imm(_) => Type::Scalar(ScalarTy::I64),
            Val::BoolLit(_) => Type::Bool,
            Val::R(_) => {
                let ty = name.and_then(|n| self.find_bind_scalar_ty(n)).unwrap_or(ScalarTy::I64);
                Type::Scalar(ty)
            }
            Val::T(_, dt) => Type::Tensor(dt),
            Val::StaticT(idx) => Type::Tensor(self.statics[idx as usize].dtype),
            Val::Acc(_) => Type::Acc,
            Val::Void => Type::Void,
        }
    }
    fn set_stmt_type(&mut self, ty: Type) {
        let (buf, len) = type_desc::<NOTE_TEXT_MAX>(ty);
        self.last_stmt_ty = buf;
        self.last_stmt_ty_len = len;
    }
    fn record_stmt_note(&mut self, st: Stmt<'s>, cycles: u64) {
        if self.note_len >= MAX_NOTES { return; }
        use core::fmt::Write as _;
        let mut kb = FixedBuf::new();
        match st.kind {
            StmtKind::Let { name, .. } => { let _ = write!(kb, "let {}", name); }
            StmtKind::Assign { name, .. } => { let _ = write!(kb, "asignacion {}", name); }
            StmtKind::Expr(_) | StmtKind::TailExpr(_) => { let _ = write!(kb, "expresion"); }
            StmtKind::Return(_) => { let _ = write!(kb, "return"); }
            StmtKind::If { .. } => { let _ = write!(kb, "if"); }
            StmtKind::For { var, .. } => { let _ = write!(kb, "for {}", var); }
            StmtKind::Nested(_) => { let _ = write!(kb, "bloque"); }
            StmtKind::Dummy => { let _ = write!(kb, "stmt"); }
        }
        let mut n = EMPTY_HOVER_INFO;
        n.line = st.line; n.col = st.col; n.end_line = st.end_line; n.end_col = st.end_col;
        n.cycles = cycles;
        n.kind_len = copy_note_text(&mut n.kind, kb.as_str());
        n.ty[..self.last_stmt_ty_len as usize]
            .copy_from_slice(&self.last_stmt_ty[..self.last_stmt_ty_len as usize]);
        n.ty_len = self.last_stmt_ty_len;
        self.notes[self.note_len] = n;
        self.note_len += 1;
    }

    fn validate_consts(&mut self) -> Result<(), Diagnostic> {
        for i in 0..self.ast.const_len {
            let c = self.ast.consts[i];
            if !c.has_ty { continue; }
            let err = match c.ty {
                Type::Scalar(st) => match self.eval_const_expr(c.expr, 0) {
                    Err(_) => Some(oth_err(c.line, c.col, E_OTH_TYPE,
                        "constante tipada exige una expresión constante evaluable")),
                    Ok(v) if !st.contains(v) => Some(scalar_range_diagnostic(v, st, c.line, c.col)),
                    Ok(_) => None,
                },
                Type::Bool => match self.eval_const_expr(c.expr, 0) {
                    Err(e) => Some(e),
                    Ok(v) if v != 0 && v != 1 => Some(oth_err(c.line, c.col, E_OTH_TYPE,
                        "constante bool debe ser 0, 1, true o false")),
                    Ok(_) => None,
                },
                Type::Unknown => None,
                _ => Some(oth_err(c.line, c.col, E_OTH_TYPE,
                    "const Othila sólo admite tipos escalares o bool")),
            };
            if let Some(d) = err {
                if self.collect { self.diags.push(d); }
                else { return Err(d); }
            }
        }
        Ok(())
    }

    fn emit_stmt_comment(&mut self, st: Stmt<'s>) -> Result<(), Diagnostic> {
        let l = st.line; let c = st.col; let el = st.end_line; let ec = st.end_col;
        match st.kind {
            StmtKind::Let { name, .. } => wln!(self, ";@oth {}:{}-{}:{} let {}", l, c, el, ec, name),
            StmtKind::Assign { name, .. } => wln!(self, ";@oth {}:{}-{}:{} asignacion {}", l, c, el, ec, name),
            StmtKind::Expr(e) | StmtKind::TailExpr(e) => {
                let ex = self.ast.exprs[e as usize];
                let label: &str = match ex.kind {
                    ExprKind::Call(n, _, _) => n,
                    ExprKind::MemberCall(b, m, _, _) => {
                        let _ = m; b
                    }
                    ExprKind::Binary(op, _, _) => op,
                    _ => "expr",
                };
                wln!(self, ";@oth {}:{}-{}:{} {}", l, c, el, ec, label)
            }
            StmtKind::Return(_) => wln!(self, ";@oth {}:{}-{}:{} return", l, c, el, ec),
            StmtKind::If { .. } => wln!(self, ";@oth {}:{}-{}:{} if", l, c, el, ec),
            StmtKind::For { var, .. } => wln!(self, ";@oth {}:{}-{}:{} for {}", l, c, el, ec, var),
            StmtKind::Nested(_) => wln!(self, ";@oth {}:{}-{}:{} bloque", l, c, el, ec),
            StmtKind::Dummy => wln!(self, ";@oth {}:{}-{}:{} stmt", l, c, el, ec),
        }
        Ok(())
    }

    fn lower_block(&mut self, bid: u16) -> Result<(), Diagnostic> {
        let marks = self.marks();
        let bind_mark = self.nbind;
        let block = self.ast.blocks[bid as usize];
        let mut sid = block.head;
        let mut guard = 0u32;
        while sid != NONE && guard < 1024 {
            guard += 1;
            let next = self.ast.stmts[sid as usize].next;
            let st = self.ast.stmts[sid as usize];
            let cp = self.checkpoint();
            let cyc0 = self.est_cycles;
            let diag0 = self.diags.len;
            match self.lower_stmt(sid) {
                Ok(()) => {
                    for j in diag0..self.diags.len {
                        self.diags.items[j] = self.diags.items[j].with_end(st.end_line, st.end_col);
                    }
                    let cyc = self.est_cycles.saturating_sub(cyc0);
                    self.record_stmt_note(st, cyc);
                }
                Err(mut d) => {
                    d = d.with_end(st.end_line, st.end_col);
                    if self.collect {
                        self.diags.push(d);
                        self.restore_checkpoint(cp);
                    } else {
                        return Err(d);
                    }
                }
            }
            if next != NONE { self.sweep_dead(next, bind_mark); }
            sid = next;
        }
        self.nbind = bind_mark;
        self.restore(marks);
        Ok(())
    }

    fn lower_stmt(&mut self, sid: u16) -> Result<(), Diagnostic> {
        let st = self.ast.stmts[sid as usize];
        let line = st.line; let col = st.col;
        self.emit_stmt_comment(st)?;
        match st.kind {
            StmtKind::Dummy => { self.set_stmt_type(Type::Void); Ok(()) }
            StmtKind::Let { name, ty, has_ty, init } => {
                if has_ty {
                    if let Type::Scalar(sty) = ty {
                        if let Ok(v) = self.eval_cast_const(init, 0) {
                            self.check_scalar_range(v, sty, line, col)?;
                        }
                    }
                }
                let v = self.lower_expr(init, None)?;
                let note_ty = if has_ty { ty } else {
                    match self.ast.exprs[init as usize].kind {
                        ExprKind::Ident(n) => self.val_type_desc(v, init, Some(n)),
                        ExprKind::Cast(_, st) => Type::Scalar(st),
                        _ => self.val_type_desc(v, init, Some(name)),
                    }
                };
                self.bind_let(name, ty, has_ty, v, init, line, col)?;
                self.set_stmt_type(note_ty);
                Ok(())
            }
            StmtKind::Expr(e) => {
                let marks = self.marks();
                let bind_mark = self.nbind;
                let v = self.lower_expr(e, None)?;
                let ty = self.val_type_desc(v, e, None);
                self.nbind = bind_mark;
                self.restore(marks);
                self.set_stmt_type(ty);
                Ok(())
            }
            StmtKind::TailExpr(e) => {
                let target = self.ret.target;
                let v = self.lower_expr(e, target)?;
                let ty = self.val_type_desc(v, e, None);
                self.set_stmt_type(ty);
                Ok(())
            }
            StmtKind::Assign { name, value } => {
                let bv = self.find_bind(name).ok_or_else(|| oth_err(line, col, E_OTH_TYPE, "variable no declarada en asignación")
                    .with_help("declara la variable con `let` antes de asignarla"))?;
                if let Some(sty) = self.find_bind_scalar_ty(name) {
                    if let Ok(v) = self.eval_cast_const(value, 0) {
                        self.check_scalar_range(v, sty, line, col)?;
                    }
                }
                let note_ty = match bv {
                    BindVal::R(_) => Type::Scalar(self.find_bind_scalar_ty(name).unwrap_or(ScalarTy::I64)),
                    BindVal::T(_, dt) => Type::Tensor(dt),
                    BindVal::Acc(_) => Type::Acc,
                };
                let dest = match bv {
                    BindVal::R(r) => Some(Dest::R(r)),
                    BindVal::T(t, dt) => Some(Dest::T(t, dt)),
                    BindVal::Acc(a) => Some(Dest::Acc(a)),
                };
                let marks = self.marks();
                let bind_mark = self.nbind;
                let _ = self.lower_expr(value, dest)?;
                self.nbind = bind_mark;
                self.restore(marks);
                self.invalidate_bind_const(name);
                self.set_stmt_type(note_ty);
                Ok(())
            }
            StmtKind::Return(e) => {
                let target = self.ret.target;
                let mut note_ty = Type::Void;
                if target.is_some() {
                    let v = self.lower_expr(e, target)?;
                    note_ty = self.val_type_desc(v, e, None);
                } else {
                    // return; sin expresión: e es Ident("")
                    let ex = self.ast.exprs[e as usize];
                    if !matches!(ex.kind, ExprKind::Ident("")) {
                        let marks = self.marks();
                        let v = self.lower_expr(e, None)?;
                        note_ty = self.val_type_desc(v, e, None);
                        self.restore(marks);
                    }
                }
                let lbl = self.ret.label;
                ins!(self, 1, "jmp L{}", lbl);
                self.set_stmt_type(note_ty);
                Ok(())
            }
            StmtKind::If { cond, then_b, else_b } => {
                let else_lbl = self.new_label();
                let end_lbl = self.new_label();
                self.lower_cond_jump_false(cond, else_lbl)?;
                self.lower_block(then_b)?;
                if else_b != NONE {
                    ins!(self, 1, "jmp L{}", end_lbl);
                    self.emit_label(else_lbl)?;
                    self.lower_block(else_b)?;
                    self.emit_label(end_lbl)?;
                } else {
                    self.emit_label(else_lbl)?;
                    let _ = end_lbl;
                }
                self.set_stmt_type(Type::Void);
                Ok(())
            }
            StmtKind::For { var, start, end, body } => {
                let r = self.lower_for(var, start, end, body, line, col);
                if r.is_ok() { self.set_stmt_type(Type::Void); }
                r
            }
            StmtKind::Nested(b) => {
                let r = self.lower_block(b);
                if r.is_ok() { self.set_stmt_type(Type::Void); }
                r
            }
        }
    }

    fn bind_let(&mut self, name: &'s str, ty: Type, has_ty: bool, v: Val, init: u16,
                line: u32, col: u32) -> Result<(), Diagnostic>
    {
        let declared_scalar = if has_ty {
            match ty {
                Type::Scalar(st) => Some(st),
                _ => None,
            }
        } else { None };
        match v {
            Val::Imm(x) => {
                if has_ty {
                    match ty {
                        Type::Scalar(st) => self.check_scalar_range(x, st, line, col)?,
                        Type::Bool | Type::Unknown => {}
                        _ => return Err(oth_err(line, col, E_OTH_TYPE,
                            "literal entero incompatible con tipo declarado en let")
                            .with_help("declara un tipo escalar o deja que el compilador infiera el tipo")),
                    }
                }
                let r = self.alloc_r(line, col)?;
                self.load_imm(r, x, line, col)?;
                self.bind_const_typed(name, BindVal::R(r), declared_scalar, x, line, col)
            }
            Val::BoolLit(b) => {
                if has_ty && !matches!(ty, Type::Bool | Type::Scalar(_) | Type::Unknown) {
                    return Err(oth_err(line, col, E_OTH_TYPE, "literal booleano incompatible en let"));
                }
                let r = self.alloc_r(line, col)?;
                let x = if b { 1 } else { 0 };
                self.load_imm(r, x, line, col)?;
                self.bind_const_typed(name, BindVal::R(r), declared_scalar, x, line, col)
            }
            Val::R(r) => {
                if has_ty {
                    match ty {
                        Type::Scalar(_) | Type::Bool | Type::Unknown => {}
                        _ => return Err(oth_err(line, col, E_OTH_TYPE, "tipo escalar/tensorial incompatible en let")),
                    }
                }
                let ty_hint = if has_ty { declared_scalar } else {
                    match self.ast.exprs[init as usize].kind {
                        ExprKind::Ident(n) => self.find_bind_scalar_ty(n),
                        ExprKind::Cast(_, st) => Some(st),
                        ExprKind::Bool(_) => None,
                        _ => Some(ScalarTy::I64),
                    }
                };
                self.bind_typed(name, BindVal::R(r), ty_hint, line, col)
            }
            Val::T(t, dt) => {
                let out_dt = if has_ty {
                    match ty {
                        Type::Tensor(want) => {
                            if want != dt {
                                return Err(oth_err(line, col, E_OTH_TYPE, "dtype de Tensor incompatible en let")
                                    .with_help("el dtype declarado debe coincidir con el tensor inicializador"));
                            }
                            dt
                        }
                        _ => return Err(oth_err(line, col, E_OTH_TYPE, "tipo tensorial incompatible en let")),
                    }
                } else { dt };
                self.bind(name, BindVal::T(t, out_dt), line, col)
            }
            Val::StaticT(idx) => {
                let info = self.statics[idx as usize];
                let dt = info.dtype;
                if has_ty {
                    if let Type::Tensor(want) = ty {
                        if want != dt { return Err(oth_err(line, col, E_OTH_TYPE, "dtype de Tensor incompatible en let")); }
                    } else { return Err(oth_err(line, col, E_OTH_TYPE, "let tensorial exige Tensor<...>")); }
                }
                let t = self.alloc_t(line, col)?;
                self.maybe_mem_barrier()?;
                self.emit_tload(dt, t, info.addr)?;
                self.bind(name, BindVal::T(t, dt), line, col)
            }
            Val::Acc(a) => {
                if has_ty {
                    if !matches!(ty, Type::Acc) {
                        return Err(oth_err(line, col, E_OTH_TYPE, "tipo Acc incompatible en let"));
                    }
                }
                self.bind(name, BindVal::Acc(a), line, col)
            }
            Val::Void => Err(oth_err(line, col, E_OTH_TYPE, "let no puede inicializarse con void")),
        }
    }

    /// Calcula el peor caso exacto de un bucle con cotas constantes:
    /// `1 init + (N+1)*(cmp+beq) + N*cuerpo + N*(add+jmp)`.
    /// La misma estructura sirve para futuros bucles `while` con cota
    /// superior conocida por análisis estático.
    fn worst_loop_cycles(iterations: u64, body_cycles: u64) -> u64 {
        3u64.saturating_add(iterations.saturating_mul(body_cycles.saturating_add(4)))
    }

    fn lower_for(&mut self, var: &'s str, start: u16, end: u16, body: u16, line: u32, col: u32)
        -> Result<(), Diagnostic>
    {
        let s = self.try_const(start).ok_or_else(|| oth_err(line, col, E_OTH_UNSUPPORTED,
            "límite inicial de for debe ser constante")
            .with_help("usa una constante o literal para el inicio del rango `for i in a..b`"))?;
        let e = self.try_const(end).ok_or_else(|| oth_err(line, col, E_OTH_UNSUPPORTED,
            "límite final de for debe ser constante")
            .with_help("usa una constante o literal para el fin del rango `for i in a..b`"))?;
        if e < s || e - s > 1_000_000 {
            return Err(oth_err(line, col, E_OTH_LIMIT,
                "rango for inválido o excesivo (máximo 1.000.000 de iteraciones)")
                .with_help("verifica que el límite final sea mayor o igual que el inicial"));
        }
        let iterations = (e - s) as u64;
        let cycle_start = self.est_cycles;
        let qpu_start = self.qpu_ns;
        let marks = self.marks();
        let bind_mark = self.nbind;
        let r = self.alloc_r(line, col)?;
        self.load_imm(r, s, line, col)?;
        self.bind_typed(var, BindVal::R(r), Some(ScalarTy::I64), line, col)?;
        let l_loop = self.new_label();
        let l_end = self.new_label();
        self.emit_label(l_loop)?;
        ins!(self, 1, "cmp R{}, #{}", r, e);
        ins!(self, 1, "beq L{}", l_end);
        self.lower_block(body)?;
        ins!(self, 1, "add R{}, R{}, #1", r, r);
        ins!(self, 1, "jmp L{}", l_loop);
        self.emit_label(l_end)?;
        self.nbind = bind_mark;
        self.restore(marks);
        // Coste del cuerpo una sola vez = coste emitido menos el overhead
        // fijo del bucle (init, cmp, beq, add, jmp = 5 ciclos).
        let emitted = self.est_cycles.saturating_sub(cycle_start);
        let body_cycles = emitted.saturating_sub(5);
        let worst_cycles = Self::worst_loop_cycles(iterations, body_cycles);
        self.est_cycles = cycle_start.saturating_add(worst_cycles);
        // Presupuesto QPU multiplicado por el número de iteraciones.
        let body_qpu = self.qpu_ns.saturating_sub(qpu_start);
        let worst_qpu = (qpu_start as u64).saturating_add((body_qpu as u64).saturating_mul(iterations));
        if self.profile.is_qpu() && worst_qpu > self.profile.coherence_ns as u64 {
            return Err(coherence_diagnostic(self.profile.coherence_ns, worst_qpu, line, col));
        }
        self.qpu_ns = if worst_qpu > u32::MAX as u64 { u32::MAX } else { worst_qpu as u32 };
        Ok(())
    }

    // ---- Materialización, colocación y liveness ----------------------------
    fn materialize_r(&mut self, v: Val, line: u32, col: u32) -> Result<(u8, bool), Diagnostic> {
        match v {
            Val::R(r) => Ok((r, false)),
            Val::Imm(x) => {
                let r = self.alloc_r(line, col)?;
                self.load_imm(r, x, line, col)?;
                Ok((r, true))
            }
            Val::BoolLit(b) => {
                let r = self.alloc_r(line, col)?;
                self.load_imm(r, if b { 1 } else { 0 }, line, col)?;
                Ok((r, true))
            }
            _ => Err(oth_err(line, col, E_OTH_TYPE, "se esperaba valor escalar")),
        }
    }

    fn materialize_t(&mut self, v: Val, line: u32, col: u32) -> Result<(u8, DType, bool), Diagnostic> {
        match v {
            Val::T(t, dt) => Ok((t, dt, false)),
            Val::StaticT(idx) => {
                let info = self.statics[idx as usize];
                let t = self.alloc_t(line, col)?;
                self.emit_tload(info.dtype, t, info.addr)?;
                Ok((t, info.dtype, true))
            }
            _ => Err(oth_err(line, col, E_OTH_TYPE, "se esperaba un tensor Othila")),
        }
    }

    fn materialize_acc(&mut self, v: Val, line: u32, col: u32) -> Result<(u8, bool), Diagnostic> {
        match v {
            Val::Acc(a) => Ok((a, false)),
            _ => Err(oth_err(line, col, E_OTH_TYPE, "se esperaba un acumulador ACC")),
        }
    }

    fn release_val(&mut self, v: Val, owned: bool) {
        if !owned { return; }
        match v {
            Val::R(r) => self.release_r(r),
            Val::T(t, _) => self.release_t(t),
            _ => {}
        }
    }

    fn place_val(&mut self, v: Val, target: Option<Dest>, line: u32, col: u32)
        -> Result<Val, Diagnostic>
    {
        match target {
            None => Ok(v),
            Some(Dest::R(rt)) => {
                match v {
                    Val::Imm(x) => { self.load_imm(rt, x, line, col)?; Ok(Val::R(rt)) }
                    Val::BoolLit(b) => { self.load_imm(rt, if b { 1 } else { 0 }, line, col)?; Ok(Val::R(rt)) }
                    Val::R(rs) => {
                        if rs != rt { ins!(self, 1, "mov R{}, R{}", rt, rs); }
                        Ok(Val::R(rt))
                    }
                    _ => Err(oth_err(line, col, E_OTH_TYPE, "destino escalar incompatible")),
                }
            }
            Some(Dest::T(rt, want)) => {
                match v {
                    Val::T(rs, dt) => {
                        if want != DType::None && want != dt {
                            return Err(oth_err(line, col, E_OTH_TYPE, "dtype tensorial incompatible en destino"));
                        }
                        if rs != rt { self.copy_tensor(rs, rt, dt, line, col)?; }
                        Ok(Val::T(rt, dt))
                    }
                    Val::StaticT(idx) => {
                        let info = self.statics[idx as usize];
                        if want != DType::None && want != info.dtype {
                            return Err(oth_err(line, col, E_OTH_TYPE, "dtype tensorial incompatible con static"));
                        }
                        self.emit_tload(info.dtype, rt, info.addr)?;
                        Ok(Val::T(rt, info.dtype))
                    }
                    _ => Err(oth_err(line, col, E_OTH_TYPE, "destino tensorial incompatible")),
                }
            }
            Some(Dest::Acc(ra)) => {
                match v {
                    Val::Acc(a) => {
                        if a != ra {
                            return Err(oth_err(line, col, E_OTH_UNSUPPORTED,
                                "no se puede copiar un acumulador ACC entre registros"));
                        }
                        Ok(Val::Acc(ra))
                    }
                    _ => Err(oth_err(line, col, E_OTH_TYPE, "destino ACC incompatible")),
                }
            }
        }
    }

    fn release_acc(&mut self, a: u8) { self.a_used &= !(1u8 << a); }

    fn bind_val_eq(a: BindVal, b: BindVal) -> bool {
        match (a, b) {
            (BindVal::R(x), BindVal::R(y)) => x == y,
            (BindVal::T(x, dx), BindVal::T(y, dy)) => x == y && dx == dy,
            (BindVal::Acc(x), BindVal::Acc(y)) => x == y,
            _ => false,
        }
    }

    fn expr_uses(&self, eid: u16, name: &str, depth: u8) -> bool {
        if eid == NONE || depth > 64 { return false; }
        let e = self.ast.exprs[eid as usize];
        match e.kind {
            ExprKind::Dummy | ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) => false,
            // Cast se trata en la rama final para mantener exhaustividad.

            ExprKind::Ident(n) => n == name,
            ExprKind::Unary(_, a) => self.expr_uses(a, name, depth + 1),
            ExprKind::Binary(_, a, b) =>
                self.expr_uses(a, name, depth + 1) || self.expr_uses(b, name, depth + 1),
            ExprKind::Call(_, args, n) => {
                let mut i = 0usize;
                while i < n as usize {
                    if self.expr_uses(args[i], name, depth + 1) { return true; }
                    i += 1;
                }
                false
            }
            ExprKind::MemberCall(base, _, args, n) => {
                if base == name { return true; }
                let mut i = 0usize;
                while i < n as usize {
                    if self.expr_uses(args[i], name, depth + 1) { return true; }
                    i += 1;
                }
                false
            }
            ExprKind::Cast(a, _) => self.expr_uses(a, name, depth + 1),
        }
    }

    fn block_uses(&self, bid: u16, name: &str, depth: u8) -> bool {
        if bid == NONE || depth > 64 { return false; }
        let b = self.ast.blocks[bid as usize];
        self.stmts_use_from(b.head, name, depth)
    }

    fn stmts_use_from(&self, mut sid: u16, name: &str, depth: u8) -> bool {
        let mut guard = 0u32;
        while sid != NONE && guard < 1024 {
            guard += 1;
            let st = self.ast.stmts[sid as usize];
            let hit = match st.kind {
                StmtKind::Dummy => false,
                StmtKind::Let { name: n, init, .. } => {
                    (n == name) || self.expr_uses(init, name, depth + 1)
                }
                StmtKind::Expr(e) | StmtKind::TailExpr(e) | StmtKind::Return(e) =>
                    self.expr_uses(e, name, depth + 1),
                StmtKind::Assign { name: n, value } =>
                    n == name || self.expr_uses(value, name, depth + 1),
                StmtKind::If { cond, then_b, else_b } =>
                    self.expr_uses(cond, name, depth + 1)
                        || self.block_uses(then_b, name, depth + 1)
                        || self.block_uses(else_b, name, depth + 1),
                StmtKind::For { var, start, end, body } =>
                    var == name || self.expr_uses(start, name, depth + 1)
                        || self.expr_uses(end, name, depth + 1)
                        || self.block_uses(body, name, depth + 1),
                StmtKind::Nested(b) => self.block_uses(b, name, depth + 1),
            };
            if hit { return true; }
            sid = st.next;
        }
        false
    }

    fn sweep_dead(&mut self, next_sid: u16, bind_start: usize) {
        let mut i = bind_start;
        while i < self.nbind {
            let name = self.binds[i].name;
            if !name.is_empty() && !self.stmts_use_from(next_sid, name, 0) {
                let val = self.binds[i].val;
                let mut shared = false;
                let mut j = 0usize;
                while j < self.nbind {
                    if j != i && !self.binds[j].name.is_empty()
                        && Self::bind_val_eq(self.binds[j].val, val) { shared = true; break; }
                    j += 1;
                }
                if !shared {
                    match val {
                        BindVal::R(r) => self.release_r(r),
                        BindVal::T(t, _) => self.release_t(t),
                        BindVal::Acc(a) => self.release_acc(a),
                    }
                }
                self.binds[i].name = "";
            }
            i += 1;
        }
    }

    // ---- Expresiones ------------------------------------------------------
    fn emit_raw(&mut self, cy: u64, args: core::fmt::Arguments) -> Result<(), Diagnostic> {
        if self.out.line(args).is_err() {
            return Err(oth_err(0, 0, E_OTH_LIMIT, "buffer .hisa insuficiente"));
        }
        self.note_ins(cy);
        Ok(())
    }

    fn finish_scalar(&mut self, rd: u8, target: Option<Dest>, line: u32, col: u32)
        -> Result<Val, Diagnostic>
    {
        let res = self.place_val(Val::R(rd), target, line, col)?;
        if target.is_some() {
            if let Val::R(rt) = res {
                if rt != rd { self.release_r(rd); }
            }
        }
        Ok(res)
    }

    fn lower_expr(&mut self, eid: u16, target: Option<Dest>) -> Result<Val, Diagnostic> {
        let e = self.ast.exprs[eid as usize];
        let line = e.line; let col = e.col;
        match e.kind {
            ExprKind::Dummy => Err(oth_err(line, col, E_OTH_SYNTAX, "expresión vacía")),
            ExprKind::Int(v) => self.place_val(Val::Imm(v), target, line, col),
            ExprKind::Bool(b) => self.place_val(Val::BoolLit(b), target, line, col),
            ExprKind::Str(_) => Err(oth_err(line, col, E_OTH_UNSUPPORTED,
                "literal de cadena sólo válido en qpu::gate")),
            ExprKind::Ident(name) => {
                if let Some(bv) = self.find_bind(name) {
                    let v = match bv {
                        BindVal::R(r) => Val::R(r),
                        BindVal::T(t, dt) => { self.last_tensor = Some(t); Val::T(t, dt) }
                        BindVal::Acc(a) => Val::Acc(a),
                    };
                    return self.place_val(v, target, line, col);
                }
                if let Some(si) = self.find_static(name) {
                    return self.place_val(Val::StaticT(si as u16), target, line, col);
                }
                if let Some(ci) = self.find_const(name) {
                    let v = self.eval_const_expr(self.ast.consts[ci].expr, 0)?;
                    return self.place_val(Val::Imm(v), target, line, col);
                }
                Err(oth_err(line, col, E_OTH_TYPE, "identificador Othila no declarado"))
            }
            ExprKind::Unary(op, a) => {
                if let Ok(v) = self.eval_const_expr(eid, 0) {
                    return self.place_val(Val::Imm(v), target, line, col);
                }
                if op == "-" {
                    let av = self.lower_expr(a, None)?;
                    let (rs, own) = self.materialize_r(av, line, col)?;
                    let rd = self.alloc_r(line, col)?;
                    ins!(self, 1, "mov R{}, #0", rd);
                    ins!(self, 1, "sub R{}, R{}, R{}", rd, rd, rs);
                    if own { self.release_r(rs); }
                    return self.finish_scalar(rd, target, line, col);
                }
                if op == "!" {
                    let av = self.lower_expr(a, None)?;
                    let (rs, own) = self.materialize_r(av, line, col)?;
                    let rd = self.alloc_r(line, col)?;
                    let lskip = self.new_label();
                    ins!(self, 1, "mov R{}, #0", rd);
                    ins!(self, 1, "cmp R{}, #0", rs);
                    ins!(self, 1, "bne L{}", lskip);
                    ins!(self, 1, "mov R{}, #1", rd);
                    self.emit_label(lskip)?;
                    if own { self.release_r(rs); }
                    return self.finish_scalar(rd, target, line, col);
                }
                Err(oth_err(line, col, E_OTH_UNSUPPORTED, "operador unario no soportado"))
            }
            ExprKind::Binary(op, a, b) => {
                if let Ok(v) = self.eval_const_expr(eid, 0) {
                    return self.place_val(Val::Imm(v), target, line, col);
                }
                if op == "@" {
                    return self.lower_matmul(a, b, target, 0, 0, false, line, col);
                }
                self.lower_scalar_binary(op, a, b, target, line, col)
            }
            ExprKind::Call(name, args, nargs) =>
                self.lower_call(name, args, nargs, target, line, col),
            ExprKind::MemberCall(base, method, args, nargs) =>
                self.lower_member_call(base, method, args, nargs, target, line, col),
            ExprKind::Cast(inner, ty) => {
                if let Ok(v) = self.eval_cast_const(eid, 0) {
                    return self.place_val(Val::Imm(v), target, line, col);
                }
                match ty {
                    ScalarTy::I64 | ScalarTy::U64 => {
                        let av = self.lower_expr(inner, None)?;
                        self.place_val(av, target, line, col)
                    }
                    _ => Err(oth_err(line, col, E_OTH_UNSUPPORTED,
                        "cast dinámico a tipo escalar estrecho no soportado en Othila 64")
                        .with_help("envuelve la expresión en un cast plegable en compilación o cástala a i64/u64")),
                }
            }
        }
    }

    fn lower_scalar_binary(&mut self, op: &str, a: u16, b: u16,
                           target: Option<Dest>, line: u32, col: u32) -> Result<Val, Diagnostic> {
        let av = self.lower_expr(a, None)?;
        let (ra, owna) = self.materialize_r(av, line, col)?;
        let bv = self.lower_expr(b, None)?;
        let (rb, ownb) = self.materialize_r(bv, line, col)?;
        let rd = self.alloc_r(line, col)?;
        match op {
            "+" => { ins!(self, 1, "add R{}, R{}, R{}", rd, ra, rb); }
            "-" => { ins!(self, 1, "sub R{}, R{}, R{}", rd, ra, rb); }
            "==" | "!=" => {
                let lskip = self.new_label();
                ins!(self, 1, "mov R{}, #0", rd);
                ins!(self, 1, "cmp R{}, R{}", ra, rb);
                if op == "==" { ins!(self, 1, "bne L{}", lskip); }
                else { ins!(self, 1, "beq L{}", lskip); }
                ins!(self, 1, "mov R{}, #1", rd);
                self.emit_label(lskip)?;
            }
            "&&" => {
                let lend = self.new_label();
                ins!(self, 1, "mov R{}, #0", rd);
                ins!(self, 1, "cmp R{}, #0", ra);
                ins!(self, 1, "beq L{}", lend);
                ins!(self, 1, "cmp R{}, #0", rb);
                ins!(self, 1, "beq L{}", lend);
                ins!(self, 1, "mov R{}, #1", rd);
                self.emit_label(lend)?;
            }
            "||" => {
                let ltrue = self.new_label();
                let lend = self.new_label();
                ins!(self, 1, "mov R{}, #0", rd);
                ins!(self, 1, "cmp R{}, #0", ra);
                ins!(self, 1, "bne L{}", ltrue);
                ins!(self, 1, "cmp R{}, #0", rb);
                ins!(self, 1, "beq L{}", lend);
                self.emit_label(ltrue)?;
                ins!(self, 1, "mov R{}, #1", rd);
                self.emit_label(lend)?;
            }
            "<" | "<=" | ">" | ">=" | "*" | "/" | "%" => {
                if owna { self.release_r(ra); }
                if ownb { self.release_r(rb); }
                self.release_r(rd);
                return Err(oth_err(line, col, E_OTH_UNSUPPORTED,
                    "operador escalar requiere valores constantes en Othila 64"));
            }
            _ => {
                if owna { self.release_r(ra); }
                if ownb { self.release_r(rb); }
                self.release_r(rd);
                return Err(oth_err(line, col, E_OTH_UNSUPPORTED, "operador binario no soportado"));
            }
        }
        if owna { self.release_r(ra); }
        if ownb { self.release_r(rb); }
        self.finish_scalar(rd, target, line, col)
    }

    fn matmul_dtype(a: DType, b: DType) -> DType {
        if a.is_complex() { a }
        else if b.is_complex() { b }
        else if a != DType::None { a }
        else { b }
    }

    fn lower_matmul(&mut self, a: u16, b: u16, target: Option<Dest>,
                    act: u8, norm: u8, epilogue: bool,
                    line: u32, col: u32) -> Result<Val, Diagnostic> {
        let av = self.lower_expr(a, None)?;
        let (ta, dta, owna) = self.materialize_t(av, line, col)?;
        let bv = self.lower_expr(b, None)?;
        let (tb, dtb, ownb) = self.materialize_t(bv, line, col)?;
        let rdt = Self::matmul_dtype(dta, dtb);
        if rdt == DType::None {
            return Err(oth_err(line, col, E_OTH_TYPE, "dtype tensorial desconocido en @"));
        }
        if epilogue {
            let d = match target {
                Some(Dest::T(t, want)) => {
                    if want != DType::None && want != rdt {
                        return Err(oth_err(line, col, E_OTH_TYPE, "dtype de destino de fusión incompatible"));
                    }
                    t
                }
                Some(_) => return Err(oth_err(line, col, E_OTH_TYPE, "sys.fused exige destino T0..T7")),
                None => self.alloc_t(line, col)?,
            };
            self.emit_raw(68, format_args!("sys.fused{}{}{} T{}, T{}, T{}",
                rdt.suffix(), act_suffix(act), norm_suffix(norm), d, ta, tb))?;
            self.fusion_n += 1;
            if owna { self.release_t(ta); }
            if ownb { self.release_t(tb); }
            self.last_tensor = Some(d);
            return self.place_val(Val::T(d, rdt), target, line, col);
        }
        let mut acc_dst: Option<u8> = None;
        let t_dst: Option<u8> = match target {
            Some(Dest::T(t, want)) => {
                if want != DType::None && want != rdt {
                    return Err(oth_err(line, col, E_OTH_TYPE, "dtype de destino mmul incompatible"));
                }
                Some(t)
            }
            Some(Dest::Acc(x)) => { acc_dst = Some(x); None }
            Some(_) => return Err(oth_err(line, col, E_OTH_TYPE, "destino de @ incompatible")),
            None => Some(self.alloc_t(line, col)?),
        };
        if let Some(d) = t_dst {
            ins!(self, 64, "sys.mmul{} T{}, T{}, T{}", rdt.suffix(), d, ta, tb);
            if owna { self.release_t(ta); }
            if ownb { self.release_t(tb); }
            self.last_tensor = Some(d);
            self.place_val(Val::T(d, rdt), target, line, col)
        } else {
            let x = acc_dst.unwrap_or(0);
            ins!(self, 64, "sys.mmul{} ACC{}, T{}, T{}", rdt.suffix(), x, ta, tb);
            if owna { self.release_t(ta); }
            if ownb { self.release_t(tb); }
            self.place_val(Val::Acc(x), target, line, col)
        }
    }

    fn pick_t_dest(&mut self, target: Option<Dest>, rdt: DType, line: u32, col: u32)
        -> Result<u8, Diagnostic>
    {
        match target {
            Some(Dest::T(t, want)) => {
                if want != DType::None && want != rdt {
                    return Err(oth_err(line, col, E_OTH_TYPE, "dtype de destino tensorial incompatible"));
                }
                Ok(t)
            }
            Some(_) => Err(oth_err(line, col, E_OTH_TYPE, "se esperaba destino tensorial T0..T7")),
            None => self.alloc_t(line, col),
        }
    }

    fn pick_acc_dest(&mut self, target: Option<Dest>, line: u32, col: u32)
        -> Result<u8, Diagnostic>
    {
        match target {
            Some(Dest::Acc(a)) => Ok(a),
            Some(_) => Err(oth_err(line, col, E_OTH_TYPE, "se esperaba destino ACC0..ACC3")),
            None => self.alloc_acc(line, col),
        }
    }

    fn const_name(&self, eid: u16) -> Option<&'s str> {
        match self.ast.exprs[eid as usize].kind {
            ExprKind::Str(s) => Some(s),
            ExprKind::Ident(s) => Some(s),
            _ => None,
        }
    }

    fn cluster_selector_name(&self, eid: u16, line: u32, col: u32) -> Result<&'static str, Diagnostic> {
        if let Some(v) = self.try_const(eid) {
            return match v {
                0 => Ok("C0"), 1 => Ok("C1"), 2 => Ok("C2"), 3 => Ok("C3"),
                4 => Ok("C_QPU"),
                _ => Err(oth_err(line, col, E_OTH_TYPE, "clúster destino inválido (C0..C3/C_QPU)")),
            };
        }
        let name = self.const_name(eid).ok_or_else(||
            oth_err(line, col, E_OTH_TYPE, "se esperaba selector C0..C3/C_QPU"))?;
        if name.eq_ignore_ascii_case("C0") { Ok("C0") }
        else if name.eq_ignore_ascii_case("C1") { Ok("C1") }
        else if name.eq_ignore_ascii_case("C2") { Ok("C2") }
        else if name.eq_ignore_ascii_case("C3") { Ok("C3") }
        else if name.eq_ignore_ascii_case("C_QPU") || name.eq_ignore_ascii_case("CQPU")
            || name.eq_ignore_ascii_case("QPU") { Ok("C_QPU") }
        else { Err(oth_err(line, col, E_OTH_TYPE, "selector de clúster desconocido")) }
    }

    fn require_qpu_profile(&self, line: u32, col: u32) -> Result<(), Diagnostic> {
        if !self.profile.is_qpu() {
            return Err(oth_err(line, col, E_OTH_UNSUPPORTED,
                "el perfil activo no incluye nodo QPU"));
        }
        Ok(())
    }

    fn check_qpu_budget(&self, line: u32, col: u32) -> Result<(), Diagnostic> {
        if self.profile.is_qpu() && self.qpu_ns > self.profile.coherence_ns {
            return Err(coherence_diagnostic(self.profile.coherence_ns, self.qpu_ns as u64, line, col));
        }
        Ok(())
    }

    fn note_qpu_ns(&mut self, ns: u32, line: u32, col: u32) -> Result<(), Diagnostic> {
        self.qpu_ns = self.qpu_ns.saturating_add(ns);
        self.check_qpu_budget(line, col)
    }

    fn emit_topo_window(&mut self, cfg_r: u8, line: u32, col: u32) -> Result<(), Diagnostic> {
        let topo = self.profile.topo_ns;
        ins!(self, topo as u64, "qpu.topo [SP7, #0x{:X}], R{}", OTH_COPY_BUF, cfg_r);
        self.qpu_open = true;
        self.qpu_topo_done = true;
        // Presupuesto acumulado de peor caso: cada ventana suma su coste.
        self.qpu_ns = self.qpu_ns.saturating_add(topo);
        self.check_qpu_budget(line, col)
    }

    fn ensure_qpu_topo(&mut self, line: u32, col: u32) -> Result<(), Diagnostic> {
        self.require_qpu_profile(line, col)?;
        if !self.qpu_topo_done {
            let rz = self.alloc_r(line, col)?;
            self.load_imm(rz, 0, line, col)?;
            self.emit_topo_window(rz, line, col)?;
            self.release_r(rz);
        }
        Ok(())
    }

    fn emit_qpu_sync(&mut self, line: u32, col: u32) -> Result<(), Diagnostic> {
        ins!(self, 1, "qpu.sync");
        self.check_qpu_budget(line, col)?;
        self.qpu_open = false;
        self.qpu_topo_done = false;
        Ok(())
    }

    fn lower_call(&mut self, name: &'s str, args: [u16; MAX_ARGS], nargs: u8,
                  target: Option<Dest>, line: u32, col: u32) -> Result<Val, Diagnostic> {
        let n = nargs as usize;
        if matches!(name, "relu" | "silu" | "gelu" | "rms_norm") {
            if n != 1 {
                return Err(oth_err(line, col, E_OTH_TYPE, "epílogo Othila exige un argumento tensor"));
            }
            let (oa, on) = match name {
                "relu" => (1u8, 0u8), "silu" => (2, 0), "gelu" => (3, 0),
                _ => (0, 1),
            };
            return self.lower_epilogue_from(args[0], oa, on, target, line, col);
        }
        match name {
            "geo::pyth_norm" | "geo::pyth_dist" | "geo::pyth_hyp" => {
                let need = if name == "geo::pyth_norm" { 1 } else { 2 };
                if n != need {
                    return Err(oth_err(line, col, E_OTH_TYPE, "geo::pyth_* con número de argumentos inválido"));
                }
                let av = self.lower_expr(args[0], None)?;
                let (ta, _dta, oa) = self.materialize_t(av, line, col)?;
                let tb = if need == 2 {
                    let bv = self.lower_expr(args[1], None)?;
                    let (t, _dt, ob) = self.materialize_t(bv, line, col)?;
                    Some((t, ob))
                } else { None };
                let td = self.pick_t_dest(target, DType::Fp8, line, col)?;
                match name {
                    "geo::pyth_norm" => ins!(self, 128, "geo.pyth.norm T{}, T{}", td, ta),
                    "geo::pyth_dist" => ins!(self, 128, "geo.pyth.dist T{}, T{}, T{}", td, ta, tb.map(|x| x.0).unwrap_or(0)),
                    _ => ins!(self, 128, "geo.pyth.hyp T{}, T{}, T{}", td, ta, tb.map(|x| x.0).unwrap_or(0)),
                }
                if oa { self.release_t(ta); }
                if let Some((t, ob)) = tb { if ob { self.release_t(t); } }
                self.last_tensor = Some(td);
                Ok(Val::T(td, DType::Fp8))
            }
            "geo::vec_cross" => {
                if n != 2 { return Err(oth_err(line, col, E_OTH_TYPE, "geo::vec_cross exige 2 tensores")); }
                let av = self.lower_expr(args[0], None)?;
                let (ta, _da, oa) = self.materialize_t(av, line, col)?;
                let bv = self.lower_expr(args[1], None)?;
                let (tb, _db, ob) = self.materialize_t(bv, line, col)?;
                let td = self.pick_t_dest(target, DType::Fp8, line, col)?;
                ins!(self, 128, "geo.vec.cross T{}, T{}, T{}", td, ta, tb);
                if oa { self.release_t(ta); }
                if ob { self.release_t(tb); }
                self.last_tensor = Some(td);
                Ok(Val::T(td, DType::Fp8))
            }
            "geo::quad" => {
                if n != 2 { return Err(oth_err(line, col, E_OTH_TYPE, "geo::quad exige 2 tensores")); }
                let av = self.lower_expr(args[0], None)?;
                let (ta, _da, oa) = self.materialize_t(av, line, col)?;
                let bv = self.lower_expr(args[1], None)?;
                let (tb, _db, ob) = self.materialize_t(bv, line, col)?;
                let acc = self.pick_acc_dest(target, line, col)?;
                ins!(self, 512, "geo.quad ACC{}, T{}, T{}", acc, ta, tb);
                if oa { self.release_t(ta); }
                if ob { self.release_t(tb); }
                Ok(Val::Acc(acc))
            }
            "math::fft" => {
                if n != 1 { return Err(oth_err(line, col, E_OTH_TYPE, "math::fft exige un tensor complejo")); }
                let av = self.lower_expr(args[0], None)?;
                let (ts, ds, os) = self.materialize_t(av, line, col)?;
                let rdt = match target {
                    Some(Dest::T(_, DType::Ci8)) => DType::Ci8,
                    Some(Dest::T(_, DType::Cfp16)) => DType::Cfp16,
                    _ => if ds.is_complex() { ds } else { DType::Cfp16 },
                };
                let td = self.pick_t_dest(target, rdt, line, col)?;
                ins!(self, 4096, "math.fft{} T{}, T{}", rdt.suffix(), td, ts);
                if os { self.release_t(ts); }
                self.last_tensor = Some(td);
                Ok(Val::T(td, rdt))
            }
            "math::cordic" => {
                if n != 2 { return Err(oth_err(line, col, E_OTH_TYPE, "math::cordic exige tensor y ángulo")); }
                let av = self.lower_expr(args[0], None)?;
                let (ts, ds, os) = self.materialize_t(av, line, col)?;
                let tv = self.lower_expr(args[1], None)?;
                let (rt, ot) = self.materialize_r(tv, line, col)?;
                let rdt = match target {
                    Some(Dest::T(_, DType::Ci8)) => DType::Ci8,
                    Some(Dest::T(_, DType::Cfp16)) => DType::Cfp16,
                    _ => if ds.is_complex() { ds } else { DType::Cfp16 },
                };
                let td = self.pick_t_dest(target, rdt, line, col)?;
                ins!(self, 64, "math.cordic{} T{}, T{}, R{}", rdt.suffix(), td, ts, rt);
                if os { self.release_t(ts); }
                if ot { self.release_r(rt); }
                self.last_tensor = Some(td);
                Ok(Val::T(td, rdt))
            }
            "bio::align" => {
                if n != 2 { return Err(oth_err(line, col, E_OTH_TYPE, "bio::align exige 2 tensores")); }
                let av = self.lower_expr(args[0], None)?;
                let (ta, _da, oa) = self.materialize_t(av, line, col)?;
                let bv = self.lower_expr(args[1], None)?;
                let (tb, _db, ob) = self.materialize_t(bv, line, col)?;
                let td = self.pick_t_dest(target, DType::I8, line, col)?;
                ins!(self, 2048, "bio.align.i8 T{}, T{}, T{}", td, ta, tb);
                if oa { self.release_t(ta); }
                if ob { self.release_t(tb); }
                self.last_tensor = Some(td);
                Ok(Val::T(td, DType::I8))
            }
            "qpu::topo" => {
                if n != 1 { return Err(oth_err(line, col, E_OTH_TYPE, "qpu::topo exige cfg")); }
                self.require_qpu_profile(line, col)?;
                if let Some(v) = self.try_const(args[0]) {
                    if v < 0 || v > 15 {
                        return Err(oth_err(line, col, E_OTH_TYPE, "cfg de qpu::topo debe estar en 0..15"));
                    }
                    if self.profile.mobility == Mobility::FixedLattice && v != 0 {
                        return Err(oth_err(line, col, E_OTH_TYPE,
                            "perfil fixed_lattice exige cfg=0 en qpu::topo"));
                    }
                }
                let v = self.lower_expr(args[0], None)?;
                let (rc, oc) = self.materialize_r(v, line, col)?;
                self.emit_topo_window(rc, line, col)?;
                if oc { self.release_r(rc); }
                Ok(Val::Void)
            }
            "qpu::sync" => {
                if n != 0 { return Err(oth_err(line, col, E_OTH_TYPE, "qpu::sync no admite argumentos")); }
                self.require_qpu_profile(line, col)?;
                self.emit_qpu_sync(line, col)?;
                Ok(Val::Void)
            }
            "qpu::gate" => self.lower_qpu_gate(&args, n, line, col),
            "qpu::meas" => {
                if n != 1 { return Err(oth_err(line, col, E_OTH_TYPE, "qpu::meas exige máscara de qubits")); }
                self.require_qpu_profile(line, col)?;
                let mv = self.lower_expr(args[0], None)?;
                let (rm, om) = self.materialize_r(mv, line, col)?;
                self.ensure_qpu_topo(line, col)?;
                let td = self.pick_t_dest(target, DType::I4, line, col)?;
                let cyc = if self.profile.readout_ns == 0 { 1u64 } else { self.profile.readout_ns as u64 };
                ins!(self, cyc, "qpu.meas T{}, R{}", td, rm);
                self.note_qpu_ns(cyc as u32, line, col)?;
                if om { self.release_r(rm); }
                self.last_tensor = Some(td);
                Ok(Val::T(td, DType::I4))
            }
            "noc::send" => {
                if n != 3 { return Err(oth_err(line, col, E_OTH_TYPE, "noc::send exige (Cdest, tensor, tag)")); }
                let dest = self.cluster_selector_name(args[0], line, col)?;
                let tv = self.lower_expr(args[1], None)?;
                let (ts, dt, os) = self.materialize_t(tv, line, col)?;
                if dt == DType::None {
                    return Err(oth_err(line, col, E_OTH_TYPE, "noc::send exige tensor con dtype"));
                }
                let tensor_bytes = dt.tile_bytes() as u32;
                if tensor_bytes > OTH_NOC_FRAME_BYTES {
                    let ae = self.ast.exprs[args[1] as usize];
                    let d = noc_contract_diagnostic(tensor_bytes, ae.line, ae.col);
                    self.diags.push(d);
                }
                let tagv = self.lower_expr(args[2], None)?;
                let (rtag, otag) = self.materialize_r(tagv, line, col)?;
                ins!(self, 16, "tstore{} [SP7, #0x{:X}], T{}", dt.suffix(), OTH_NOC_BUF, ts);
                ins!(self, 1, "st64 [SP7, #0x{:X}], R{}", OTH_NOC_BUF + 0x2000, rtag);
                ins!(self, 4, "sync.mem");
                self.barrier_n += 1;
                ins!(self, 32, "noc.tx {}, [SP7, #0x{:X}]", dest, OTH_NOC_BUF);
                self.noc_pending = true;
                if os { self.release_t(ts); }
                if otag { self.release_r(rtag); }
                Ok(Val::Void)
            }
            "noc::wait" | "noc::sync" => {
                if n != 0 { return Err(oth_err(line, col, E_OTH_TYPE, "noc::wait no admite argumentos")); }
                ins!(self, 16, "sync.noc");
                self.barrier_n += 1;
                self.noc_pending = false;
                Ok(Val::Void)
            }
            "hw::telem_read" => {
                if n > 1 { return Err(oth_err(line, col, E_OTH_TYPE, "hw::telem_read admite selector opcional")); }
                let sel_const = if n == 1 { self.try_const(args[0]) } else { Some(0) };
                let (rsel, osel) = if n == 1 {
                    let sv = self.lower_expr(args[0], None)?;
                    self.materialize_r(sv, line, col)?
                } else {
                    let r = self.alloc_r(line, col)?;
                    self.load_imm(r, 0, line, col)?;
                    (r, true)
                };
                let cyc = if sel_const == Some(1) { 1u64 } else { 8u64 };
                ins!(self, cyc, "telem.rd [SP7, #0x{:X}], R{}", OTH_TELEM_BUF, rsel);
                let td = self.pick_t_dest(target, DType::I4, line, col)?;
                self.emit_tload(DType::I4, td, OTH_TELEM_BUF)?;
                if osel { self.release_r(rsel); }
                self.last_tensor = Some(td);
                Ok(Val::T(td, DType::I4))
            }
            "hw::bios_mask" => {
                if n != 0 { return Err(oth_err(line, col, E_OTH_TYPE, "hw::bios_mask no admite argumentos")); }
                let rsel = self.alloc_r(line, col)?;
                self.load_imm(rsel, 1, line, col)?;
                ins!(self, 1, "telem.rd [SP7, #0x{:X}], R{}", OTH_TELEM_BUF, rsel);
                let rd = match target {
                    Some(Dest::R(r)) => r,
                    Some(_) => return Err(oth_err(line, col, E_OTH_TYPE, "hw::bios_mask devuelve escalar")),
                    None => self.alloc_r(line, col)?,
                };
                ins!(self, 1, "ld64 R{}, [SP7, #0x{:X}]", rd, OTH_TELEM_BUF);
                if rd != rsel { self.release_r(rsel); }
                Ok(Val::R(rd))
            }
            "mmu::seal" | "mmu::isolate" => self.lower_mmu_call(name, &args, n, line, col),
            "clk::gate" => {
                if self.ast.cluster != 3 {
                    return Err(oth_err(line, col, E_OTH_PRIVILEGE,
                        "clk::gate requiere privilegio del clúster C3"));
                }
                if n != 2 { return Err(oth_err(line, col, E_OTH_TYPE, "clk::gate exige (Cdest, mask)")); }
                let dest = self.cluster_selector_name(args[0], line, col)?;
                if let Some(v) = self.try_const(args[1]) {
                    if v < 1 || v > 15 {
                        return Err(oth_err(line, col, E_OTH_TYPE, "máscara de clk::gate debe estar en 1..15"));
                    }
                }
                let mv = self.lower_expr(args[1], None)?;
                let (rm, om) = self.materialize_r(mv, line, col)?;
                ins!(self, 8, "clk.gate {}, R{}", dest, rm);
                if om { self.release_r(rm); }
                Ok(Val::Void)
            }
            _ => {
                if let Some(fi) = self.find_func(name) {
                    self.lower_user_call(fi, args, n, target, line, col)
                } else {
                    Err(oth_err(line, col, E_OTH_UNSUPPORTED, "primitiva o función Othila desconocida"))
                }
            }
        }
    }

    fn lower_epilogue_from(&mut self, inner: u16, mut act: u8, mut norm: u8,
                           target: Option<Dest>, line: u32, col: u32) -> Result<Val, Diagnostic> {
        let mut cur = inner;
        let mut guard = 0u32;
        while guard < 12 {
            guard += 1;
            let e = self.ast.exprs[cur as usize];
            match e.kind {
                ExprKind::Call(name, args, 1) => {
                    match name {
                        "relu" | "silu" | "gelu" => {
                            if act != 0 { return Err(oth_err(e.line, e.col, E_OTH_TYPE, "activación duplicada en fusión")); }
                            act = match name { "relu" => 1, "silu" => 2, _ => 3 };
                            cur = args[0];
                        }
                        "rms_norm" => {
                            if norm != 0 { return Err(oth_err(e.line, e.col, E_OTH_TYPE, "normalización duplicada en fusión")); }
                            norm = 1; cur = args[0];
                        }
                        _ => return Err(oth_err(line, col, E_OTH_UNSUPPORTED,
                            "relu/silu/gelu/rms_norm deben envolver una expresión a @ b fusionable")),
                    }
                }
                ExprKind::Binary("@", a, b) =>
                    return self.lower_matmul(a, b, target, act, norm, true, line, col),
                _ => return Err(oth_err(line, col, E_OTH_UNSUPPORTED,
                    "relu/silu/gelu/rms_norm deben envolver una expresión a @ b fusionable")),
            }
        }
        Err(oth_err(line, col, E_OTH_LIMIT, "anidamiento de epílogos demasiado profundo"))
    }

    fn lower_qpu_gate(&mut self, args: &[u16; MAX_ARGS], n: usize,
                      line: u32, col: u32) -> Result<Val, Diagnostic> {
        self.require_qpu_profile(line, col)?;
        if n < 2 {
            return Err(oth_err(line, col, E_OTH_TYPE,
                "qpu::gate exige puerta, qubits y ángulo (si aplica)"));
        }
        let gname = self.const_name(args[0]).ok_or_else(||
            oth_err(line, col, E_OTH_TYPE, "nombre de puerta QPU inválido"))?;
        let is_h = gname.eq_ignore_ascii_case("h");
        let is_rx = gname.eq_ignore_ascii_case("rx");
        let is_ry = gname.eq_ignore_ascii_case("ry");
        let is_rz = gname.eq_ignore_ascii_case("rz");
        let is_cnot = gname.eq_ignore_ascii_case("cnot");
        let is_cz = gname.eq_ignore_ascii_case("cz");
        let is_phase = gname.eq_ignore_ascii_case("phase");
        if !(is_h || is_rx || is_ry || is_rz || is_cnot || is_cz || is_phase) {
            return Err(oth_err(line, col, E_OTH_TYPE, "puerta QPU desconocida"));
        }
        let expect = if is_h { 2 } else if is_rx || is_ry || is_rz || is_cnot || is_cz { 3 } else { 4 };
        if n != expect {
            return Err(oth_err(line, col, E_OTH_TYPE, "número de argumentos inválido en qpu::gate"));
        }
        let get_i = |this: &Self, eid: u16, what: &str| -> Result<i64, Diagnostic> {
            this.try_const(eid).ok_or_else(||
                oth_err(line, col, E_OTH_TYPE, what))
        };
        let q0v = get_i(self, args[1], "q0 de qpu::gate debe ser constante 0..7")?;
        if q0v < 0 || q0v > 7 {
            return Err(oth_err(line, col, E_OTH_TYPE, "q0 de qpu::gate fuera de 0..7"));
        }
        let q0 = q0v as u8;
        let (act, q1, angle) = if is_h {
            (Act::H, 0u8, 0i64)
        } else if is_rx || is_ry || is_rz {
            let av = get_i(self, args[2], "ángulo de qpu::gate debe ser constante (mrad)")?;
            (if is_rx { Act::RX } else if is_ry { Act::RY } else { Act::RZ }, 0u8, av)
        } else {
            let q1v = get_i(self, args[2], "q1 de qpu::gate debe ser constante 0..7")?;
            if q1v < 0 || q1v > 7 {
                return Err(oth_err(line, col, E_OTH_TYPE, "q1 de qpu::gate fuera de 0..7"));
            }
            if is_cnot { (Act::CNOT, q1v as u8, 0i64) }
            else if is_cz { (Act::CZ, q1v as u8, 0i64) }
            else {
                let av = get_i(self, args[3], "ángulo de qpu::gate.phase debe ser constante (mrad)")?;
                (Act::PHASE, q1v as u8, av)
            }
        };
        if angle < -(1i64 << 28) || angle >= (1i64 << 28) {
            return Err(oth_err(line, col, E_OTH_LIMIT, "ángulo QPU fuera de 29 bits con signo"));
        }
        let mut natives = [NativeGate {
            kind: crate::qprofile::NativeKind::Rz, q0: 0, q1: 0, angle_mrad: 0,
        }; 8];
        let nn = self.profile.decompose_gate(act, angle as i32, q0, q1, &mut natives)
            .map_err(|_| oth_err(line, col, E_OTH_TYPE,
                "puerta QPU incompatible con el perfil activo"))?;
        let lat = (nn as u32).saturating_mul(self.profile.gate_ns);
        self.ensure_qpu_topo(line, col)?;
        match act.code() {
            4 => { self.emit_raw(lat as u64, format_args!("qpu.gate.rx Q{}, #{}", q0, angle))?; }
            5 => { self.emit_raw(lat as u64, format_args!("qpu.gate.ry Q{}, #{}", q0, angle))?; }
            6 => { self.emit_raw(lat as u64, format_args!("qpu.gate.rz Q{}, #{}", q0, angle))?; }
            7 => { self.emit_raw(lat as u64, format_args!("qpu.gate.h Q{}", q0))?; }
            8 => { self.emit_raw(lat as u64, format_args!("qpu.gate.cnot Q{}, Q{}", q0, q1))?; }
            9 => { self.emit_raw(lat as u64, format_args!("qpu.gate.cz Q{}, Q{}", q0, q1))?; }
            10 => { self.emit_raw(lat as u64, format_args!("qpu.gate.phase Q{}, Q{}, #{}", q0, q1, angle))?; }
            _ => return Err(oth_err(line, col, E_OTH_TYPE, "puerta QPU no soportada")),
        }
        self.note_qpu_ns(lat, line, col)?;
        Ok(Val::Void)
    }

    fn lower_mmu_call(&mut self, name: &str, args: &[u16; MAX_ARGS], n: usize,
                      line: u32, col: u32) -> Result<Val, Diagnostic> {
        if self.ast.cluster != 3 {
            return Err(oth_err(line, col, E_OTH_PRIVILEGE,
                "mmu::seal/mmu::isolate requieren privilegio del clúster C3"));
        }
        if n < 1 || n > 2 {
            return Err(oth_err(line, col, E_OTH_TYPE, "mmu::seal exige (page[, policy])"));
        }
        let default_pol = if name == "mmu::isolate" { 2i64 } else { 1i64 };
        let (rpol, opol) = if n == 2 {
            if let Some(p) = self.try_const(args[1]) {
                if p != 1 && p != 2 {
                    return Err(oth_err(line, col, E_OTH_TYPE, "política MMU debe ser 1 (seal) o 2 (isolate)"));
                }
                let r = self.alloc_r(line, col)?;
                self.load_imm(r, p, line, col)?;
                (r, true)
            } else {
                let pv = self.lower_expr(args[1], None)?;
                self.materialize_r(pv, line, col)?
            }
        } else {
            let r = self.alloc_r(line, col)?;
            self.load_imm(r, default_pol, line, col)?;
            (r, true)
        };
        if let Some(v) = self.try_const(args[0]) {
            if v < 0 || v + OTH_PAGE_SIZE as i64 > OTH_SRAM_SIZE as i64 {
                return Err(oth_err(line, col, E_OTH_SRAM_OVERFLOW,
                    "página MMU fuera de la SRAM de 2 MiB"));
            }
            if v % OTH_PAGE_SIZE as i64 != 0 {
                return Err(oth_err(line, col, E_OTH_TYPE,
                    "dirección de página MMU no alineada a 64 KiB"));
            }
            ins!(self, 32, "mmu.seal [SP7, #0x{:X}], R{}", v, rpol);
        } else {
            let pv = self.lower_expr(args[0], None)?;
            let (rp, op) = self.materialize_r(pv, line, col)?;
            ins!(self, 1, "mov SP6, R{}", rp);
            ins!(self, 32, "mmu.seal [SP6, #0], R{}", rpol);
            if op { self.release_r(rp); }
        }
        if opol { self.release_r(rpol); }
        Ok(Val::Void)
    }

    fn lower_user_call(&mut self, fi: usize, args: [u16; MAX_ARGS], n: usize,
                       target: Option<Dest>, line: u32, col: u32) -> Result<Val, Diagnostic> {
        let f = self.ast.funcs[fi];
        if n != f.nparams as usize {
            return Err(oth_err(line, col, E_OTH_TYPE, "número de argumentos incorrecto en llamada Othila"));
        }
        if self.call_depth >= MAX_CALL_DEPTH {
            return Err(oth_err(line, col, E_OTH_LIMIT,
                "profundidad de inlining excesiva (¿recursión?)"));
        }
        let caller_marks = self.marks();
        let caller_bind = self.nbind;
        let (res_dest, res_val) = match f.ret {
            Type::Void => {
                if target.is_some() {
                    return Err(oth_err(line, col, E_OTH_TYPE, "función void no devuelve valor"));
                }
                (None, Val::Void)
            }
            Type::Scalar(_) | Type::Bool | Type::Unknown => {
                let r = match target {
                    Some(Dest::R(r)) => r,
                    Some(_) => return Err(oth_err(line, col, E_OTH_TYPE, "la función devuelve escalar")),
                    None => self.alloc_r(line, col)?,
                };
                (Some(Dest::R(r)), Val::R(r))
            }
            Type::Tensor(dt) => {
                let t = match target {
                    Some(Dest::T(t, want)) => {
                        if want != DType::None && want != dt {
                            return Err(oth_err(line, col, E_OTH_TYPE, "dtype de retorno tensorial incompatible"));
                        }
                        t
                    }
                    Some(_) => return Err(oth_err(line, col, E_OTH_TYPE, "la función devuelve Tensor")),
                    None => self.alloc_t(line, col)?,
                };
                (Some(Dest::T(t, dt)), Val::T(t, dt))
            }
            Type::Acc => {
                let a = match target {
                    Some(Dest::Acc(a)) => a,
                    Some(_) => return Err(oth_err(line, col, E_OTH_TYPE, "la función devuelve Acc")),
                    None => self.alloc_acc(line, col)?,
                };
                (Some(Dest::Acc(a)), Val::Acc(a))
            }
        };
        let mut vals = [Val::Void; MAX_ARGS];
        let mut i = 0usize;
        while i < n {
            vals[i] = self.lower_expr(args[i], None)?;
            i += 1;
        }
        let saved_ret = self.ret;
        let ret_lbl = self.new_label();
        self.ret = RetCtx { label: ret_lbl, target: res_dest };
        i = 0;
        while i < n {
            let p = f.params[i];
            match p.ty {
                Type::Tensor(want) => {
                    let (t, dt, _own) = self.materialize_t(vals[i], line, col)?;
                    if want != DType::None && want != dt {
                        let msg = match (want.code(), dt.code()) {
                            (1, x) => match x { 2 => "arg tensor: esperado fp8, recibido i8", 3 => "arg tensor: esperado fp8, recibido i4", 4 => "arg tensor: esperado fp8, recibido t2", 5 => "arg tensor: esperado fp8, recibido ci8", 6 => "arg tensor: esperado fp8, recibido cfp16", _ => "arg tensor: esperado fp8, recibido otro" },
                            (2, x) => match x { 1 => "arg tensor: esperado i8, recibido fp8", 3 => "arg tensor: esperado i8, recibido i4", 4 => "arg tensor: esperado i8, recibido t2", 5 => "arg tensor: esperado i8, recibido ci8", 6 => "arg tensor: esperado i8, recibido cfp16", _ => "arg tensor: esperado i8, recibido otro" },
                            (3, x) => match x { 1 => "arg tensor: esperado i4, recibido fp8", 2 => "arg tensor: esperado i4, recibido i8", 4 => "arg tensor: esperado i4, recibido t2", 5 => "arg tensor: esperado i4, recibido ci8", 6 => "arg tensor: esperado i4, recibido cfp16", _ => "arg tensor: esperado i4, recibido otro" },
                            (4, _) => "arg tensor: esperado t2, recibido otro",
                            (5, _) => "arg tensor: esperado ci8, recibido otro",
                            (6, _) => "arg tensor: esperado cfp16, recibido otro",
                            _ => "arg tensor incompatible con parámetro",
                        };
                        return Err(oth_err(line, col, E_OTH_TYPE, msg));
                    }
                    self.bind(p.name, BindVal::T(t, dt), line, col)?;
                }
                Type::Acc => {
                    let (a, _own) = self.materialize_acc(vals[i], line, col)?;
                    self.bind(p.name, BindVal::Acc(a), line, col)?;
                }
                Type::Scalar(_) | Type::Bool | Type::Unknown => {
                    let (r, _own) = self.materialize_r(vals[i], line, col)?;
                    self.bind(p.name, BindVal::R(r), line, col)?;
                }
                Type::Void => return Err(oth_err(line, col, E_OTH_TYPE, "parámetro void inválido")),
            }
            i += 1;
        }
        self.call_depth += 1;
        let body_res = self.lower_block(f.body);
        self.call_depth -= 1;
        body_res?;
        self.emit_label(ret_lbl)?;
        self.ret = saved_ret;
        self.nbind = caller_bind;
        self.restore_keep_new(caller_marks, res_dest);
        if let Val::T(t, _) = res_val { self.last_tensor = Some(t); }
        Ok(res_val)
    }

    fn resolve_decision_tensor(&mut self, base: &str, line: u32, col: u32)
        -> Result<(u8, bool), Diagnostic>
    {
        if let Some(bv) = self.find_bind(base) {
            return match bv {
                BindVal::T(t, _) => Ok((t, false)),
                _ => Err(oth_err(line, col, E_OTH_TYPE, "sólo un tensor admite .exceeds")),
            };
        }
        if let Some(si) = self.find_static(base) {
            let info = self.statics[si];
            let t = self.alloc_t(line, col)?;
            self.emit_tload(info.dtype, t, info.addr)?;
            return Ok((t, true));
        }
        if base == "decision" {
            if let Some(t) = self.last_tensor { return Ok((t, false)); }
        }
        Err(oth_err(line, col, E_OTH_TYPE, "tensor no declarado para .exceeds"))
    }

    fn lower_member_call(&mut self, base: &str, method: &str,
                         args: [u16; 4], nargs: u8,
                         target: Option<Dest>, line: u32, col: u32) -> Result<Val, Diagnostic> {
        if method != "exceeds" || nargs != 1 {
            return Err(oth_err(line, col, E_OTH_UNSUPPORTED,
                "el único método Othila soportado es tensor.exceeds(umbral)"));
        }
        let (t, own_t) = self.resolve_decision_tensor(base, line, col)?;
        let thrv = self.lower_expr(args[0], None)?;
        let (rthr, own_thr) = self.materialize_r(thrv, line, col)?;
        let rd = self.alloc_r(line, col)?;
        let ltrue = self.new_label();
        let lend = self.new_label();
        ins!(self, 1, "mov R{}, #0", rd);
        ins!(self, 1, "krn.act.if T{}, R{}, L{}", t, rthr, ltrue);
        ins!(self, 1, "jmp L{}", lend);
        self.emit_label(ltrue)?;
        ins!(self, 1, "mov R{}, #1", rd);
        self.emit_label(lend)?;
        if own_thr { self.release_r(rthr); }
        if own_t { self.release_t(t); }
        self.finish_scalar(rd, target, line, col)
    }

    fn lower_cond_jump_false(&mut self, cond: u16, false_label: u32) -> Result<(), Diagnostic> {
        let e = self.ast.exprs[cond as usize];
        let line = e.line; let col = e.col;
        let v = self.lower_expr(cond, None)?;
        let (r, own) = self.materialize_r(v, line, col)?;
        ins!(self, 1, "cmp R{}, #0", r);
        ins!(self, 1, "beq L{}", false_label);
        if own { self.release_r(r); }
        Ok(())
    }
}

// -------------------------------------------------------------------------
// API pública del compilador Hipatia 64 (sin asignación dinámica)
// -------------------------------------------------------------------------

/// Parsea el fuente del usuario y añade las plantillas `prelude::*` que
/// solicite en el mismo AST (sin reservar SRAM ni emitir código por ellas).
fn parse_program_collect<'a>(src: &'a str, ast: &mut Ast<'a>,
                             diags: &mut Diagnostics, collect: bool) -> Result<(), Diagnostic> {
    parse_source(src, ast, true, false, diags, collect)?;
    if ast.import_neural {
        parse_source(PRELUDE_NEURAL, ast, false, true, diags, collect)?;
    }
    if ast.import_geo {
        parse_source(PRELUDE_GEO_QUANTUM, ast, false, true, diags, collect)?;
    }
    Ok(())
}

fn parse_program<'a>(src: &'a str, ast: &mut Ast<'a>) -> Result<(), Diagnostic> {
    let mut diags = Diagnostics::new();
    parse_program_collect(src, ast, &mut diags, false)
}

fn merge_diags(dst: &mut Diagnostics, src: &Diagnostics) {
    for i in 0..src.len {
        dst.push(src.items[i]);
    }
}

fn compile_ast_report<'s, 'b, 'o>(ast: &'b Ast<'s>, profile: QProfile, out: Out<'o>,
                                  collect: bool, diags: &mut Diagnostics)
    -> Result<HisaReport, Diagnostic>
{
    let mut c = Compiler::new(ast, profile, out, collect);
    if let Err(d) = c.compile_entry() {
        if collect { c.diags.push(d); } else { return Err(d); }
    }
    if !c.diags.has_errors() {
        if c.instr_n.saturating_mul(8) > OTH_CODE_RESERVE {
            c.diags.push(oth_err(0, 0, E_OTH_SRAM_OVERFLOW,
                "desbordamiento de SRAM en la región de código Othila (máx 4096 instrucciones)"));
        } else {
            let code_end = OTH_CODE_BASE.saturating_add(c.instr_n.saturating_mul(8));
            let scratch_end = OTH_SCRATCH_BASE.saturating_add(c.scratch_len);
            let weight_end = OTH_DATA_BASE.saturating_add(c.weight_len);
            let sram_used = code_end.max(scratch_end).max(weight_end);
            if sram_used > OTH_SRAM_SIZE
                || weight_end > OTH_SCRATCH_BASE
                || scratch_end > OTH_CODE_BASE
                || code_end > OTH_SRAM_SIZE
            {
                c.diags.push(oth_err(0, 0, E_OTH_SRAM_OVERFLOW,
                    "desbordamiento de SRAM de 2 MiB en la imagen Othila"));
            }
        }
    }
    merge_diags(diags, &c.diags);
    if let Some(e) = c.diags.first_error() {
        return Err(e);
    }
    if !collect && c.diags.has_errors() {
        return Err(c.diags.first_error().unwrap());
    }
    let code_end = OTH_CODE_BASE.saturating_add(c.instr_n.saturating_mul(8));
    let scratch_end = OTH_SCRATCH_BASE.saturating_add(c.scratch_len);
    let weight_end = OTH_DATA_BASE.saturating_add(c.weight_len);
    let sram_used = code_end.max(scratch_end).max(weight_end);
    Ok(HisaReport {
        hisa_bytes: c.out.len as u32,
        cluster: ast.cluster,
        instructions: c.instr_n,
        sram_used,
        weight_bytes: c.weight_len,
        scratch_bytes: c.scratch_len,
        fusions: c.fusion_n,
        barriers: c.barrier_n,
        est_cycles: c.est_cycles,
        qpu_ns: c.qpu_ns,
    })
}

/// Compila un fuente Othila 64 a `.hisa` sobre el búfer prestado por el
/// llamador. Devuelve el informe (con `hisa_bytes` = bytes escritos).
pub fn compile_othila_to_hisa<'a>(src: &'a str, profile: &QProfile, out: &mut [u8])
    -> Result<HisaReport, Diagnostic>
{
    let mut ast = Ast::new();
    parse_program(src, &mut ast)?;
    let mut diags = Diagnostics::new();
    compile_ast_report(&ast, *profile, Out::new(out), false, &mut diags)
}

/// Variante que expone también los diagnósticos no fatales (por ejemplo
/// `W2010` del contrato NoC de 128 B) y los errores en `diags`.
pub fn compile_othila_to_hisa_diags<'a>(src: &'a str, profile: &QProfile, out: &mut [u8],
                                        diags: &mut Diagnostics)
    -> Result<HisaReport, Diagnostic>
{
    let mut ast = Ast::new();
    if let Err(d) = parse_program_collect(src, &mut ast, diags, true) {
        diags.push(d);
        return Err(d);
    }
    compile_ast_report(&ast, *profile, Out::new(out), true, diags)
}

/// Verifica semánticamente un fuente Othila 64 (sintaxis, tipos, privilegios,
/// SRAM, coherencia QPU) sin conservar el `.hisa`; pensado para Hipatia LSP.
pub fn verify_othila(src: &str, profile: &QProfile) -> Result<HisaReport, Diagnostic> {
    let mut ast = Ast::new();
    parse_program(src, &mut ast)?;
    let mut diags = Diagnostics::new();
    compile_ast_report(&ast, *profile, Out::sink(), false, &mut diags)
}

/// Análisis estático completo con todos los diagnósticos acumulados
/// (errores y advertencias). Recuperación básica por sentencia (`;`).
pub fn check_othila(src: &str, profile: &QProfile) -> Diagnostics {
    let mut ast = Ast::new();
    let mut diags = Diagnostics::new();
    let _ = parse_program_collect(src, &mut ast, &mut diags, true);
    if ast.func_len == 0 {
        if !diags.has_errors() {
            diags.push(oth_err(1, 1, E_OTH_SYNTAX, "falta fn main() en Othila 64"));
        }
        return diags;
    }
    let _ = compile_ast_report(&ast, *profile, Out::sink(), true, &mut diags);
    diags
}

/// Recoge el mapa de origen/tipo/ciclos de las sentencias del fuente para
/// hover LSP y herramientas de trazabilidad. No asigna memoria dinámica.
pub fn inspect_othila(src: &str, profile: &QProfile, out: &mut [OthHoverInfo])
    -> Result<usize, Diagnostic>
{
    let mut ast = Ast::new();
    parse_program(src, &mut ast)?;
    let mut c = Compiler::new(&ast, *profile, Out::sink(), false);
    c.compile_entry()?;
    let n = if c.note_len < out.len() { c.note_len } else { out.len() };
    for i in 0..n { out[i] = c.notes[i]; }
    Ok(n)
}

/// Compila un fuente Othila 64 a `.hisa` (en `hisa_out`) y lo ensambla a
/// `.himg` (en `image_out`) reutilizando el ensamblador determinista.
pub fn compile_othila_to_image<'a>(src: &'a str, profile: &QProfile, opt_level: u8,
                                   hisa_out: &mut [u8], image_out: &mut [u8])
    -> Result<CompileReport, Diagnostic>
{
    let mut diags = Diagnostics::new();
    let mut ast = Ast::new();
    parse_program(src, &mut ast)?;
    let hisa = compile_ast_report(&ast, *profile, Out::new(hisa_out), false, &mut diags)?;
    let text = core::str::from_utf8(&hisa_out[..hisa.hisa_bytes as usize])
        .map_err(|_| oth_err(0, 0, E_OTH_SYNTAX, "salida .hisa no UTF-8"))?;
    let asm = assemble(text, profile.name(), opt_level, image_out)?;
    Ok(CompileReport {
        hisa,
        image_words: asm.code_words,
        image_bytes: asm.image_bytes,
        weight_bytes: asm.weight_bytes,
        entry_pc: asm.entry_pc,
        saved_cycles: asm.opt.saved_cycles,
    })
}

/// Igual que `compile_othila_to_image`, pero conserva diagnósticos no fatales.
pub fn compile_othila_to_image_diags<'a>(src: &'a str, profile: &QProfile, opt_level: u8,
                                         hisa_out: &mut [u8], image_out: &mut [u8],
                                         diags: &mut Diagnostics)
    -> Result<CompileReport, Diagnostic>
{
    let mut ast = Ast::new();
    if let Err(d) = parse_program_collect(src, &mut ast, diags, true) {
        diags.push(d);
        return Err(d);
    }
    let hisa = compile_ast_report(&ast, *profile, Out::new(hisa_out), true, diags)?;
    let text = core::str::from_utf8(&hisa_out[..hisa.hisa_bytes as usize])
        .map_err(|_| oth_err(0, 0, E_OTH_SYNTAX, "salida .hisa no UTF-8"))?;
    let asm = match assemble(text, profile.name(), opt_level, image_out) {
        Ok(a) => a,
        Err(d) => { diags.push(d); return Err(d); }
    };
    Ok(CompileReport {
        hisa,
        image_words: asm.code_words,
        image_bytes: asm.image_bytes,
        weight_bytes: asm.weight_bytes,
        entry_pc: asm.entry_pc,
        saved_cycles: asm.opt.saved_cycles,
    })
}

/// Parsea un `.qprf` (o `.qdrv` histórico) desde texto y hace un chequeo de
/// coherencia estático; utilidad compartida por CLI y LSP.
pub fn parse_profile_text(text: &str) -> Result<QProfile, Diagnostic> {
    QProfile::from_str(text).map_err(|e| oth_err(e.line, 1, E_OTH_SYNTAX, e.code))
}

/// Tabla estable de primitivas expuesta para autocompletado y hover de LSP.
pub const PRIMITIVES: &[(&str, &str, &str, u32)] = &[
    ("geo::pyth_norm", "geo.pyth.norm", "norma geométrica 64x64", 128),
    ("geo::pyth_dist", "geo.pyth.dist", "distancia geométrica", 128),
    ("geo::quad", "geo.quad", "forma cuadrática v^T M v", 512),
    ("geo::vec_cross", "geo.vec.cross", "producto vectorial", 128),
    ("math::fft", "math.fft", "FFT2D 64x64", 4096),
    ("math::cordic", "math.cordic", "CORDIC complejo", 64),
    ("bio::align", "bio.align", "alineamiento biológico", 2048),
    ("qpu::topo", "qpu.topo", "reconfigura topología QPU", 0),
    ("qpu::gate", "qpu.gate.*", "puerta lógica QPU", 0),
    ("qpu::meas", "qpu.meas", "medición QPU", 0),
    ("noc::send", "noc.tx", "envío de trama NoC", 32),
    ("mmu::seal", "mmu.seal", "sellado/aislamiento MMU (C3)", 32),
    ("clk::gate", "clk.gate", "compuerta de reloj (C3)", 8),
    ("hw::telem_read", "telem.rd", "lectura de telemetría", 8),
    ("hw::bios_mask", "telem.rd(sel=1)+ld64", "máscara BIOS discovery", 1),
];

/// Devuelve el nombre legible de un código de diagnóstico Othila/Hipatia.
pub fn othila_code_name(code: u16) -> &'static str {
    match code {
        E_OTH_SYNTAX => "sintaxis Othila",
        E_OTH_TYPE => "tipo Othila",
        E_OTH_PRIVILEGE => "privilegio C3",
        E_OTH_SRAM_OVERFLOW => "overflow SRAM 2 MiB",
        E_OTH_COHERENCE => "exceso COHERENCE_NS",
        E_OTH_LIMIT => "límite de compilador",
        E_OTH_UNSUPPORTED => "no soportado",
        W_OTH_NOC_CONTRACT => "contrato NoC 128 B",
        _ => "error",
    }
}
