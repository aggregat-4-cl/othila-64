//! Ensamblador LL(1) en dos pasadas con diagnósticos estructurados.
//! Sin asignaciones dinámicas: todas las tablas son arreglos fijos.

use crate::diag::*;
use crate::isa::*;
use crate::algebraic_opt::{optimize_words, OptStats};

pub const DEFAULT_CODE_BASE: u64 = 0x0018_0000;
const MAX_CODE_WORDS: usize = 4096;
const MAX_LABELS: usize = 256;
const MAX_WEIGHT_BYTES: usize = 65536;
const MAX_OPERANDS: usize = 6;

pub const HIMG_HEADER_SIZE: usize = 80;
pub const HIMG_VERSION: u16 = 1;
pub const IMG_MAGIC: &[u8; 4] = b"HOLL";
pub const RO_SECTION_MAGIC: &[u8; 10] = b"RO_WEIGHTS";

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AssembleReport {
    pub code_words: u32,
    pub weight_bytes: u32,
    pub entry_pc: u64,
    pub code_base: u64,
    pub weight_addr: u64,
    pub opt: OptStats,
    pub image_bytes: u32,
}

#[derive(Copy, Clone)]
struct LabelDef<'a> { name: &'a str, addr: u64 }

struct LabelTable<'a> { items: [Option<LabelDef<'a>>; MAX_LABELS], len: usize }

impl<'a> LabelTable<'a> {
    fn new() -> Self { Self { items: [None; MAX_LABELS], len: 0 } }
    fn insert(&mut self, name: &'a str, addr: u64, line: u32) -> Result<(), Diagnostic> {
        if self.find(name).is_some() {
            return Err(Diagnostic::error(line, 1, E_LABEL_DUP, "etiqueta duplicada"));
        }
        if self.len >= MAX_LABELS {
            return Err(Diagnostic::error(line, 1, E_LIMIT, "demasiadas etiquetas"));
        }
        self.items[self.len] = Some(LabelDef { name, addr });
        self.len += 1;
        Ok(())
    }
    fn find(&self, name: &str) -> Option<u64> {
        for i in 0..self.len {
            if let Some(l) = self.items[i] { if l.name == name { return Some(l.addr); } }
        }
        None
    }
}

fn trim_comment(line: &str) -> &str {
    match line.find(';') { Some(p) => line[..p].trim(), None => line.trim() }
}

fn split_leading_label(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b':' {
            if i == 0 { return None; }
            return Some((&s[..i], s[i + 1..].trim()));
        }
        if c == b' ' || c == b'\t' || c == b'[' || c == b',' { return None; }
        i += 1;
    }
    None
}

fn parse_num_u64(s: &str) -> Option<u64> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if h.is_empty() { return None; }
        u64::from_str_radix(h, 16).ok()
    } else if s.is_empty() { None } else { s.parse::<u64>().ok() }
}

fn parse_signed(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Some(neg) = s.strip_prefix('-') {
        parse_num_u64(neg).and_then(|v| i64::try_from(v).ok()).map(|v| -v)
    } else if let Some(pos) = s.strip_prefix('+') {
        parse_num_u64(pos).and_then(|v| i64::try_from(v).ok())
    } else {
        parse_num_u64(s).and_then(|v| i64::try_from(v).ok())
    }
}

fn strip_ci_prefix<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() < prefix.len() { return None; }
    if s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes()) {
        Some(&s[prefix.len()..])
    } else { None }
}

fn parse_r(tok: &str) -> Option<u8> {
    let rest = strip_ci_prefix(tok.trim(), "R")?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) { return None; }
    let n: u8 = rest.parse().ok()?;
    if n < 16 { Some(n) } else { None }
}
fn parse_sp(tok: &str) -> Option<u8> {
    let rest = strip_ci_prefix(tok.trim(), "SP")?;
    let n: u8 = rest.parse().ok()?;
    if !rest.is_empty() && n < 8 { Some(n) } else { None }
}
fn parse_t(tok: &str) -> Option<u8> {
    let rest = strip_ci_prefix(tok.trim(), "T")?;
    let n: u8 = rest.parse().ok()?;
    if !rest.is_empty() && n < 8 { Some(n) } else { None }
}
fn parse_acc(tok: &str) -> Option<u8> {
    let rest = strip_ci_prefix(tok.trim(), "ACC")?;
    let n: u8 = rest.parse().ok()?;
    if !rest.is_empty() && n < 4 { Some(n) } else { None }
}
fn parse_c(tok: &str) -> Option<u8> {
    let t = tok.trim();
    if t.eq_ignore_ascii_case("C_QPU") { return Some(4); }
    let rest = strip_ci_prefix(t, "C")?;
    let n: u8 = rest.parse().ok()?;
    if !rest.is_empty() && n < 4 { Some(n) } else { None }
}
fn parse_q(tok: &str) -> Option<u8> {
    let rest = strip_ci_prefix(tok.trim(), "Q")?;
    let n: u8 = rest.parse().ok()?;
    if !rest.is_empty() && n < 8 { Some(n) } else { None }
}
fn rcode(n: u8) -> u8 { n & 0x0F }
fn spcode(n: u8) -> u8 { 0x10 | (n & 7) }
fn tcode(n: u8) -> u8 { 0x18 | (n & 7) }
fn acccode(n: u8) -> u8 { 0x20 | (n & 3) }
fn ccode(n: u8) -> u8 { 0x30 | (n & 3) }

fn parse_imm_i64(tok: &str) -> Option<i64> {
    let rest = tok.trim().strip_prefix('#')?;
    parse_signed(rest)
}
fn parse_imm_u32(tok: &str) -> Option<u32> {
    let v = parse_imm_i64(tok)?;
    if v < 0 || v > 0x1FFF_FFFF { None } else { Some(v as u32) }
}
fn imm29(v: i64) -> u32 { (v as u64 & 0x1FFF_FFFF) as u32 }

fn split_operands<'a>(s: &'a str, out: &mut [&'a str; MAX_OPERANDS]) -> Result<usize, &'static str> {
    let mut n = 0usize;
    let mut start = 0usize;
    let mut depth = 0i32;
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'[' => depth += 1,
            b']' => { depth -= 1; if depth < 0 { return Err("corchete desbalanceado"); } }
            b',' if depth == 0 => {
                if n >= MAX_OPERANDS { return Err("demasiados operandos"); }
                let part = s[start..i].trim();
                if part.is_empty() { return Err("operando vacío"); }
                out[n] = part; n += 1; start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if depth != 0 { return Err("corchete sin cerrar"); }
    let part = s[start..].trim();
    if !part.is_empty() {
        if n >= MAX_OPERANDS { return Err("demasiados operandos"); }
        out[n] = part; n += 1;
    } else if s.trim().is_empty() { return Ok(0); } else { return Err("operando vacío"); }
    Ok(n)
}

fn parse_mem(tok: &str) -> Option<(u8, u32)> {
    let t = tok.trim();
    let inner = t.strip_prefix('[')?.strip_suffix(']')?.trim();
    let comma = inner.find(',');
    match comma {
        Some(p) => {
            let base = parse_sp(inner[..p].trim())?;
            let off = parse_imm_u32(inner[p + 1..].trim())?;
            Some((base, off))
        }
        None => Some((parse_sp(inner)?, 0)),
    }
}

fn dtype_from(tok: &str) -> Option<DType> {
    match tok {
        "fp8" => Some(DType::Fp8), "i8" => Some(DType::I8), "i4" => Some(DType::I4),
        "t2" => Some(DType::T2), "ci8" => Some(DType::Ci8), "cfp16" => Some(DType::Cfp16),
        _ => None,
    }
}
fn act_from(tok: &str) -> Option<Act> {
    match tok {
        "relu" => Some(Act::RELU), "silu" => Some(Act::SILU), "gelu" => Some(Act::GELU),
        _ => None,
    }
}
fn norm_from(tok: &str) -> Option<Norm> {
    match tok { "rms" => Some(Norm::RMS), "ln" => Some(Norm::LN), _ => None }
}

fn dot_tokens<'a>(suffix: &'a str, out: &mut [&'a str; 8]) -> Result<usize, &'static str> {
    if suffix.is_empty() { return Ok(0); }
    let rest = suffix.strip_prefix('.').ok_or("sufijo sin punto")?;
    let mut n = 0usize;
    for part in rest.split('.') {
        if part.is_empty() { return Err("modificador vacío"); }
        if n >= out.len() { return Err("demasiados modificadores"); }
        out[n] = part; n += 1;
    }
    Ok(n)
}

fn need_ops(ops: &[&str], n: usize, line: u32) -> Result<(), Diagnostic> {
    if ops.len() != n {
        Err(Diagnostic::error(line, 1, E_OPERAND, "número de operandos incorrecto"))
    } else { Ok(()) }
}
fn bad(line: u32, code: u16, msg: &'static str) -> Diagnostic {
    Diagnostic::error(line, 1, code, msg)
}

/// Parsea y codifica una instrucción ya sin etiqueta inicial.
fn encode_instruction<'a>(mnem: &str, rest: &'a str, addr: u64, labels: &LabelTable<'a>,
                          line: u32, control: &mut bool) -> Result<u64, Diagnostic> {
    let mut ops: [&str; MAX_OPERANDS] = [""; MAX_OPERANDS];
    let n = split_operands(rest, &mut ops).map_err(|m| bad(line, E_SYNTAX, m))?;
    let ops = &ops[..n];
    let mut ins = Instruction::new(Opcode::Nop);

    // --- Escalar ---------------------------------------------------------
    if mnem == "nop" { need_ops(ops, 0, line)?; ins.opcode = Some(Opcode::Nop); return Ok(encode(&ins)); }
    if mnem == "iret" { ins.opcode = Some(Opcode::Iret); return Ok(encode(&ins)); }
    if mnem == "halt" { ins.opcode = Some(Opcode::Halt); return Ok(encode(&ins)); }
    if mnem == "sync.mem" { need_ops(ops, 0, line)?; ins.opcode = Some(Opcode::SyncMem); return Ok(encode(&ins)); }
    if mnem == "sync.sys" { need_ops(ops, 0, line)?; ins.opcode = Some(Opcode::SyncSys); return Ok(encode(&ins)); }
    if mnem == "sync.noc" { need_ops(ops, 0, line)?; ins.opcode = Some(Opcode::SyncNoc); return Ok(encode(&ins)); }
    if mnem == "qpu.sync" { need_ops(ops, 0, line)?; ins.opcode = Some(Opcode::QpuSync); return Ok(encode(&ins)); }

    if mnem == "mov" {
        need_ops(ops, 2, line)?;
        let dst_sp = parse_sp(ops[0]);
        let dst_r = parse_r(ops[0]);
        if dst_sp.is_none() && dst_r.is_none() { return Err(bad(line, E_REGISTER, "destino de mov inválido")); }
        ins.opcode = Some(Opcode::Mov);
        ins.dst = if let Some(sp) = dst_sp { spcode(sp) } else { rcode(dst_r.unwrap()) };
        if ops[1].starts_with('#') {
            ins.src2 = 0x3F;
            ins.imm = parse_imm_u32(ops[1]).ok_or_else(|| bad(line, E_IMMEDIATE, "inmediato fuera de rango"))?;
        } else if let Some(rs) = parse_r(ops[1]) {
            ins.src1 = rcode(rs);
        } else if let Some(ss) = parse_sp(ops[1]) {
            ins.src1 = spcode(ss);
        } else if let Some(cs) = parse_c(ops[1]) {
            if dst_sp.is_some() { return Err(bad(line, E_REGISTER, "mov SP no acepta C")); }
            ins.src1 = if cs == 4 { 0x04 } else { ccode(cs) };
        } else { return Err(bad(line, E_REGISTER, "fuente de mov inválida")); }
        return Ok(encode(&ins));
    }
    if mnem == "add" || mnem == "sub" {
        need_ops(ops, 3, line)?;
        let rd = parse_r(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Rd inválido"))?;
        let ra = parse_r(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ra inválido"))?;
        ins.opcode = Some(if mnem == "add" { Opcode::Add } else { Opcode::Sub });
        ins.dst = rcode(rd); ins.src1 = rcode(ra);
        if ops[2].starts_with('#') {
            ins.src2 = 0x3F;
            ins.imm = parse_imm_u32(ops[2]).ok_or_else(|| bad(line, E_IMMEDIATE, "inmediato fuera de rango"))?;
        } else {
            ins.src2 = rcode(parse_r(ops[2]).ok_or_else(|| bad(line, E_REGISTER, "Rb inválido"))?);
        }
        return Ok(encode(&ins));
    }
    if mnem == "cmp" {
        need_ops(ops, 2, line)?;
        let ra = parse_r(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Ra inválido"))?;
        ins.opcode = Some(Opcode::Cmp); ins.src1 = rcode(ra);
        if ops[1].starts_with('#') {
            ins.src2 = 0x3F;
            ins.imm = parse_imm_u32(ops[1]).ok_or_else(|| bad(line, E_IMMEDIATE, "inmediato fuera de rango"))?;
        } else { ins.src2 = rcode(parse_r(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Rb inválido"))?); }
        return Ok(encode(&ins));
    }
    if mnem == "jmp" || mnem == "beq" || mnem == "bne" {
        need_ops(ops, 1, line)?;
        *control = true;
        let target = labels.find(ops[0]).ok_or_else(|| bad(line, E_LABEL_UNDEF, "etiqueta no definida"))?;
        let off = (target as i64 - (addr as i64 + 8)) / 8;
        if off < -(1i64 << 28) || off >= (1i64 << 28) {
            return Err(bad(line, E_IMMEDIATE, "desplazamiento de salto fuera de rango"));
        }
        ins.opcode = Some(match mnem { "jmp" => Opcode::Jmp, "beq" => Opcode::Beq, _ => Opcode::Bne });
        ins.imm = imm29(off);
        return Ok(encode(&ins));
    }
    if mnem == "ld64" {
        need_ops(ops, 2, line)?;
        let rd = parse_r(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Rd inválido"))?;
        let (sp, off) = parse_mem(ops[1]).ok_or_else(|| bad(line, E_OPERAND, "memoria inválida"))?;
        ins.opcode = Some(Opcode::Ld64); ins.dst = rcode(rd); ins.src1 = spcode(sp); ins.imm = off;
        return Ok(encode(&ins));
    }
    if mnem == "st64" {
        need_ops(ops, 2, line)?;
        let (sp, off) = parse_mem(ops[0]).ok_or_else(|| bad(line, E_OPERAND, "memoria inválida"))?;
        let rs = parse_r(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Rs inválido"))?;
        ins.opcode = Some(Opcode::St64); ins.dst = spcode(sp); ins.src1 = rcode(rs); ins.imm = off;
        return Ok(encode(&ins));
    }

    // --- Tensorial -------------------------------------------------------
    if let Some(sfx) = mnem.strip_prefix("dma.pref") {
        if !sfx.is_empty() { return Err(bad(line, E_MNEMONIC, "dma.pref no admite modificadores")); }
        need_ops(ops, 3, line)?;
        let (sp, off) = parse_mem(ops[0]).ok_or_else(|| bad(line, E_OPERAND, "memoria inválida"))?;
        let rg = parse_r(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Rglobal inválido"))?;
        let rl = parse_r(ops[2]).ok_or_else(|| bad(line, E_REGISTER, "Rlen inválido"))?;
        ins.opcode = Some(Opcode::DmaPref); ins.dst = spcode(sp); ins.src1 = rcode(rg);
        ins.src2 = rcode(rl); ins.imm = off;
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("tload") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        if mn != 1 { return Err(bad(line, E_MNEMONIC, "tload exige exactamente un DTYPE")); }
        let dt = dtype_from(mt[0]).ok_or_else(|| bad(line, E_MNEMONIC, "DTYPE inválido"))?;
        need_ops(ops, 2, line)?;
        let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
        let (sp, off) = parse_mem(ops[1]).ok_or_else(|| bad(line, E_OPERAND, "memoria inválida"))?;
        ins.opcode = Some(Opcode::Tload); ins.dtype = dt; ins.dst = tcode(td);
        ins.src1 = spcode(sp); ins.imm = off;
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("tstore") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        if mn != 1 { return Err(bad(line, E_MNEMONIC, "tstore exige exactamente un DTYPE")); }
        let dt = dtype_from(mt[0]).ok_or_else(|| bad(line, E_MNEMONIC, "DTYPE inválido"))?;
        need_ops(ops, 2, line)?;
        let (sp, off) = parse_mem(ops[0]).ok_or_else(|| bad(line, E_OPERAND, "memoria inválida"))?;
        let ts = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ts inválido"))?;
        ins.opcode = Some(Opcode::Tstore); ins.dtype = dt; ins.dst = spcode(sp);
        ins.src1 = tcode(ts); ins.imm = off;
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("sys.mmul") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        if mn != 1 { return Err(bad(line, E_MNEMONIC, "sys.mmul exige un DTYPE")); }
        let dt = dtype_from(mt[0]).ok_or_else(|| bad(line, E_MNEMONIC, "DTYPE inválido"))?;
        need_ops(ops, 3, line)?;
        let dst = if let Some(t) = parse_t(ops[0]) { tcode(t) }
            else if let Some(a) = parse_acc(ops[0]) { acccode(a) }
            else { return Err(bad(line, E_REGISTER, "destino tensorial/ACC inválido")); };
        let ta = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ta inválido"))?;
        let tb = parse_t(ops[2]).ok_or_else(|| bad(line, E_REGISTER, "Tb inválido"))?;
        ins.opcode = Some(Opcode::SysMmul); ins.dtype = dt; ins.dst = dst;
        ins.src1 = tcode(ta); ins.src2 = tcode(tb);
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("sys.fused") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        let mut dt: Option<DType> = None; let mut act: Option<Act> = None; let mut norm: Option<Norm> = None;
        for k in 0..mn {
            if let Some(d) = dtype_from(mt[k]) {
                if dt.is_some() { return Err(bad(line, E_MNEMONIC, "DTYPE duplicado")); }
                dt = Some(d);
            } else if let Some(a) = act_from(mt[k]) {
                if act.is_some() { return Err(bad(line, E_MNEMONIC, "ACT duplicado")); }
                act = Some(a);
            } else if let Some(r) = norm_from(mt[k]) {
                if norm.is_some() { return Err(bad(line, E_MNEMONIC, "NORM duplicado")); }
                norm = Some(r);
            } else { return Err(bad(line, E_MNEMONIC, "modificador de sys.fused inválido")); }
        }
        let dt = dt.ok_or_else(|| bad(line, E_MNEMONIC, "sys.fused exige DTYPE"))?;
        need_ops(ops, 3, line)?;
        let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
        let ta = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ta inválido"))?;
        let tb = parse_t(ops[2]).ok_or_else(|| bad(line, E_REGISTER, "Tb inválido"))?;
        ins.opcode = Some(Opcode::SysFused); ins.dtype = dt;
        ins.act = act.unwrap_or(Act::NONE); ins.norm = norm.unwrap_or(Norm::NONE);
        ins.dst = tcode(td); ins.src1 = tcode(ta); ins.src2 = tcode(tb);
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("sys.attn") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        if mn != 1 { return Err(bad(line, E_MNEMONIC, "sys.attn exige un DTYPE")); }
        let dt = dtype_from(mt[0]).ok_or_else(|| bad(line, E_MNEMONIC, "DTYPE inválido"))?;
        need_ops(ops, 3, line)?;
        let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
        let tq = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Tq inválido"))?;
        let tk = parse_t(ops[2]).ok_or_else(|| bad(line, E_REGISTER, "Tk inválido"))?;
        ins.opcode = Some(Opcode::SysAttn); ins.dtype = dt; ins.dst = tcode(td);
        ins.src1 = tcode(tq); ins.src2 = tcode(tk);
        return Ok(encode(&ins));
    }

    // --- Sistémico -------------------------------------------------------
    if mnem == "noc.tx" {
        need_ops(ops, 2, line)?;
        let c = parse_c(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Cdest inválido"))?;
        let (sp, off) = parse_mem(ops[1]).ok_or_else(|| bad(line, E_OPERAND, "memoria inválida"))?;
        ins.opcode = Some(Opcode::NocTx); ins.dst = if c == 4 { 0x04 } else { ccode(c) };
        ins.src1 = spcode(sp); ins.imm = off;
        return Ok(encode(&ins));
    }
    if mnem == "noc.rx" {
        need_ops(ops, 2, line)?;
        let (sp, off) = parse_mem(ops[0]).ok_or_else(|| bad(line, E_OPERAND, "memoria inválida"))?;
        let c = parse_c(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Csrc inválido"))?;
        ins.opcode = Some(Opcode::NocRx); ins.dst = spcode(sp);
        ins.src1 = if c == 4 { 0x04 } else { ccode(c) }; ins.imm = off;
        return Ok(encode(&ins));
    }
    if mnem == "telem.rd" {
        need_ops(ops, 2, line)?;
        let (sp, off) = parse_mem(ops[0]).ok_or_else(|| bad(line, E_OPERAND, "memoria inválida"))?;
        let rs = parse_r(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Rsel inválido"))?;
        ins.opcode = Some(Opcode::TelemRd); ins.dst = spcode(sp); ins.src1 = rcode(rs); ins.imm = off;
        return Ok(encode(&ins));
    }
    if mnem == "krn.act.if" {
        need_ops(ops, 3, line)?;
        *control = true;
        let tn = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Tn inválido"))?;
        let rt = parse_r(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Rthr inválido"))?;
        let target = labels.find(ops[2]).ok_or_else(|| bad(line, E_LABEL_UNDEF, "etiqueta no definida"))?;
        let off = (target as i64 - (addr as i64 + 8)) / 8;
        if off < -(1i64 << 28) || off >= (1i64 << 28) {
            return Err(bad(line, E_IMMEDIATE, "desplazamiento de krn.act.if fuera de rango"));
        }
        ins.opcode = Some(Opcode::KrnActIf); ins.dst = tcode(tn); ins.src1 = rcode(rt); ins.imm = imm29(off);
        return Ok(encode(&ins));
    }
    if mnem == "mmu.seal" {
        need_ops(ops, 2, line)?;
        let (sp, off) = parse_mem(ops[0]).ok_or_else(|| bad(line, E_OPERAND, "memoria inválida"))?;
        let rp = parse_r(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Rpolicy inválido"))?;
        ins.opcode = Some(Opcode::MmuSeal); ins.dst = spcode(sp); ins.src1 = rcode(rp); ins.imm = off;
        return Ok(encode(&ins));
    }
    if mnem == "clk.gate" {
        need_ops(ops, 2, line)?;
        let c = parse_c(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Cx inválido"))?;
        let rm = parse_r(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Rmask inválido"))?;
        ins.opcode = Some(Opcode::ClkGate); ins.dst = if c == 4 { 0x04 } else { ccode(c) };
        ins.src1 = rcode(rm);
        return Ok(encode(&ins));
    }

    // --- Dominio QPU -----------------------------------------------------
    if mnem == "qpu.topo" {
        need_ops(ops, 2, line)?;
        let (sp, off) = parse_mem(ops[0]).ok_or_else(|| bad(line, E_OPERAND, "memoria inválida"))?;
        let rc = parse_r(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Rcfg inválido"))?;
        ins.opcode = Some(Opcode::QpuTopo); ins.dst = spcode(sp); ins.src1 = rcode(rc); ins.imm = off;
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("qpu.gate") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        if mn != 1 { return Err(bad(line, E_MNEMONIC, "qpu.gate exige una puerta")); }
        let gate = mt[0];
        ins.opcode = Some(Opcode::QpuGate);
        if gate == "rx" || gate == "ry" || gate == "rz" {
            need_ops(ops, 2, line)?;
            let q = parse_q(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "qubit inválido"))?;
            let ang = parse_imm_i64(ops[1]).ok_or_else(|| bad(line, E_IMMEDIATE, "ángulo inválido"))?;
            ins.act = match gate { "rx" => Act::RX, "ry" => Act::RY, _ => Act::RZ };
            ins.dst = q; ins.src1 = 0; ins.imm = imm29(ang);
        } else if gate == "h" {
            need_ops(ops, 1, line)?;
            ins.act = Act::H;
            ins.dst = parse_q(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "qubit inválido"))?;
        } else if gate == "cnot" || gate == "cz" {
            need_ops(ops, 2, line)?;
            ins.act = if gate == "cnot" { Act::CNOT } else { Act::CZ };
            ins.dst = parse_q(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "qubit de control inválido"))?;
            ins.src1 = parse_q(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "qubit objetivo inválido"))?;
        } else if gate == "phase" {
            need_ops(ops, 3, line)?;
            ins.act = Act::PHASE;
            ins.dst = parse_q(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "qubit 0 inválido"))?;
            ins.src1 = parse_q(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "qubit 1 inválido"))?;
            ins.imm = imm29(parse_imm_i64(ops[2]).ok_or_else(|| bad(line, E_IMMEDIATE, "ángulo inválido"))?);
        } else { return Err(bad(line, E_MNEMONIC, "puerta QPU desconocida")); }
        return Ok(encode(&ins));
    }
    if mnem == "qpu.meas" {
        need_ops(ops, 2, line)?;
        let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
        let rm = parse_r(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Rmask inválido"))?;
        ins.opcode = Some(Opcode::QpuMeas); ins.dst = tcode(td); ins.src1 = rcode(rm);
        return Ok(encode(&ins));
    }

    // --- Supercálculo, biología y geometría ------------------------------
    if let Some(sfx) = mnem.strip_prefix("math.fft") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        let mut dt = DType::Cfp16;
        if mn > 1 { return Err(bad(line, E_MNEMONIC, "math.fft admite un DTYPE")); }
        if mn == 1 { dt = dtype_from(mt[0]).ok_or_else(|| bad(line, E_MNEMONIC, "DTYPE inválido"))?; }
        if !dt.is_complex() { return Err(bad(line, E_MNEMONIC, "math.fft exige .ci8 o .cfp16")); }
        need_ops(ops, 2, line)?;
        let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
        let ts = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ts inválido"))?;
        ins = Instruction::new(Opcode::MathFft); ins.dtype = dt; ins.dst = tcode(td); ins.src1 = tcode(ts);
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("math.cordic") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        let mut dt = DType::Cfp16; let mut hyp = false; let mut got_dt = false;
        for k in 0..mn {
            if let Some(d) = dtype_from(mt[k]) { if got_dt { return Err(bad(line, E_MNEMONIC, "DTYPE duplicado")); } dt = d; got_dt = true; }
            else if mt[k] == "hyp" { hyp = true; }
            else if mt[k] == "circ" { hyp = false; }
            else { return Err(bad(line, E_MNEMONIC, "modificador de math.cordic inválido")); }
        }
        need_ops(ops, 3, line)?;
        let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
        let ts = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ts inválido"))?;
        let rt = parse_r(ops[2]).ok_or_else(|| bad(line, E_REGISTER, "Rtheta inválido"))?;
        ins = Instruction::new(Opcode::MathCordic); ins.dtype = dt; ins.act = Act(if hyp { 1 } else { 0 });
        ins.dst = tcode(td); ins.src1 = tcode(ts); ins.src2 = rcode(rt);
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("math.pde") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        let mut dt = DType::Fp8; let mut mode = 0u8;
        for k in 0..mn {
            if mt[k] == "lap" { mode = 1; }
            else if mt[k] == "grad" { mode = 2; }
            else if let Some(d) = dtype_from(mt[k]) { dt = d; }
            else { return Err(bad(line, E_MNEMONIC, "modificador de math.pde inválido")); }
        }
        if mode == 0 { return Err(bad(line, E_MNEMONIC, "math.pde exige .lap o .grad")); }
        need_ops(ops, 2, line)?;
        let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
        let (sp, off) = parse_mem(ops[1]).ok_or_else(|| bad(line, E_OPERAND, "memoria inválida"))?;
        ins = Instruction::new(Opcode::MathPde); ins.dtype = dt; ins.act = Act(mode);
        ins.dst = tcode(td); ins.src1 = spcode(sp); ins.imm = off;
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("qpu.contract") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        let mut dt = DType::Cfp16;
        if mn == 1 { dt = dtype_from(mt[0]).ok_or_else(|| bad(line, E_MNEMONIC, "DTYPE inválido"))?; }
        else if mn > 1 { return Err(bad(line, E_MNEMONIC, "qpu.contract admite un DTYPE")); }
        need_ops(ops, 3, line)?;
        let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
        let ta = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ta inválido"))?;
        let tb = parse_t(ops[2]).ok_or_else(|| bad(line, E_REGISTER, "Tb inválido"))?;
        ins = Instruction::new(Opcode::QpuContract); ins.dtype = dt; ins.dst = tcode(td);
        ins.src1 = tcode(ta); ins.src2 = tcode(tb);
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("bio.align") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        let mut dt = DType::I8;
        if mn == 1 { dt = dtype_from(mt[0]).ok_or_else(|| bad(line, E_MNEMONIC, "DTYPE inválido"))?; }
        else if mn > 1 { return Err(bad(line, E_MNEMONIC, "bio.align admite un DTYPE")); }
        need_ops(ops, 3, line)?;
        let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
        let ta = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ta inválido"))?;
        let tb = parse_t(ops[2]).ok_or_else(|| bad(line, E_REGISTER, "Tb inválido"))?;
        ins = Instruction::new(Opcode::BioAlign); ins.dtype = dt; ins.dst = tcode(td);
        ins.src1 = tcode(ta); ins.src2 = tcode(tb);
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("bio.stoch") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        let mut dt = DType::Cfp16;
        if mn == 1 { dt = dtype_from(mt[0]).ok_or_else(|| bad(line, E_MNEMONIC, "DTYPE inválido"))?; }
        else if mn > 1 { return Err(bad(line, E_MNEMONIC, "bio.stoch admite un DTYPE")); }
        need_ops(ops, 3, line)?;
        let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
        let ts = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ts inválido"))?;
        let rs = parse_r(ops[2]).ok_or_else(|| bad(line, E_REGISTER, "Rseed inválido"))?;
        ins = Instruction::new(Opcode::BioStoch); ins.dtype = dt; ins.dst = tcode(td);
        ins.src1 = tcode(ts); ins.src2 = rcode(rs);
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("geo.pyth") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        let mut mode = 0u8;
        if mn == 1 {
            mode = match mt[0] { "norm" => 0, "dist" => 1, "hyp" => 2, _ => return Err(bad(line, E_MNEMONIC, "modo de geo.pyth inválido")) };
        } else if mn > 1 { return Err(bad(line, E_MNEMONIC, "demasiados modificadores en geo.pyth")); }
        if mode == 0 {
            need_ops(ops, 2, line)?;
            let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
            let ta = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ta inválido"))?;
            ins = Instruction::new(Opcode::GeoPyth); ins.act = Act(0); ins.dst = tcode(td); ins.src1 = tcode(ta);
        } else {
            need_ops(ops, 3, line)?;
            let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
            let ta = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ta inválido"))?;
            let tb = parse_t(ops[2]).ok_or_else(|| bad(line, E_REGISTER, "Tb inválido"))?;
            ins = Instruction::new(Opcode::GeoPyth); ins.act = Act(mode); ins.dst = tcode(td);
            ins.src1 = tcode(ta); ins.src2 = tcode(tb);
        }
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("geo.vec") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        if mn != 1 { return Err(bad(line, E_MNEMONIC, "geo.vec exige .cross/.wedge/.quat/.bloch")); }
        let (mode, nops) = match mt[0] { "cross" => (1u8, 3), "wedge" => (2, 3), "quat" => (3, 3), "bloch" => (4, 2), _ => return Err(bad(line, E_MNEMONIC, "modo de geo.vec inválido")) };
        need_ops(ops, nops, line)?;
        let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
        let ta = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ta inválido"))?;
        let tb = if nops == 3 { tcode(parse_t(ops[2]).ok_or_else(|| bad(line, E_REGISTER, "Tb inválido"))?) } else { 0 };
        ins = Instruction::new(Opcode::GeoVec); ins.act = Act(mode); ins.dst = tcode(td);
        ins.src1 = tcode(ta); ins.src2 = tb;
        return Ok(encode(&ins));
    }
    if mnem == "geo.quad" {
        need_ops(ops, 3, line)?;
        let da = parse_acc(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "ACCk inválido"))?;
        let ta = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ta inválido"))?;
        let tb = parse_t(ops[2]).ok_or_else(|| bad(line, E_REGISTER, "Tb inválido"))?;
        ins = Instruction::new(Opcode::GeoQuad); ins.dst = acccode(da);
        ins.src1 = tcode(ta); ins.src2 = tcode(tb);
        return Ok(encode(&ins));
    }
    if let Some(sfx) = mnem.strip_prefix("geo.proj") {
        let mut mt = [""; 8]; let mn = dot_tokens(sfx, &mut mt).map_err(|m| bad(line, E_MNEMONIC, m))?;
        if mn != 1 { return Err(bad(line, E_MNEMONIC, "geo.proj exige .ortho o .stereo")); }
        let (mode, nops) = match mt[0] { "ortho" => (1u8, 3), "stereo" => (2, 2), _ => return Err(bad(line, E_MNEMONIC, "modo de geo.proj inválido")) };
        need_ops(ops, nops, line)?;
        let td = parse_t(ops[0]).ok_or_else(|| bad(line, E_REGISTER, "Td inválido"))?;
        let ta = parse_t(ops[1]).ok_or_else(|| bad(line, E_REGISTER, "Ta inválido"))?;
        let tb = if nops == 3 { tcode(parse_t(ops[2]).ok_or_else(|| bad(line, E_REGISTER, "Tb inválido"))?) } else { 0 };
        ins = Instruction::new(Opcode::GeoProj); ins.act = Act(mode); ins.dst = tcode(td);
        ins.src1 = tcode(ta); ins.src2 = tb;
        return Ok(encode(&ins));
    }
    Err(Diagnostic::error(line, 1, E_MNEMONIC, "mnemónico desconocido"))
}

fn split_first_word(s: &str) -> (&str, &str) {
    let t = s.trim_start();
    match t.find(char::is_whitespace) {
        Some(p) => (&t[..p], t[p..].trim_start()),
        None => (t, ""),
    }
}

fn valid_label_name(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'), b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10), _ => None,
    }
}

fn parse_hex64_bytes(tok: &str, line: u32) -> Result<[u8; 32], Diagnostic> {
    let h = tok.strip_prefix("0x").or_else(|| tok.strip_prefix("0X"))
        .ok_or_else(|| bad(line, E_DIRECTIVE, ".i4row exige 0x + 64 dígitos hex"))?;
    if h.len() != 64 { return Err(bad(line, E_DIRECTIVE, ".i4row exige exactamente 64 dígitos hex")); }
    let mut out = [0u8; 32];
    let bytes = h.as_bytes();
    let mut i = 0usize;
    while i < 32 {
        let hi = hex_nibble(bytes[2 * i]).ok_or_else(|| bad(line, E_DIRECTIVE, "dígito hex inválido"))?;
        let lo = hex_nibble(bytes[2 * i + 1]).ok_or_else(|| bad(line, E_DIRECTIVE, "dígito hex inválido"))?;
        out[i] = (hi << 4) | lo;
        i += 1;
    }
    Ok(out)
}

/// Ensambla un fuente canónico `.hisa` en una imagen `.himg` en `out`.
/// `opt_level` 0 = sin optimización; 1 = reordenamiento conmutativo seguro
/// (solo en programas sin control de flujo, para preservar offsets).
pub fn assemble(source: &str, profile: &str, opt_level: u8, out: &mut [u8])
    -> Result<AssembleReport, Diagnostic>
{
    let mut labels = LabelTable::new();
    let mut pc: u64 = DEFAULT_CODE_BASE;
    let mut code_base: Option<u64> = None;
    let mut code_end: u64 = 0;
    let mut weight_base: Option<u64> = None;
    let mut weight_len: usize = 0;
    let mut has_control = false;

    // ---------------- Pasada 1: etiquetas y tamaño de secciones ----------
    let mut line_no = 0u32;
    for raw in source.lines() {
        line_no += 1;
        let mut body = trim_comment(raw);
        if body.is_empty() { continue; }
        loop {
            if let Some((name, rest)) = split_leading_label(body) {
                if !valid_label_name(name) {
                    return Err(bad(line_no, E_SYNTAX, "nombre de etiqueta inválido"));
                }
                labels.insert(name, pc, line_no)?;
                body = rest.trim();
                if body.is_empty() { break; }
            } else { break; }
        }
        if body.is_empty() { continue; }
        let (tok, rest) = split_first_word(body);
        if tok == ".org" {
            let v = parse_num_u64(rest).ok_or_else(|| bad(line_no, E_DIRECTIVE, ".org exige dirección"))?;
            if v > 0x001F_FFFF { return Err(bad(line_no, E_DIRECTIVE, ".org fuera de SRAM")); }
            pc = v;
            continue;
        }
        if tok == ".i4row" {
            let _ = parse_hex64_bytes(rest, line_no)?;
            if let Some(wb) = weight_base {
                if pc != wb + weight_len as u64 {
                    return Err(bad(line_no, E_DIRECTIVE, ".i4row no contiguo"));
                }
            } else { weight_base = Some(pc); }
            if weight_len + 32 > MAX_WEIGHT_BYTES {
                return Err(bad(line_no, E_LIMIT, "sección de pesos demasiado grande"));
            }
            weight_len += 32;
            pc += 32;
            continue;
        }
        if code_base.is_none() { code_base = Some(pc); }
        code_end = pc + 8;
        if tok == "jmp" || tok == "beq" || tok == "bne" || tok == "krn.act.if" {
            has_control = true;
        }
        pc += 8;
        if (code_end - code_base.unwrap()) as usize / 8 > MAX_CODE_WORDS {
            return Err(bad(line_no, E_LIMIT, "demasiadas instrucciones"));
        }
    }
    let code_base = code_base.ok_or_else(|| bad(1, E_DIRECTIVE, "el programa no contiene instrucciones"))?;
    let n_words = ((code_end - code_base) / 8) as usize;
    if n_words == 0 || n_words > MAX_CODE_WORDS {
        return Err(bad(1, E_LIMIT, "tamaño de código inválido"));
    }

    // ---------------- Pasada 2: codificación -----------------------------
    let mut code = [0u64; MAX_CODE_WORDS];
    let mut weights = [0u8; MAX_WEIGHT_BYTES];
    let mut ci = 0usize;
    pc = DEFAULT_CODE_BASE;
    line_no = 0;
    for raw in source.lines() {
        line_no += 1;
        let mut body = trim_comment(raw);
        if body.is_empty() { continue; }
        loop {
            if let Some((_name, rest)) = split_leading_label(body) {
                body = rest.trim();
                if body.is_empty() { break; }
            } else { break; }
        }
        if body.is_empty() { continue; }
        let (tok, rest) = split_first_word(body);
        if tok == ".org" {
            let v = parse_num_u64(rest).ok_or_else(|| bad(line_no, E_DIRECTIVE, ".org exige dirección"))?;
            if v > 0x001F_FFFF { return Err(bad(line_no, E_DIRECTIVE, ".org fuera de SRAM")); }
            pc = v;
            continue;
        }
        if tok == ".i4row" {
            let row = parse_hex64_bytes(rest, line_no)?;
            let wb = weight_base.ok_or_else(|| bad(line_no, E_DIRECTIVE, "sección de pesos ausente"))?;
            if pc < wb { return Err(bad(line_no, E_DIRECTIVE, ".i4row antes de su base")); }
            let off = (pc - wb) as usize;
            if off + 32 > MAX_WEIGHT_BYTES || off + 32 > weight_len {
                return Err(bad(line_no, E_LIMIT, ".i4row excede la sección"));
            }
            weights[off..off + 32].copy_from_slice(&row);
            pc += 32;
            continue;
        }
        if pc != code_base + (ci as u64) * 8 {
            return Err(bad(line_no, E_LIMIT, "código no contiguo"));
        }
        let mut ctl = false;
        let w = encode_instruction(tok, rest, pc, &labels, line_no, &mut ctl)?;
        if ci >= MAX_CODE_WORDS { return Err(bad(line_no, E_LIMIT, "demasiadas instrucciones")); }
        code[ci] = w;
        ci += 1;
        pc += 8;
    }
    if ci != n_words { return Err(bad(1, E_SYNTAX, "inconsistencia entre pasadas")); }

    let mut opt_stats = OptStats::default();
    let mut flags = 0u32;
    if opt_level > 0 {
        flags |= 1;
        if !has_control && ci > 1 {
            let mut optimized = [0u64; MAX_CODE_WORDS];
            match optimize_words(&code[..ci], &mut optimized[..ci], &mut opt_stats) {
                Ok(_) => { code[..ci].copy_from_slice(&optimized[..ci]); }
                Err(_) => { return Err(bad(1, E_LIMIT, "fallo del optimizador")); }
            }
        }
        // Los 24 bits altos de flags publican el ahorro del modelo para `run`.
        flags |= ((opt_stats.saved_cycles as u32) & 0x00FF_FFFF) << 8;
    }
    let entry_pc = labels.find("_start").unwrap_or(code_base);
    let wb = weight_base.unwrap_or(0);
    let total = HIMG_HEADER_SIZE + ci * 8 + 16 + weight_len;
    if out.len() < total {
        return Err(bad(0, E_LIMIT, "buffer de salida insuficiente"));
    }
    for b in out[..total].iter_mut() { *b = 0; }
    out[0..4].copy_from_slice(IMG_MAGIC);
    put_u16(out, 4, HIMG_VERSION);
    put_u16(out, 6, HIMG_HEADER_SIZE as u16);
    let pb = profile.as_bytes();
    let pn = if pb.len() > 32 { 32 } else { pb.len() };
    out[8..8 + pn].copy_from_slice(&pb[..pn]);
    put_u64(out, 40, entry_pc);
    put_u64(out, 48, code_base);
    put_u32(out, 56, ci as u32);
    put_u32(out, 60, flags);
    put_u64(out, 64, wb);
    put_u64(out, 72, weight_len as u64);
    let mut off = HIMG_HEADER_SIZE;
    for w in &code[..ci] {
        put_u64(out, off, *w);
        off += 8;
    }
    out[off..off + 10].copy_from_slice(RO_SECTION_MAGIC);
    put_u32(out, off + 12, weight_len as u32);
    off += 16;
    out[off..off + weight_len].copy_from_slice(&weights[..weight_len]);
    Ok(AssembleReport {
        code_words: ci as u32, weight_bytes: weight_len as u32, entry_pc,
        code_base, weight_addr: wb, opt: opt_stats, image_bytes: total as u32,
    })
}

fn put_u16(buf: &mut [u8], off: usize, v: u16) { buf[off..off + 2].copy_from_slice(&v.to_le_bytes()); }
fn put_u32(buf: &mut [u8], off: usize, v: u32) { buf[off..off + 4].copy_from_slice(&v.to_le_bytes()); }
fn put_u64(buf: &mut [u8], off: usize, v: u64) { buf[off..off + 8].copy_from_slice(&v.to_le_bytes()); }
fn get_u16(buf: &[u8], off: usize) -> u16 { u16::from_le_bytes([buf[off], buf[off + 1]]) }
fn get_u32(buf: &[u8], off: usize) -> u32 { u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]) }
fn get_u64(buf: &[u8], off: usize) -> u64 {
    let mut a = [0u8; 8]; a.copy_from_slice(&buf[off..off + 8]); u64::from_le_bytes(a)
}

#[derive(Copy, Clone, Debug)]
pub struct ImageRef<'a> {
    pub profile: &'a str,
    pub entry_pc: u64,
    pub code_base: u64,
    pub code_words: u32,
    pub flags: u32,
    pub weight_addr: u64,
    pub weight_len: u32,
    pub code_bytes: &'a [u8],
    pub weight_bytes: &'a [u8],
}
impl<'a> ImageRef<'a> {
    pub fn word(&self, i: usize) -> Option<u64> {
        if i >= self.code_words as usize { None } else { Some(get_u64(self.code_bytes, i * 8)) }
    }
}

/// Valida y desempaqueta una imagen `.himg`.
pub fn parse_image(bytes: &[u8]) -> Result<ImageRef<'_>, Trap> {
    if bytes.len() < HIMG_HEADER_SIZE { return Err(Trap::IllegalData); }
    if &bytes[0..4] != IMG_MAGIC { return Err(Trap::IllegalData); }
    if get_u16(bytes, 4) != HIMG_VERSION { return Err(Trap::IllegalData); }
    if get_u16(bytes, 6) as usize != HIMG_HEADER_SIZE { return Err(Trap::IllegalData); }
    let prof_raw = &bytes[8..40];
    let plen = prof_raw.iter().position(|b| *b == 0).unwrap_or(32);
    let profile = core::str::from_utf8(&prof_raw[..plen]).map_err(|_| Trap::IllegalData)?;
    let entry_pc = get_u64(bytes, 40);
    let code_base = get_u64(bytes, 48);
    let code_words = get_u32(bytes, 56);
    let flags = get_u32(bytes, 60);
    let weight_addr = get_u64(bytes, 64);
    let weight_len64 = get_u64(bytes, 72);
    if weight_len64 > u32::MAX as u64 || code_words as usize > MAX_CODE_WORDS {
        return Err(Trap::IllegalData);
    }
    let weight_len = weight_len64 as u32;
    let code_off = HIMG_HEADER_SIZE;
    let code_end = code_off.checked_add(code_words as usize * 8).ok_or(Trap::IllegalData)?;
    let sec_end = code_end.checked_add(16 + weight_len as usize).ok_or(Trap::IllegalData)?;
    if sec_end > bytes.len() { return Err(Trap::IllegalData); }
    if &bytes[code_end..code_end + 10] != RO_SECTION_MAGIC { return Err(Trap::IllegalData); }
    if get_u32(bytes, code_end + 12) != weight_len { return Err(Trap::IllegalData); }
    let w_off = code_end + 16;
    Ok(ImageRef {
        profile, entry_pc, code_base, code_words, flags, weight_addr, weight_len,
        code_bytes: &bytes[code_off..code_end], weight_bytes: &bytes[w_off..w_off + weight_len as usize],
    })
}
