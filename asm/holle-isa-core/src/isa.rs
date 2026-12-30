//! Codificación binaria exacta de Hölle-ISA v1.0.

/// Campo `[63:58]`. Los 27 opcodes originales conservan su código.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Opcode {
    Nop = 0x00, Mov = 0x01, Add = 0x02, Sub = 0x03, Cmp = 0x04, Jmp = 0x05,
    Beq = 0x06, Bne = 0x07, Ld64 = 0x08, St64 = 0x09, Iret = 0x0A, Halt = 0x0B,
    DmaPref = 0x10, Tload = 0x11, Tstore = 0x12, SysMmul = 0x13, SysFused = 0x14,
    SysAttn = 0x15, SyncMem = 0x16, SyncSys = 0x17,
    NocTx = 0x20, NocRx = 0x21, SyncNoc = 0x22, TelemRd = 0x23, KrnActIf = 0x24,
    MmuSeal = 0x25, ClkGate = 0x26,
    // Cuarto dominio físico: 0x30..0x33.
    QpuTopo = 0x30, QpuGate = 0x31, QpuMeas = 0x32, QpuSync = 0x33,
    // Quinto dominio. El campo OPCODE tiene 6 bits (0x00..0x3F), por lo que
    // los códigos lógicos 0x40..0x49 se materializan en 0x34..0x3D. Véase
    // docs/02_opcodes_y_bits.md, Apéndice C.
    MathFft = 0x34, MathCordic = 0x35, MathPde = 0x36, QpuContract = 0x37,
    BioAlign = 0x38, BioStoch = 0x39, GeoPyth = 0x3A, GeoVec = 0x3B,
    GeoQuad = 0x3C, GeoProj = 0x3D,
}

impl Opcode {
    pub const fn code(self) -> u8 { self as u8 }
    pub const fn from_code(v: u8) -> Option<Opcode> {
        Some(match v {
            0x00 => Opcode::Nop, 0x01 => Opcode::Mov, 0x02 => Opcode::Add,
            0x03 => Opcode::Sub, 0x04 => Opcode::Cmp, 0x05 => Opcode::Jmp,
            0x06 => Opcode::Beq, 0x07 => Opcode::Bne, 0x08 => Opcode::Ld64,
            0x09 => Opcode::St64, 0x0A => Opcode::Iret, 0x0B => Opcode::Halt,
            0x10 => Opcode::DmaPref, 0x11 => Opcode::Tload, 0x12 => Opcode::Tstore,
            0x13 => Opcode::SysMmul, 0x14 => Opcode::SysFused, 0x15 => Opcode::SysAttn,
            0x16 => Opcode::SyncMem, 0x17 => Opcode::SyncSys,
            0x20 => Opcode::NocTx, 0x21 => Opcode::NocRx, 0x22 => Opcode::SyncNoc,
            0x23 => Opcode::TelemRd, 0x24 => Opcode::KrnActIf, 0x25 => Opcode::MmuSeal,
            0x26 => Opcode::ClkGate,
            0x30 => Opcode::QpuTopo, 0x31 => Opcode::QpuGate, 0x32 => Opcode::QpuMeas,
            0x33 => Opcode::QpuSync, 0x34 => Opcode::MathFft, 0x35 => Opcode::MathCordic,
            0x36 => Opcode::MathPde, 0x37 => Opcode::QpuContract, 0x38 => Opcode::BioAlign,
            0x39 => Opcode::BioStoch, 0x3A => Opcode::GeoPyth, 0x3B => Opcode::GeoVec,
            0x3C => Opcode::GeoQuad, 0x3D => Opcode::GeoProj,
            _ => return None,
        })
    }
    pub const fn name(self) -> &'static str {
        match self {
            Opcode::Nop => "nop", Opcode::Mov => "mov", Opcode::Add => "add",
            Opcode::Sub => "sub", Opcode::Cmp => "cmp", Opcode::Jmp => "jmp",
            Opcode::Beq => "beq", Opcode::Bne => "bne", Opcode::Ld64 => "ld64",
            Opcode::St64 => "st64", Opcode::Iret => "iret", Opcode::Halt => "halt",
            Opcode::DmaPref => "dma.pref", Opcode::Tload => "tload", Opcode::Tstore => "tstore",
            Opcode::SysMmul => "sys.mmul", Opcode::SysFused => "sys.fused",
            Opcode::SysAttn => "sys.attn", Opcode::SyncMem => "sync.mem",
            Opcode::SyncSys => "sync.sys", Opcode::NocTx => "noc.tx", Opcode::NocRx => "noc.rx",
            Opcode::SyncNoc => "sync.noc", Opcode::TelemRd => "telem.rd",
            Opcode::KrnActIf => "krn.act.if", Opcode::MmuSeal => "mmu.seal",
            Opcode::ClkGate => "clk.gate", Opcode::QpuTopo => "qpu.topo",
            Opcode::QpuGate => "qpu.gate", Opcode::QpuMeas => "qpu.meas",
            Opcode::QpuSync => "qpu.sync", Opcode::MathFft => "math.fft",
            Opcode::MathCordic => "math.cordic", Opcode::MathPde => "math.pde",
            Opcode::QpuContract => "qpu.contract", Opcode::BioAlign => "bio.align",
            Opcode::BioStoch => "bio.stoch", Opcode::GeoPyth => "geo.pyth",
            Opcode::GeoVec => "geo.vec", Opcode::GeoQuad => "geo.quad", Opcode::GeoProj => "geo.proj",
        }
    }
    pub const fn is_qpu(self) -> bool {
        matches!(self, Opcode::QpuTopo | Opcode::QpuGate | Opcode::QpuMeas | Opcode::QpuSync)
    }
    pub const fn is_supercalc(self) -> bool {
        matches!(self, Opcode::MathFft | Opcode::MathCordic | Opcode::MathPde |
            Opcode::QpuContract | Opcode::BioAlign | Opcode::BioStoch |
            Opcode::GeoPyth | Opcode::GeoVec | Opcode::GeoQuad | Opcode::GeoProj)
    }
}

// -------------------------------------------------------------------------
// Máscara de presencia de piezas BIOS_BRICK_MASK (Hito 3)
// -------------------------------------------------------------------------
/// Bits [3:0]: clústeres activos C0..C3.
pub const BIOS_CLUSTERS_MASK: u64 = 0x0000_0000_0000_000F;
/// Bits [11:4]: dimensión sistólica `TILE_DIM` (8..64).
pub const BIOS_TILE_DIM_SHIFT: u32 = 4;
pub const BIOS_TILE_DIM_MASK: u64 = 0x0000_0000_0000_0FF0;
/// Bit [12]: presencia del motor geométrico/CORDIC.
pub const BIOS_CORDIC_BIT: u64 = 0x0000_0000_0000_1000;
/// Bits [16:13]: tipo de QPU conectada (0=ninguna, 1=rubidio, 2=fotónica, 3=criogénica).
pub const BIOS_QPU_TYPE_SHIFT: u32 = 13;
pub const BIOS_QPU_TYPE_MASK: u64 = 0x0000_0000_0001_E000;
/// Bits [48:17]: presupuesto `COHERENCE_NS` (32 bits).
pub const BIOS_COHERENCE_SHIFT: u32 = 17;
pub const BIOS_COHERENCE_MASK: u64 = 0x0001_FFFF_FFFE_0000;

/// Campo `[57:54]`. Los valores 0x5 y 0x6 son la extensión del Hito 2.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DType {
    None = 0, Fp8 = 1, I8 = 2, I4 = 3, T2 = 4, Ci8 = 5, Cfp16 = 6,
}
impl DType {
    pub const fn code(self) -> u8 { self as u8 }
    pub const fn from_code(v: u8) -> Option<DType> {
        Some(match v { 0 => DType::None, 1 => DType::Fp8, 2 => DType::I8,
            3 => DType::I4, 4 => DType::T2, 5 => DType::Ci8, 6 => DType::Cfp16,
            _ => return None })
    }
    pub const fn suffix(self) -> &'static str {
        match self { DType::None => "", DType::Fp8 => ".fp8", DType::I8 => ".i8",
            DType::I4 => ".i4", DType::T2 => ".t2", DType::Ci8 => ".ci8", DType::Cfp16 => ".cfp16" }
    }
    pub const fn tile_bytes(self) -> usize {
        match self { DType::None => 0, DType::I4 => 2048, DType::T2 => 1024,
            DType::Fp8 | DType::I8 => 4096,
            // Complejos: 64x64 elementos x 2 bytes (Re, Im) = 8192 B.
            DType::Ci8 | DType::Cfp16 => 8192 }
    }
    pub const fn is_complex(self) -> bool { matches!(self, DType::Ci8 | DType::Cfp16) }
}

/// Campo `[53:50]`. `NONE..GELU` son las activaciones normativas; los valores
/// superiores se interpretan según el opcode (modo de `qpu.gate` o de
/// operadores de supercálculo).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Act(pub u8);
impl Act {
    pub const NONE: Act = Act(0);
    pub const RELU: Act = Act(1);
    pub const SILU: Act = Act(2);
    pub const GELU: Act = Act(3);
    pub const RX: Act = Act(4);
    pub const RY: Act = Act(5);
    pub const RZ: Act = Act(6);
    pub const H: Act = Act(7);
    pub const CNOT: Act = Act(8);
    pub const CZ: Act = Act(9);
    pub const PHASE: Act = Act(10);
    pub const fn code(self) -> u8 { self.0 }
    pub const fn from_code(v: u8) -> Option<Act> {
        if v < 16 { Some(Act(v)) } else { None }
    }
}

/// Campo `[49:47]` (3 bits).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Norm(pub u8);
impl Norm {
    pub const NONE: Norm = Norm(0);
    pub const RMS: Norm = Norm(1);
    pub const LN: Norm = Norm(2);
    pub const MODE1: Norm = Norm(1);
    pub const MODE2: Norm = Norm(2);
    pub const MODE3: Norm = Norm(3);
    pub const MODE4: Norm = Norm(4);
    pub const MODE5: Norm = Norm(5);
    pub const MODE6: Norm = Norm(6);
    pub const MODE7: Norm = Norm(7);
    pub const fn code(self) -> u8 { self.0 }
    pub const fn from_code(v: u8) -> Option<Norm> {
        if v < 8 { Some(Norm(v)) } else { None }
    }
}

/// Registro de 6 bits. `C_QPU` usa el identificador lógico 4, que solo es
/// válido en campos de destino/origen NoC extendidos, nunca en `R`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Reg {
    R(u8), Sp(u8), T(u8), Acc(u8), C(u8), CQpu, Imm,
}
impl Reg {
    pub const fn code(self) -> u8 {
        match self {
            Reg::R(n) => n & 0x0F,
            Reg::Sp(n) => 0x10 | (n & 0x07),
            Reg::T(n) => 0x18 | (n & 0x07),
            Reg::Acc(n) => 0x20 | (n & 0x03),
            Reg::C(n) => 0x30 | (n & 0x03),
            Reg::CQpu => 0x04,
            Reg::Imm => 0x3F,
        }
    }
    pub const fn from_code(v: u8) -> Option<Reg> {
        if v <= 0x0F { Some(Reg::R(v)) }
        else if v >= 0x10 && v <= 0x17 { Some(Reg::Sp(v - 0x10)) }
        else if v >= 0x18 && v <= 0x1F { Some(Reg::T(v - 0x18)) }
        else if v >= 0x20 && v <= 0x23 { Some(Reg::Acc(v - 0x20)) }
        else if v >= 0x30 && v <= 0x33 { Some(Reg::C(v - 0x30)) }
        else if v == 0x3F { Some(Reg::Imm) }
        else { None }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClusterId { C0 = 0, C1 = 1, C2 = 2, C3 = 3, CQpu = 4 }
impl ClusterId {
    pub const fn code(self) -> u8 { self as u8 }
}

/// Excepciones arquitectónicas. Los dos nombres exigidos por el Hito 2 son
/// `PrivViolation` y `MemoryFault`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Trap {
    IllegalEncoding = 1, IllegalData = 2, IllegalOperand = 3, Alignment = 4,
    SramBounds = 5, MemoryFault = 6, PrivViolation = 7, IllegalState = 8,
    CoherenceExceeded = 9, NoCProtocol = 10, IllegalInstruction = 11,
}
impl Trap {
    pub const fn name(self) -> &'static str {
        match self {
            Trap::IllegalEncoding => "TRAP_ILLEGAL_ENCODING",
            Trap::IllegalData => "TRAP_ILLEGAL_DATA",
            Trap::IllegalOperand => "TRAP_ILLEGAL_OPERAND",
            Trap::Alignment => "TRAP_ALIGNMENT",
            Trap::SramBounds => "TRAP_SRAM_BOUNDS",
            Trap::MemoryFault => "TRAP_MEMORY_FAULT",
            Trap::PrivViolation => "TRAP_PRIV_VIOLATION",
            Trap::IllegalState => "TRAP_ILLEGAL_STATE",
            Trap::CoherenceExceeded => "TRAP_COHERENCE_EXCEEDED",
            Trap::NoCProtocol => "TRAP_NOC_PROTOCOL",
            Trap::IllegalInstruction => "TRAP_ILLEGAL_INSTRUCTION",
        }
    }
}

/// Instrucción desempaquetada de 64 bits. Los campos `dst/src1/src2` se
/// conservan como códigos de 6 bits porque los operandos QPU `Q0..Q7` no son
/// registros arquitectónicos.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct Instruction {
    pub opcode: Option<Opcode>,
    pub dtype: DType,
    pub act: Act,
    pub norm: Norm,
    pub dst: u8,
    pub src1: u8,
    pub src2: u8,
    pub imm: u32,
}

impl Default for DType { fn default() -> Self { DType::None } }
impl Default for Act { fn default() -> Self { Act::NONE } }
impl Default for Norm { fn default() -> Self { Norm::NONE } }

impl Instruction {
    pub const fn new(opcode: Opcode) -> Self {
        Self { opcode: Some(opcode), dtype: DType::None, act: Act::NONE, norm: Norm::NONE,
            dst: 0, src1: 0, src2: 0, imm: 0 }
    }
    pub const fn with_imm(mut self, imm: u32) -> Self { self.imm = imm & 0x1FFF_FFFF; self }
}

/// Codifica una instrucción. `None` en `opcode` produce una palabra cuyo
/// opcode cae en rango reservado (útil solo para pruebas de traps).
pub fn encode(ins: &Instruction) -> u64 {
    let op = ins.opcode.map(|o| o.code()).unwrap_or(0x3F) as u64;
    (op << 58) | ((ins.dtype.code() as u64) << 54) | ((ins.act.code() as u64) << 50)
        | ((ins.norm.code() as u64) << 47) | (((ins.dst & 0x3F) as u64) << 41)
        | (((ins.src1 & 0x3F) as u64) << 35) | (((ins.src2 & 0x3F) as u64) << 29)
        | ((ins.imm as u64) & 0x1FFF_FFFF)
}

/// Decodifica los campos. Un opcode reservado o un `DTYPE` desconocido
/// devuelve `Trap::IllegalEncoding`; la validez de clases de registro por
/// instrucción se comprueba en `validate`.
pub fn decode(word: u64) -> Result<Instruction, Trap> {
    let opc = ((word >> 58) & 0x3F) as u8;
    let opcode = Opcode::from_code(opc).ok_or(Trap::IllegalEncoding)?;
    let dt = ((word >> 54) & 0x0F) as u8;
    let dtype = DType::from_code(dt).ok_or(Trap::IllegalEncoding)?;
    let act = Act::from_code(((word >> 50) & 0x0F) as u8).ok_or(Trap::IllegalEncoding)?;
    let norm = Norm::from_code(((word >> 47) & 0x07) as u8).ok_or(Trap::IllegalEncoding)?;
    Ok(Instruction {
        opcode: Some(opcode), dtype, act, norm,
        dst: ((word >> 41) & 0x3F) as u8, src1: ((word >> 35) & 0x3F) as u8,
        src2: ((word >> 29) & 0x3F) as u8, imm: (word & 0x1FFF_FFFF) as u32,
    })
}

/// `sys.fused.i4.relu.rms T3, T1, T0` debe valer exactamente esta palabra.
pub const FUSED_I4_RELU_RMS_T3_T1_T0: u64 = 0x50C4_B6CB_0000_0000;

pub const fn fused_i4_relu_rms(dst_t: u8, src1_t: u8, src2_t: u8) -> u64 {
    0x50C4_B6CB_0000_0000u64
        | (((((0x18 | (dst_t & 7)) as u64) << 41)
            | (((0x18 | (src1_t & 7)) as u64) << 35)
            | (((0x18 | (src2_t & 7)) as u64) << 29)))
        & 0x0000_7FFF_FFFF_FFFF
}
