//! Optimizador algebraico determinista, sin asignación dinámica.
//!
//! Modelo de ciclos que replica `vm.rs`:
//! - `tload` aislado: 16 ciclos; `tload` inmediatamente posterior a otro
//!   `tload` independiente: 1 ciclo (ventana burst del scratchpad).
//! - `sys.mmul`: 64 ciclos; epílogo separado: 24; `sys.fused`: 68 (ahorro 20).

use crate::isa::*;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TileSpec {
    pub dtype: DType,
    /// Dimensiones lógicas del tensor mayor.
    pub rows: u16,
    pub cols: u16,
    /// Base del tensor troceado en SRAM (SP0 se usa como base cero).
    pub src_base: u32,
    pub weight_base: u32,
    pub dst_t: u8,
    pub weight_t: u8,
    pub src_t: u8,
    pub act: Act,
    pub norm: Norm,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum OptOp {
    Word(u64),
    Tload { dtype: DType, dst: u8, sp: u8, off: u32 },
    Mmul { dtype: DType, dst: u8, a: u8, b: u8 },
    Epilogue { dtype: DType, dst: u8, src: u8, act: Act, norm: Norm },
    Tile(TileSpec),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct OptStats {
    pub fused: u32,
    pub reordered: u32,
    pub tiles_expanded: u32,
    pub saved_cycles: u64,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum OptError {
    BufferFull,
    UnfusableEpilogue,
    InvalidTile,
    InvalidWord,
}

const MAX_SCRATCH: usize = 512;

fn tload_word(dtype: DType, dst: u8, sp: u8, off: u32) -> u64 {
    // DST=Td, SRC1=SPx, SRC2=0 (formato normativo).
    encode(&Instruction {
        opcode: Some(Opcode::Tload), dtype, dst: 0x18 | (dst & 7), src1: 0x10 | (sp & 7),
        src2: 0, imm: off & 0x1FFF_FFFF, act: Act::NONE, norm: Norm::NONE,
    })
}

fn fused_word(dtype: DType, act: Act, norm: Norm, dst: u8, a: u8, b: u8) -> u64 {
    encode(&Instruction {
        opcode: Some(Opcode::SysFused), dtype, act, norm,
        dst: 0x18 | (dst & 7), src1: 0x18 | (a & 7), src2: 0x18 | (b & 7), imm: 0,
    })
}

fn align256(v: usize) -> usize { (v + 255) & !255 }

fn expand_tile(t: &TileSpec, out: &mut [u64], stats: &mut OptStats) -> Result<usize, OptError> {
    if t.rows == 0 || t.cols == 0 || t.dtype == DType::None || t.dst_t > 7
        || t.weight_t > 7 || t.src_t > 7 || t.dst_t == t.weight_t || t.dst_t == t.src_t
        || t.weight_t == t.src_t
    {
        return Err(OptError::InvalidTile);
    }
    let br = ((t.rows as usize) + 63) / 64;
    let bc = ((t.cols as usize) + 63) / 64;
    let blocks = br * bc;
    if blocks == 0 || blocks * 3 > out.len() {
        return Err(OptError::BufferFull);
    }
    let tb = t.dtype.tile_bytes();
    let mut w = 0usize;
    for k in 0..blocks {
        let so = align256(t.src_base as usize + k * tb);
        let wo = align256(t.weight_base as usize + k * tb);
        if so + tb > 0x20_0000 || wo + tb > 0x20_0000 {
            return Err(OptError::InvalidTile);
        }
        // Dos cargas independientes quedan adyacentes para explotar el burst.
        out[w] = tload_word(t.dtype, t.weight_t, 0, wo as u32);
        out[w + 1] = tload_word(t.dtype, t.src_t, 0, so as u32);
        out[w + 2] = fused_word(t.dtype, t.act, t.norm, t.dst_t, t.src_t, t.weight_t);
        w += 3;
        stats.tiles_expanded += 1;
        stats.fused += 1;
        stats.saved_cycles += 20;
    }
    Ok(w)
}

fn is_tload(w: u64) -> Option<(DType, u8, u8, u32)> {
    let i = decode(w).ok()?;
    if i.opcode == Some(Opcode::Tload) {
        Some((i.dtype, i.dst & 7, i.src1 & 7, i.imm))
    } else { None }
}

/// Instrucción puramente escalar que no lee ni escribe SRAM ni tensores.
fn scalar_movable(w: u64, protected_sp_code: u8) -> bool {
    let i = match decode(w) { Ok(x) => x, Err(_) => return false };
    match i.opcode {
        Some(Opcode::Nop) => true,
        Some(Opcode::Mov) | Some(Opcode::Add) | Some(Opcode::Sub) => {
            // No cruzar una escritura del registro base SP del tload.
            i.dst != protected_sp_code
        }
        Some(Opcode::Cmp) => i.dst == 0x00,
        _ => false,
    }
}

fn run_reorder(out: &mut [u64], stats: &mut OptStats) {
    let n = out.len();
    let mut i = 1usize;
    while i < n {
        if let Some((_dt, dst, _sp, _off)) = is_tload(out[i]) {
            let base_dec = decode(out[i]).ok().map(|x| x.src1).unwrap_or(0xFF);
            let mut j = i;
            while j > 0 && scalar_movable(out[j - 1], base_dec) {
                j -= 1;
            }
            if j < i && j > 0 {
                if let Some((_pdt, pdst, _psp, _poff)) = is_tload(out[j - 1]) {
                    if pdst != dst {
                        // Mover el tload actual a la posición j (justo tras el
                        // tload anterior), preservando el orden de los escalares.
                        let cur = out[i];
                        let mut k = i;
                        while k > j {
                            out[k] = out[k - 1];
                            k -= 1;
                        }
                        out[j] = cur;
                        stats.reordered += 1;
                        stats.saved_cycles += 15;
                    }
                }
            }
        }
        i += 1;
    }
}

/// Reordena una secuencia de palabras ya codificadas. Es conservador: solo
/// mueve `tload` a través de `nop/mov/add/sub/cmp` que no escriben el SP base.
/// El llamador debe garantizar que la secuencia no contiene etiquetas internas.
pub fn optimize_words(words: &[u64], out: &mut [u64], stats: &mut OptStats) -> Result<usize, OptError> {
    if out.len() < words.len() { return Err(OptError::BufferFull); }
    for (i, w) in words.iter().enumerate() {
        if decode(*w).is_err() { return Err(OptError::InvalidWord); }
        out[i] = *w;
    }
    run_reorder(&mut out[..words.len()], stats);
    Ok(words.len())
}

/// Canaliza mosaicos, fusiona `sys.mmul` + epílogo y agrupa `tload`.
pub fn optimize(items: &[OptOp], out: &mut [u64]) -> Result<(usize, OptStats), OptError> {
    let mut scratch = [0u64; MAX_SCRATCH];
    let mut n = 0usize;
    let mut stats = OptStats::default();
    let mut idx = 0usize;
    while idx < items.len() {
        match items[idx] {
            OptOp::Tile(t) => {
                let k = expand_tile(&t, &mut scratch[n..], &mut stats)?;
                n += k;
            }
            OptOp::Mmul { dtype, dst, a, b } => {
                if let Some(OptOp::Epilogue { dtype: ed, dst: edst, src, act, norm }) = items.get(idx + 1).copied() {
                    if ed != dtype || src != dst || dst > 7 {
                        return Err(OptError::UnfusableEpilogue);
                    }
                    if n >= MAX_SCRATCH { return Err(OptError::BufferFull); }
                    scratch[n] = fused_word(dtype, act, norm, edst, a, b);
                    n += 1;
                    stats.fused += 1;
                    stats.saved_cycles += 20;
                    idx += 2;
                    continue;
                }
                if n >= MAX_SCRATCH { return Err(OptError::BufferFull); }
                scratch[n] = encode(&Instruction {
                    opcode: Some(Opcode::SysMmul), dtype, act: Act::NONE, norm: Norm::NONE,
                    dst: 0x18 | (dst & 7), src1: 0x18 | (a & 7), src2: 0x18 | (b & 7), imm: 0,
                });
                n += 1;
            }
            OptOp::Epilogue { .. } => return Err(OptError::UnfusableEpilogue),
            OptOp::Tload { dtype, dst, sp, off } => {
                if n >= MAX_SCRATCH { return Err(OptError::BufferFull); }
                scratch[n] = tload_word(dtype, dst, sp, off);
                n += 1;
            }
            OptOp::Word(w) => {
                if n >= MAX_SCRATCH { return Err(OptError::BufferFull); }
                if decode(w).is_err() { return Err(OptError::InvalidWord); }
                scratch[n] = w;
                n += 1;
            }
        }
        idx += 1;
    }
    if out.len() < n { return Err(OptError::BufferFull); }
    out[..n].copy_from_slice(&scratch[..n]);
    run_reorder(&mut out[..n], &mut stats);
    Ok((n, stats))
}

/// Coste del modelo para una palabra ya codificada (útil en pruebas).
pub fn model_cycles(words: &[u64]) -> u64 {
    let mut c = 0u64;
    let mut prev_tload = false;
    let mut prev_dst = 0xFFu8;
    for w in words {
        let i = match decode(*w) { Ok(x) => x, Err(_) => continue };
        match i.opcode {
            Some(Opcode::Tload) => {
                let d = i.dst & 7;
                if prev_tload && prev_dst != d { c += 1; } else { c += 16; }
                prev_tload = true; prev_dst = d;
            }
            Some(Opcode::SysMmul) => { c += 64; prev_tload = false; }
            Some(Opcode::SysFused) => { c += 68; prev_tload = false; }
            Some(Opcode::Halt) => { c += 1; prev_tload = false; }
            _ => { c += 1; prev_tload = false; }
        }
    }
    c
}
