//! Golden Model ciclo-exacto de `silicon_gen9` + nodo coprocesador `C_QPU`.
//! No realiza asignaciones dinámicas; el llamador aloja `Vm` (por ejemplo en
//! un `Box` del host) e invoca `init_in_place`.

use crate::isa::*;
use crate::qprofile::*;
use crate::assembler::{parse_image, ImageRef};

pub const SRAM_SIZE: usize = 2 * 1024 * 1024;
pub const PAGE_SIZE: usize = 64 * 1024;
pub const NUM_PAGES: usize = 32;
pub const TENSOR_N: usize = 64 * 64;
pub const MAX_QUBITS: usize = 8;
pub const STATE_N: usize = 1 << MAX_QUBITS;
pub const COHERENCE_EPS_NS: u32 = 0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PagePerm { Free = 0, Sealed = 1, Isolated = 2 }

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Complex { pub re: f32, pub im: f32 }
impl Complex {
    pub const ZERO: Complex = Complex { re: 0.0, im: 0.0 };
    pub const ONE: Complex = Complex { re: 1.0, im: 0.0 };
    pub fn new(re: f32, im: f32) -> Self { Self { re, im } }
    pub fn add(self, o: Complex) -> Complex { Complex::new(self.re + o.re, self.im + o.im) }
    pub fn sub(self, o: Complex) -> Complex { Complex::new(self.re - o.re, self.im - o.im) }
    pub fn mul(self, o: Complex) -> Complex {
        Complex::new(self.re * o.re - self.im * o.im, self.re * o.im + self.im * o.re)
    }
    pub fn scale(self, s: f32) -> Complex { Complex::new(self.re * s, self.im * s) }
    pub fn norm2(self) -> f32 { self.re * self.re + self.im * self.im }
}

pub struct Tensor { pub re: [f32; TENSOR_N], pub im: [f32; TENSOR_N] }

pub struct Cluster {
    pub r: [u64; 16],
    pub sp: [u32; 8],
    pub t: [Tensor; 8],
    pub acc: [Tensor; 4],
    pub tag: [DType; 8],
    pub mem: [u8; SRAM_SIZE],
    pub pages: [PagePerm; NUM_PAGES],
    pub pc: u64,
    pub zf: bool,
    pub halted: bool,
    pub cycles: u64,
    pub trap_code: u8,
    pub prev_tload: bool,
    pub prev_tload_dst: u8,
    pub gate_clocks: bool,
    pub noc_pending: u32,
    pub noc_last_frame: [u8; 128],
    pub noc_last_len: u32,
    pub noc_tx_count: u32,
    pub noc_last_dest: u8,
    pub bios_discovery_reads: u32,
}

pub struct Qpu {
    pub state: [Complex; STATE_N],
    pub n_qubits: u8,
    pub initialised: bool,
    pub alive: bool,
    pub elapsed_ns: u32,
    pub total_ns: u64,
    pub gates: u32,
    pub measurements: u32,
    pub topology_cfg: u32,
    pub rng: u32,
    pub noise: bool,
    pub last_syndrome: u32,
    pub native_ops: u32,
}

pub struct Vm {
    pub clusters: [Cluster; 4],
    pub qpu: Qpu,
    pub profile: QProfile,
    pub current: u8,
    pub last_trap: u8,
    pub total_cycles: u64,
    pub total_steps: u64,
    pub qpu_noise_inject: bool,
    pub anomaly_inject: bool,
    /// Máscara de presencia de piezas leída de la BIOS al arrancar (Hito 3).
    pub bios_brick_mask: u64,
}

/// Inicializa `Vm` en almacenamiento alineado sin crear una copia temporal
/// gigante en la pila. Todos los campos tienen representación cero válida.
pub unsafe fn init_in_place(dst: *mut Vm, profile: QProfile) {
    core::ptr::write_bytes(dst as *mut u8, 0, core::mem::size_of::<Vm>());
    let vm = &mut *dst;
    vm.profile = profile;
    vm.qpu.state[0] = Complex::ONE;
    vm.qpu.rng = 0x6D2B_79F5;
    vm.bios_brick_mask = bios_mask_for_profile(&profile);
    for c in 0..4 {
        for p in 24..32 { vm.clusters[c].pages[p] = PagePerm::Sealed; }
        vm.clusters[c].noc_last_frame = [0u8; 128];
    }
}

/// Construye la máscara BIOS_BRICK_MASK por defecto para un perfil `.qprf`.
/// [3:0] clústeres C0..C3, [11:4] TILE_DIM=64, [12] CORDIC_GEO, [16:13] QPU,
/// [48:17] COHERENCE_NS.
pub fn bios_mask_for_profile(p: &QProfile) -> u64 {
    let qpu_type: u64 = match p.substrate {
        Substrate::Silicon => 0,
        Substrate::Rubidium => 1,
        Substrate::Photonic => 2,
        Substrate::Cryogenic => 3,
    };
    (BIOS_CLUSTERS_MASK & 0x0F)
        | ((64u64 & 0xFF) << BIOS_TILE_DIM_SHIFT)
        | BIOS_CORDIC_BIT
        | ((qpu_type & 0x0F) << BIOS_QPU_TYPE_SHIFT)
        | (((p.coherence_ns as u64) & 0xFFFF_FFFF) << BIOS_COHERENCE_SHIFT)
}

/// Selector de `telem.rd` para el modo discovery de BIOS (1 ciclo).
pub const TELEM_DISCOVERY_SEL: u64 = 1;

impl Vm {
    pub fn trap(&self) -> Option<Trap> {
        match self.last_trap {
            1 => Some(Trap::IllegalEncoding), 2 => Some(Trap::IllegalData),
            3 => Some(Trap::IllegalOperand), 4 => Some(Trap::Alignment),
            5 => Some(Trap::SramBounds), 6 => Some(Trap::MemoryFault),
            7 => Some(Trap::PrivViolation), 8 => Some(Trap::IllegalState),
            9 => Some(Trap::CoherenceExceeded), 10 => Some(Trap::NoCProtocol),
            11 => Some(Trap::IllegalInstruction), _ => None,
        }
    }
    pub fn set_current(&mut self, c: u8) -> Result<(), Trap> {
        if c > 4 { return Err(Trap::IllegalOperand); }
        self.current = c; Ok(())
    }
    pub fn set_inject_qpu_noise(&mut self, on: bool) {
        self.qpu_noise_inject = on; self.qpu.noise = on;
    }
    pub fn set_inject_anomaly(&mut self, on: bool) { self.anomaly_inject = on; }
    pub fn set_bios_brick_mask(&mut self, mask: u64) { self.bios_brick_mask = mask; }
    pub fn bios_brick_mask(&self) -> u64 { self.bios_brick_mask }

    /// Carga una imagen `.himg` en la SRAM local del clúster indicado.
    pub fn load_image(&mut self, bytes: &[u8], cluster: u8) -> Result<(), Trap> {
        if cluster >= 4 { return Err(Trap::IllegalOperand); }
        let img = parse_image(bytes)?;
        self.load_image_ref(&img, cluster)
    }

    pub fn load_image_ref(&mut self, img: &ImageRef<'_>, cluster: u8) -> Result<(), Trap> {
        if cluster >= 4 { return Err(Trap::IllegalOperand); }
        let c = &mut self.clusters[cluster as usize];
        let code_base = img.code_base as usize;
        let code_len = img.code_bytes.len();
        if code_base.checked_add(code_len).map_or(true, |e| e > SRAM_SIZE) {
            return Err(Trap::SramBounds);
        }
        c.mem[code_base..code_base + code_len].copy_from_slice(img.code_bytes);
        if img.weight_len > 0 {
            let wa = img.weight_addr as usize;
            let wl = img.weight_len as usize;
            if wa.checked_add(wl).map_or(true, |e| e > SRAM_SIZE) {
                return Err(Trap::SramBounds);
            }
            c.mem[wa..wa + wl].copy_from_slice(img.weight_bytes);
            // La página de pesos RO se inicializa como SEALED si está alineada.
            if wa % PAGE_SIZE == 0 && wl <= PAGE_SIZE { c.pages[wa / PAGE_SIZE] = PagePerm::Sealed; }
        }
        c.pc = img.entry_pc;
        c.halted = false;
        Ok(())
    }

    /// Inyecta un programa de palabras ya codificadas en un clúster.
    pub fn load_words(&mut self, cluster: u8, base: u64, entry: u64, words: &[u64]) -> Result<(), Trap> {
        if cluster >= 4 { return Err(Trap::IllegalOperand); }
        let c = &mut self.clusters[cluster as usize];
        let b = base as usize;
        let len = words.len() * 8;
        if b % 8 != 0 { return Err(Trap::Alignment); }
        if b.checked_add(len).map_or(true, |e| e > SRAM_SIZE) { return Err(Trap::SramBounds); }
        for (i, w) in words.iter().enumerate() {
            c.mem[b + i * 8..b + i * 8 + 8].copy_from_slice(&w.to_le_bytes());
        }
        c.pc = entry;
        c.halted = false;
        Ok(())
    }

    pub fn set_tensor_re(&mut self, cluster: u8, t: u8, vals: &[f32]) -> Result<(), Trap> {
        if cluster >= 4 || t >= 8 { return Err(Trap::IllegalOperand); }
        let tensor = &mut self.clusters[cluster as usize].t[t as usize];
        let n = if vals.len() > TENSOR_N { TENSOR_N } else { vals.len() };
        for i in 0..TENSOR_N { tensor.re[i] = if i < n { vals[i] } else { 0.0 }; tensor.im[i] = 0.0; }
        self.clusters[cluster as usize].tag[t as usize] = DType::Fp8;
        Ok(())
    }
    pub fn set_tensor_complex(&mut self, cluster: u8, t: u8, re: &[f32], im: &[f32]) -> Result<(), Trap> {
        if cluster >= 4 || t >= 8 { return Err(Trap::IllegalOperand); }
        let tensor = &mut self.clusters[cluster as usize].t[t as usize];
        for i in 0..TENSOR_N {
            tensor.re[i] = if i < re.len() { re[i] } else { 0.0 };
            tensor.im[i] = if i < im.len() { im[i] } else { 0.0 };
        }
        self.clusters[cluster as usize].tag[t as usize] = DType::Cfp16;
        Ok(())
    }
    pub fn tensor_re(&self, cluster: u8, t: u8) -> &[f32] {
        &self.clusters[cluster as usize].t[t as usize].re
    }
    pub fn tensor_im(&self, cluster: u8, t: u8) -> &[f32] {
        &self.clusters[cluster as usize].t[t as usize].im
    }
    pub fn acc_re(&self, cluster: u8, a: u8) -> &[f32] {
        &self.clusters[cluster as usize].acc[a as usize].re[..]
    }

    pub fn run(&mut self, max_steps: u64) -> Result<u64, Trap> {
        let cl = self.current;
        if cl >= 4 { return Err(Trap::IllegalOperand); }
        let mut steps = 0u64;
        loop {
            if self.clusters[cl as usize].halted { break; }
            if steps >= max_steps { break; }
            match self.step() { Ok(()) => { steps += 1; }, Err(t) => return Err(t) }
            if self.last_trap != 0 { break; }
        }
        Ok(steps)
    }
    pub fn run_cluster(&mut self, cluster: u8, max_steps: u64) -> Result<u64, Trap> {
        self.set_current(cluster)?;
        self.run(max_steps)
    }

    pub fn step(&mut self) -> Result<(), Trap> {
        let cl = self.current as usize;
        if self.current >= 4 { return Err(Trap::IllegalOperand); }
        if self.clusters[cl].halted { return Ok(()); }
        let pc = self.clusters[cl].pc;
        if pc % 8 != 0 { return self.fail(Trap::Alignment); }
        if pc as usize + 8 > SRAM_SIZE { return self.fail(Trap::SramBounds); }
        let mut b = [0u8; 8];
        b.copy_from_slice(&self.clusters[cl].mem[pc as usize..pc as usize + 8]);
        let word = u64::from_le_bytes(b);
        let ins = match decode(word) { Ok(i) => i, Err(t) => return self.fail(t) };
        let res = self.execute(cl, ins, word);
        match res {
            Ok(cy) => {
                self.clusters[cl].cycles += cy;
                self.total_cycles += cy;
                self.total_steps += 1;
                // El tiempo de coherencia también transcurre mientras la CPU
                // ejecuta instrucciones no QPU con la ventana abierta.
                if self.qpu.alive && !ins.opcode.map_or(false, |o| o.is_qpu()) {
                    self.qpu.elapsed_ns = self.qpu.elapsed_ns.saturating_add(cy as u32);
                }
                Ok(())
            }
            Err(t) => self.fail(t),
        }
    }

    fn fail<T>(&mut self, t: Trap) -> Result<T, Trap> {
        let cl = self.current as usize;
        if cl < 4 { self.clusters[cl].trap_code = t as u8; self.clusters[cl].halted = true; }
        self.last_trap = t as u8;
        Err(t)
    }
}

// -------------------------------------------------------------------------
// Utilidades matemáticas deterministas (sin libm ni std)
// -------------------------------------------------------------------------

pub fn fabs(x: f32) -> f32 { if x < 0.0 { -x } else { x } }
pub fn fmax(a: f32, b: f32) -> f32 { if a > b { a } else { b } }
pub fn fmin(a: f32, b: f32) -> f32 { if a < b { a } else { b } }

pub fn fsqrt(x: f32) -> f32 {
    if x <= 0.0 { return 0.0; }
    let mut g = if x >= 1.0 { x } else { 1.0 };
    let mut i = 0;
    while i < 20 { g = 0.5 * (g + x / g); i += 1; }
    g
}

fn fround(x: f32) -> f32 {
    if x >= 0.0 { ((x + 0.5) as i64) as f32 } else { -(((-x + 0.5) as i64) as f32) }
}

pub fn fexp(mut x: f32) -> f32 {
    if x < -40.0 { return 0.0; }
    if x > 40.0 { x = 40.0; }
    let kf = fround(x / 0.693_147_2);
    let k = kf as i32;
    let r = x - kf * 0.693_147_2;
    let mut t = 1.0f32;
    let mut term = 1.0f32;
    let mut n = 1;
    while n <= 7 { term *= r / (n as f32); t += term; n += 1; }
    if k >= 0 { let mut i = 0; while i < k { t *= 2.0; i += 1; } }
    else { let mut i = 0; while i < -k { t *= 0.5; i += 1; } }
    t
}

pub fn fln(x: f32) -> f32 {
    if x <= 0.0 { return -80.0; }
    // ln(x) = 2*atanh((x-1)/(x+1)) con reducción por potencias de 2.
    let mut y = x;
    let mut k = 0i32;
    while y > 1.414_213_5 { y *= 0.5; k += 1; }
    while y < 0.707_106_8 { y *= 2.0; k -= 1; }
    let z = (y - 1.0) / (y + 1.0);
    let z2 = z * z;
    let mut term = z;
    let mut s = 0.0f32;
    let mut n = 0;
    while n < 12 { s += term / ((2 * n + 1) as f32); term *= z2; n += 1; }
    2.0 * s + (k as f32) * 0.693_147_2
}

pub fn fsin_cos(x: f32) -> (f32, f32) {
    let twopi = 6.283_185_5;
    let mut r = x;
    while r > 3.141_592_7 { r -= twopi; }
    while r < -3.141_592_7 { r += twopi; }
    let r2 = r * r;
    let sin = r * (1.0 - r2 / 6.0 + r2 * r2 / 120.0 - r2 * r2 * r2 / 5040.0);
    let cos = 1.0 - r2 / 2.0 + r2 * r2 / 24.0 - r2 * r2 * r2 / 720.0;
    (sin, cos)
}
pub fn fsin(x: f32) -> f32 { fsin_cos(x).0 }
pub fn fcos(x: f32) -> f32 { fsin_cos(x).1 }
pub fn fsinh(x: f32) -> f32 { let e = fexp(x); (e - 1.0 / e) * 0.5 }
pub fn fcosh(x: f32) -> f32 { let e = fexp(x); (e + 1.0 / e) * 0.5 }
pub fn facosh(x: f32) -> f32 {
    if x <= 1.0 { return 0.0; }
    fln(x + fsqrt(x * x - 1.0))
}
pub fn ferf(x: f32) -> f32 {
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let ax = fabs(x);
    let t = 1.0 / (1.0 + 0.327_591_1 * ax);
    let poly = (((((1.061_405_429 * t - 1.453_152_027) * t + 1.421_413_741) * t
        - 0.284_496_736) * t + 0.254_829_592) * t);
    sign * (1.0 - poly * fexp(-ax * ax))
}
pub fn fpow2i(e: i32) -> f32 {
    let mut v = 1.0f32;
    if e >= 0 { let mut i = 0; while i < e { v *= 2.0; i += 1; } }
    else { let mut i = 0; while i < -e { v *= 0.5; i += 1; } }
    v
}

/// Redondeo al más cercano, empates a par, para cuantización tensorial.
fn round_ties_even(x: f32) -> f32 {
    let f = (x as i64) as f32;
    let d = x - f;
    if d > 0.5 { f + 1.0 }
    else if d < -0.5 { f - 1.0 }
    else if d == 0.5 { if ((f as i64) & 1) == 0 { f } else { f + 1.0 } }
    else if d == -0.5 { if ((f as i64) & 1) == 0 { f } else { f - 1.0 } }
    else { f }
}

fn sign_bit(x: f32) -> u8 { if x < 0.0 || (x == 0.0 && 1.0 / x < 0.0) { 0x80 } else { 0 } }

pub fn decode_fp8(b: u8) -> Result<f32, Trap> {
    let s = if b & 0x80 != 0 { -1.0 } else { 1.0 };
    let e = ((b >> 3) & 0x0F) as i32;
    let m = (b & 0x07) as f32;
    if e == 15 && (b & 7) == 7 { return Err(Trap::IllegalData); }
    if e == 0 { Ok(s * m * fpow2i(-9)) }
    else { Ok(s * fpow2i(e - 7) * (1.0 + m / 8.0)) }
}

pub fn encode_fp8(x: f32) -> u8 {
    if x != x { return 0; }
    let sb = sign_bit(x);
    let ax = fabs(x);
    if ax == 0.0 { return sb; }
    if ax >= 448.0 { return sb | 0x7E; }
    if ax < 0.015_625 {
        let m = (round_ties_even(ax * 512.0) as i32).clamp(0, 7) as u8;
        return sb | m;
    }
    let mut e = 1i32;
    let mut base = 0.015_625f32; // 2^(1-7)
    while e < 15 && ax >= base * 2.0 { base *= 2.0; e += 1; }
    let mut m = (round_ties_even((ax / base - 1.0) * 8.0) as i32).clamp(0, 8) as u8;
    if m == 8 { m = 0; e += 1; if e > 15 { return sb | 0x7E; } }
    sb | (((e as u8) & 0x0F) << 3) | (m & 0x07)
}

fn quantize_real(dt: DType, x: f32) -> f32 {
    match dt {
        DType::I4 => fmin(7.0, fmax(-8.0, round_ties_even(x))),
        DType::I8 => fmin(127.0, fmax(-128.0, round_ties_even(x))),
        DType::T2 => fmin(1.0, fmax(-1.0, round_ties_even(x))),
        DType::Fp8 => decode_fp8(encode_fp8(x)).unwrap_or(0.0),
        DType::Cfp16 => decode_fp8(encode_fp8(x)).unwrap_or(0.0),
        DType::Ci8 => fmin(127.0, fmax(-128.0, round_ties_even(x))),
        DType::None => x,
    }
}
pub fn quantize_dt(dt: DType, x: f32) -> f32 { quantize_real(dt, x) }
pub fn f32_pow2i(e: i32) -> f32 { fpow2i(e) }

// -------------------------------------------------------------------------
// Memoria, tiles y aritmética tensorial
// -------------------------------------------------------------------------

fn page_of(addr: usize) -> usize { addr / PAGE_SIZE }

fn check_mem(c: &Cluster, addr: usize, len: usize, write: bool) -> Result<(), Trap> {
    let end = addr.checked_add(len).ok_or(Trap::SramBounds)?;
    if end > SRAM_SIZE { return Err(Trap::SramBounds); }
    if len == 0 { return Ok(()); }
    let first = page_of(addr);
    let last = page_of(end - 1);
    for p in first..=last {
        match c.pages[p] {
            PagePerm::Free => {}
            PagePerm::Sealed => if write { return Err(Trap::MemoryFault); },
            PagePerm::Isolated => return Err(Trap::MemoryFault),
        }
    }
    Ok(())
}

fn read_u64_mem(c: &Cluster, addr: usize) -> Result<u64, Trap> {
    if addr % 8 != 0 { return Err(Trap::Alignment); }
    check_mem(c, addr, 8, false)?;
    let mut b = [0u8; 8];
    b.copy_from_slice(&c.mem[addr..addr + 8]);
    Ok(u64::from_le_bytes(b))
}
fn write_u64_mem(c: &mut Cluster, addr: usize, v: u64) -> Result<(), Trap> {
    if addr % 8 != 0 { return Err(Trap::Alignment); }
    check_mem(c, addr, 8, true)?;
    c.mem[addr..addr + 8].copy_from_slice(&v.to_le_bytes());
    Ok(())
}

fn zero_tensor() -> Tensor { Tensor { re: [0.0; TENSOR_N], im: [0.0; TENSOR_N] } }

fn decode_tile(bytes: &[u8], dtype: DType) -> Result<Tensor, Trap> {
    let mut t = zero_tensor();
    match dtype {
        DType::None => return Err(Trap::IllegalData),
        DType::Fp8 => {
            for i in 0..TENSOR_N { t.re[i] = decode_fp8(bytes[i])?; }
        }
        DType::I8 => {
            for i in 0..TENSOR_N { t.re[i] = (bytes[i] as i8) as f32; }
        }
        DType::I4 => {
            for row in 0..64 {
                for col in 0..64 {
                    let b = bytes[row * 32 + col / 2];
                    let nib = if col % 2 == 0 { b & 0x0F } else { b >> 4 };
                    let v = if nib & 0x08 != 0 { (nib as i8) - 16 } else { nib as i8 };
                    t.re[row * 64 + col] = v as f32;
                }
            }
        }
        DType::T2 => {
            for row in 0..64 {
                for col in 0..64 {
                    let b = bytes[row * 16 + col / 4];
                    let sh = 2 * (col % 4);
                    let code = (b >> sh) & 0x03;
                    let v = match code { 0 => 0.0f32, 1 => 1.0, 3 => -1.0,
                        _ => return Err(Trap::IllegalData) };
                    t.re[row * 64 + col] = v;
                }
            }
        }
        DType::Ci8 => {
            for i in 0..TENSOR_N {
                t.re[i] = (bytes[2 * i] as i8) as f32;
                t.im[i] = (bytes[2 * i + 1] as i8) as f32;
            }
        }
        DType::Cfp16 => {
            for i in 0..TENSOR_N {
                t.re[i] = decode_fp8(bytes[2 * i])?;
                t.im[i] = decode_fp8(bytes[2 * i + 1])?;
            }
        }
    }
    Ok(t)
}

fn encode_i8_sat(x: f32) -> u8 {
    let v = round_ties_even(x).clamp(-128.0, 127.0) as i8;
    v as u8
}

fn encode_tile(t: &Tensor, dtype: DType, out: &mut [u8]) -> Result<usize, Trap> {
    let n = dtype.tile_bytes();
    if out.len() < n || dtype == DType::None { return Err(Trap::IllegalData); }
    match dtype {
        DType::Fp8 => for i in 0..TENSOR_N { out[i] = encode_fp8(t.re[i]); },
        DType::I8 => for i in 0..TENSOR_N { out[i] = encode_i8_sat(t.re[i]); },
        DType::I4 => {
            for row in 0..64 {
                for col in (0..64).step_by(2) {
                    let v0 = round_ties_even(t.re[row * 64 + col]).clamp(-8.0, 7.0) as i8 as u8 & 0x0F;
                    let v1 = round_ties_even(t.re[row * 64 + col + 1]).clamp(-8.0, 7.0) as i8 as u8 & 0x0F;
                    out[row * 32 + col / 2] = v0 | (v1 << 4);
                }
            }
        }
        DType::T2 => {
            for row in 0..64 {
                for col in (0..64).step_by(4) {
                    let mut b = 0u8;
                    for k in 0..4 {
                        let v = round_ties_even(t.re[row * 64 + col + k]);
                        let code = if v > 0.5 { 1u8 } else if v < -0.5 { 3u8 } else { 0u8 };
                        b |= code << (2 * k);
                    }
                    out[row * 16 + col / 4] = b;
                }
            }
        }
        DType::Ci8 => {
            for i in 0..TENSOR_N {
                out[2 * i] = encode_i8_sat(t.re[i]);
                out[2 * i + 1] = encode_i8_sat(t.im[i]);
            }
        }
        DType::Cfp16 => {
            for i in 0..TENSOR_N {
                out[2 * i] = encode_fp8(t.re[i]);
                out[2 * i + 1] = encode_fp8(t.im[i]);
            }
        }
        DType::None => {}
    }
    Ok(n)
}

fn decode_tile_from_cluster(c: &Cluster, ea: usize, dtype: DType) -> Result<Tensor, Trap> {
    if ea % 256 != 0 { return Err(Trap::Alignment); }
    let n = dtype.tile_bytes();
    if n == 0 { return Err(Trap::IllegalData); }
    check_mem(c, ea, n, false)?;
    decode_tile(&c.mem[ea..ea + n], dtype)
}

fn gemm(a: &Tensor, b: &Tensor, complex: bool, cre: &mut [f32; TENSOR_N], cim: &mut [f32; TENSOR_N]) {
    if !complex {
        for i in 0..64 {
            for j in 0..64 {
                let mut s = 0.0f32;
                for k in 0..64 { s += a.re[i * 64 + k] * b.re[k * 64 + j]; }
                cre[i * 64 + j] = s; cim[i * 64 + j] = 0.0;
            }
        }
    } else {
        for i in 0..64 {
            for j in 0..64 {
                let mut sr = 0.0f32;
                let mut si = 0.0f32;
                for k in 0..64 {
                    let ar = a.re[i * 64 + k]; let ai = a.im[i * 64 + k];
                    let br = b.re[k * 64 + j]; let bi = b.im[k * 64 + j];
                    sr += ar * br - ai * bi;
                    si += ar * bi + ai * br;
                }
                cre[i * 64 + j] = sr; cim[i * 64 + j] = si;
            }
        }
    }
}

fn gemm_nt(a: &Tensor, b: &Tensor, complex: bool, cre: &mut [f32; TENSOR_N], cim: &mut [f32; TENSOR_N]) {
    if !complex {
        for i in 0..64 {
            for j in 0..64 {
                let mut s = 0.0f32;
                for k in 0..64 { s += a.re[i * 64 + k] * b.re[j * 64 + k]; }
                cre[i * 64 + j] = s; cim[i * 64 + j] = 0.0;
            }
        }
    } else {
        for i in 0..64 {
            for j in 0..64 {
                let mut sr = 0.0f32; let mut si = 0.0f32;
                for k in 0..64 {
                    let ar = a.re[i * 64 + k]; let ai = a.im[i * 64 + k];
                    let br = b.re[j * 64 + k]; let bi = b.im[j * 64 + k];
                    // a * conj(b)
                    sr += ar * br + ai * bi;
                    si += ai * br - ar * bi;
                }
                cre[i * 64 + j] = sr; cim[i * 64 + j] = si;
            }
        }
    }
}

fn activation(act: Act, x: f32) -> f32 {
    match act.code() {
        1 => if x > 0.0 { x } else { 0.0 },
        2 => x / (1.0 + fexp(-x)),
        3 => {
            let c = 0.707_106_78f32;
            0.5 * x * (1.0 + ferf(x * c))
        }
        _ => x,
    }
}

fn apply_epilogue(act: Act, norm: Norm, re: &mut [f32; TENSOR_N], im: &mut [f32; TENSOR_N]) {
    let ac = act.code();
    if ac != 0 {
        for i in 0..TENSOR_N {
            match ac {
                1..=3 => { re[i] = activation(act, re[i]); if im[i] != 0.0 { im[i] = activation(act, im[i]); } }
                _ => {}
            }
        }
    }
    let nc = norm.code();
    if nc == 1 {
        for row in 0..64 {
            let base = row * 64;
            let mut s = 0.0f32;
            for j in 0..64 { let idx = base + j; s += re[idx] * re[idx] + im[idx] * im[idx]; }
            let inv = 1.0 / fsqrt(s / 64.0 + 1.0 / 4096.0);
            for j in 0..64 { re[base + j] *= inv; im[base + j] *= inv; }
        }
    } else if nc == 2 {
        for row in 0..64 {
            let base = row * 64;
            let mut mean = 0.0f32;
            for j in 0..64 { mean += re[base + j]; }
            mean /= 64.0;
            let mut var = 0.0f32;
            for j in 0..64 { let d = re[base + j] - mean; var += d * d; }
            let inv = 1.0 / fsqrt(var / 64.0 + 1.0 / 4096.0);
            for j in 0..64 { re[base + j] = (re[base + j] - mean) * inv; }
        }
    }
}

fn quantize_tensor(dtype: DType, re: &mut [f32; TENSOR_N], im: &mut [f32; TENSOR_N]) {
    match dtype {
        DType::None => {}
        DType::I4 | DType::I8 | DType::T2 | DType::Fp8 => {
            for i in 0..TENSOR_N { re[i] = quantize_real(dtype, re[i]); im[i] = 0.0; }
        }
        DType::Ci8 | DType::Cfp16 => {
            for i in 0..TENSOR_N {
                re[i] = quantize_real(dtype, re[i]);
                im[i] = quantize_real(dtype, im[i]);
            }
        }
    }
}

/// `true` si algún imaginario es no nulo; evita el coste complejo en reales.
fn tensor_is_complex(t: &Tensor) -> bool {
    for i in 0..TENSOR_N { if t.im[i] != 0.0 { return true; } }
    false
}

fn sext29(v: u32) -> i64 {
    let x = (v & 0x1FFF_FFFF) as i64;
    if x & (1 << 28) != 0 { x - (1i64 << 29) } else { x }
}

impl Vm {
    fn execute(&mut self, cl: usize, ins: Instruction, _word: u64) -> Result<u64, Trap> {
        let pc = self.clusters[cl].pc;
        let mut next_pc = pc.wrapping_add(8);
        let op = ins.opcode.ok_or(Trap::IllegalEncoding)?;
        let mut cycles: u64 = 1;

        // Modelo de ráfaga para tload: la segunda carga independiente de una
        // pareja adyacente cuesta 1 ciclo; una carga aislada cuesta 16.
        if op == Opcode::Tload {
            let d = (ins.dst & 7) as u8;
            let c = &self.clusters[cl];
            cycles = if c.prev_tload && c.prev_tload_dst != d { 1 } else { 16 };
        }

        match op {
            Opcode::Nop => {}
            Opcode::Mov => {
                let c = &mut self.clusters[cl];
                let dst_is_sp = ins.dst >= 0x10 && ins.dst <= 0x17;
                let val: u64 = if ins.src2 == 0x3F {
                    ins.imm as u64
                } else if ins.src1 <= 0x0F {
                    c.r[(ins.src1 & 0x0F) as usize]
                } else if ins.src1 >= 0x10 && ins.src1 <= 0x17 {
                    c.sp[(ins.src1 & 7) as usize] as u64
                } else if ins.src1 >= 0x30 && ins.src1 <= 0x33 {
                    (ins.src1 - 0x30) as u64
                } else if ins.src1 == 0x04 {
                    ClusterId::CQpu.code() as u64
                } else { return Err(Trap::IllegalEncoding); };
                if dst_is_sp {
                    if val > 0x1F_FFFF { return Err(Trap::SramBounds); }
                    c.sp[(ins.dst & 7) as usize] = val as u32;
                } else if ins.dst <= 0x0F {
                    c.r[(ins.dst & 0x0F) as usize] = val;
                } else { return Err(Trap::IllegalEncoding); }
            }
            Opcode::Add | Opcode::Sub => {
                let c = &mut self.clusters[cl];
                if ins.dst > 0x0F || ins.src1 > 0x0F { return Err(Trap::IllegalEncoding); }
                let a = c.r[ins.src1 as usize];
                let b = if ins.src2 == 0x3F { ins.imm as u64 }
                    else if ins.src2 <= 0x0F { c.r[ins.src2 as usize] }
                    else { return Err(Trap::IllegalEncoding); };
                c.r[ins.dst as usize] = if op == Opcode::Add { a.wrapping_add(b) } else { a.wrapping_sub(b) };
            }
            Opcode::Cmp => {
                let c = &mut self.clusters[cl];
                if ins.src1 > 0x0F { return Err(Trap::IllegalEncoding); }
                let a = c.r[ins.src1 as usize];
                let b = if ins.src2 == 0x3F { ins.imm as u64 }
                    else if ins.src2 <= 0x0F { c.r[ins.src2 as usize] }
                    else { return Err(Trap::IllegalEncoding); };
                c.zf = a == b;
            }
            Opcode::Jmp => { next_pc = pc.wrapping_add(8).wrapping_add((sext29(ins.imm) * 8) as u64); }
            Opcode::Beq => {
                if self.clusters[cl].zf { next_pc = pc.wrapping_add(8).wrapping_add((sext29(ins.imm) * 8) as u64); }
            }
            Opcode::Bne => {
                if !self.clusters[cl].zf { next_pc = pc.wrapping_add(8).wrapping_add((sext29(ins.imm) * 8) as u64); }
            }
            Opcode::Ld64 => {
                let c = &mut self.clusters[cl];
                if ins.dst > 0x0F || ins.src1 < 0x10 || ins.src1 > 0x17 { return Err(Trap::IllegalEncoding); }
                let ea = c.sp[(ins.src1 & 7) as usize] as usize + ins.imm as usize;
                let v = read_u64_mem(c, ea)?;
                c.r[ins.dst as usize] = v;
            }
            Opcode::St64 => {
                let c = &mut self.clusters[cl];
                if ins.dst < 0x10 || ins.dst > 0x17 || ins.src1 > 0x0F { return Err(Trap::IllegalEncoding); }
                let ea = c.sp[(ins.dst & 7) as usize] as usize + ins.imm as usize;
                let v = c.r[ins.src1 as usize];
                write_u64_mem(c, ea, v)?;
            }
            Opcode::Iret => {
                // En este modelo el trap detiene el núcleo; iret solo es
                // válido si no hay trap activo.
                if self.last_trap != 0 { self.last_trap = 0; } else { return Err(Trap::IllegalState); }
            }
            Opcode::Halt => { self.clusters[cl].halted = true; }
            Opcode::DmaPref => {
                let c = &mut self.clusters[cl];
                if ins.dst < 0x10 || ins.dst > 0x17 { return Err(Trap::IllegalEncoding); }
                let len = c.r[(ins.src2 & 0x0F) as usize] as usize;
                let src = c.r[(ins.src1 & 0x0F) as usize] as usize;
                let ea = c.sp[(ins.dst & 7) as usize] as usize + ins.imm as usize;
                if len < 64 || len > SRAM_SIZE || len % 64 != 0 { return Err(Trap::IllegalData); }
                check_mem(c, ea, len, true)?;
                if src.checked_add(len).map_or(true, |e| e > SRAM_SIZE) { return Err(Trap::SramBounds); }
                check_mem(c, src, len, false)?;
                if ea % 64 != 0 { return Err(Trap::Alignment); }
                c.mem.copy_within(src..src + len, ea);
                cycles = 16 + (len as u64) / 64;
            }
            Opcode::Tload => {
                let dt = ins.dtype;
                // Codificación normativa: DST=Td, SRC1=SPx, SRC2=0.
                if dt == DType::None || ins.dst < 0x18 || ins.dst > 0x1F || ins.src1 < 0x10 || ins.src1 > 0x17 {
                    return Err(Trap::IllegalEncoding);
                }
                let ea = {
                    let c = &self.clusters[cl];
                    c.sp[(ins.src1 & 7) as usize] as usize + ins.imm as usize
                };
                let tmp = { let c = &self.clusters[cl]; decode_tile_from_cluster(c, ea, dt)? };
                let c = &mut self.clusters[cl];
                let ti = (ins.dst & 7) as usize;
                c.t[ti] = tmp;
                c.tag[ti] = dt;
            }
            Opcode::Tstore => {
                let dt = ins.dtype;
                if dt == DType::None || ins.dst < 0x10 || ins.dst > 0x17 || ins.src1 < 0x18 || ins.src1 > 0x1F {
                    return Err(Trap::IllegalEncoding);
                }
                let ti = (ins.src1 & 7) as usize;
                let mut buf = [0u8; 8192];
                let n = {
                    let c = &self.clusters[cl];
                    if c.tag[ti] != dt { return Err(Trap::IllegalData); }
                    encode_tile(&c.t[ti], dt, &mut buf)?
                };
                let c = &mut self.clusters[cl];
                let ea = c.sp[(ins.dst & 7) as usize] as usize + ins.imm as usize;
                if ea % 256 != 0 { return Err(Trap::Alignment); }
                check_mem(c, ea, n, true)?;
                c.mem[ea..ea + n].copy_from_slice(&buf[..n]);
                cycles = 16;
            }
            Opcode::SysMmul => {
                let dt = ins.dtype;
                if dt == DType::None { return Err(Trap::IllegalEncoding); }
                let a_idx = (ins.src1.wrapping_sub(0x18)) & 7;
                let b_idx = (ins.src2.wrapping_sub(0x18)) & 7;
                if ins.src1 < 0x18 || ins.src1 > 0x1F || ins.src2 < 0x18 || ins.src2 > 0x1F {
                    return Err(Trap::IllegalEncoding);
                }
                let mut cre = [0.0f32; TENSOR_N];
                let mut cim = [0.0f32; TENSOR_N];
                let complex = {
                    let c = &self.clusters[cl];
                    dt.is_complex() || tensor_is_complex(&c.t[a_idx as usize]) || tensor_is_complex(&c.t[b_idx as usize])
                };
                { let c = &self.clusters[cl]; gemm(&c.t[a_idx as usize], &c.t[b_idx as usize], complex, &mut cre, &mut cim); }
                let c = &mut self.clusters[cl];
                c.acc[0].re = cre; c.acc[0].im = cim;
                if ins.dst >= 0x18 && ins.dst <= 0x1F {
                    quantize_tensor(dt, &mut cre, &mut cim);
                    let ti = (ins.dst & 7) as usize;
                    c.t[ti].re = cre; c.t[ti].im = cim; c.tag[ti] = dt;
                } else if ins.dst >= 0x20 && ins.dst <= 0x23 {
                    let ai = (ins.dst & 3) as usize;
                    c.acc[ai].re = cre; c.acc[ai].im = cim;
                } else { return Err(Trap::IllegalEncoding); }
                cycles = 64;
            }
            Opcode::SysFused => {
                let dt = ins.dtype;
                if dt == DType::None || ins.src1 < 0x18 || ins.src1 > 0x1F || ins.src2 < 0x18 || ins.src2 > 0x1F
                    || ins.dst < 0x18 || ins.dst > 0x1F { return Err(Trap::IllegalEncoding); }
                let a_idx = (ins.src1 & 7) as usize;
                let b_idx = (ins.src2 & 7) as usize;
                let d_idx = (ins.dst & 7) as usize;
                let mut cre = [0.0f32; TENSOR_N];
                let mut cim = [0.0f32; TENSOR_N];
                let complex = {
                    let c = &self.clusters[cl];
                    dt.is_complex() || tensor_is_complex(&c.t[a_idx]) || tensor_is_complex(&c.t[b_idx])
                };
                { let c = &self.clusters[cl]; gemm(&c.t[a_idx], &c.t[b_idx], complex, &mut cre, &mut cim); }
                let c = &mut self.clusters[cl];
                c.acc[0].re = cre; c.acc[0].im = cim;
                apply_epilogue(ins.act, ins.norm, &mut cre, &mut cim);
                quantize_tensor(dt, &mut cre, &mut cim);
                // Inyección de fallo físico para el lazo Neural-to-Action:
                // un evento SEU en la salida del datapath fuerza un pico en
                // el elemento 0 del tile (visible para krn.act.if).
                if self.anomaly_inject && cl == 3 && dt == DType::I4 {
                    cre[0] = 7.0;
                }
                c.t[d_idx].re = cre; c.t[d_idx].im = cim; c.tag[d_idx] = dt;
                cycles = 68;
            }
            Opcode::SysAttn => {
                let dt = ins.dtype;
                if dt == DType::None || ins.src1 < 0x18 || ins.src1 > 0x1F || ins.src2 < 0x18 || ins.src2 > 0x1F
                    || ins.dst < 0x18 || ins.dst > 0x1F { return Err(Trap::IllegalEncoding); }
                let q = (ins.src1 & 7) as usize;
                let k = (ins.src2 & 7) as usize;
                let d = (ins.dst & 7) as usize;
                let mut cre = [0.0f32; TENSOR_N];
                let mut cim = [0.0f32; TENSOR_N];
                {
                    let c = &self.clusters[cl];
                    let complex = dt.is_complex() || tensor_is_complex(&c.t[q]) || tensor_is_complex(&c.t[k]);
                    gemm_nt(&c.t[q], &c.t[k], complex, &mut cre, &mut cim);
                }
                self.clusters[cl].acc[1].re = cre; self.clusters[cl].acc[1].im = cim;
                for row in 0..64 {
                    let base = row * 64;
                    let mut mx = -1.0e30f32;
                    for j in 0..64 { let v = cre[base + j] / 8.0; if v > mx { mx = v; } }
                    let mut s = 0.0f32;
                    for j in 0..64 { let e = fexp(cre[base + j] / 8.0 - mx); cre[base + j] = e; cim[base + j] = 0.0; s += e; }
                    for j in 0..64 { cre[base + j] /= s; }
                }
                quantize_tensor(dt, &mut cre, &mut cim);
                let c = &mut self.clusters[cl];
                c.t[d].re = cre; c.t[d].im = cim; c.tag[d] = dt;
                cycles = 80;
            }
            Opcode::SyncMem => { cycles = 4; }
            Opcode::SyncSys => { cycles = 8; }
            Opcode::NocTx => {
                let c = &mut self.clusters[cl];
                if ins.dst != 0x04 && !(ins.dst >= 0x30 && ins.dst <= 0x33) { return Err(Trap::IllegalEncoding); }
                if ins.src1 < 0x10 || ins.src1 > 0x17 { return Err(Trap::IllegalEncoding); }
                let ea = c.sp[(ins.src1 & 7) as usize] as usize + ins.imm as usize;
                if ea % 128 != 0 { return Err(Trap::Alignment); }
                check_mem(c, ea, 128, false)?;
                c.noc_last_frame.copy_from_slice(&c.mem[ea..ea + 128]);
                c.noc_last_len = 128;
                c.noc_pending = c.noc_pending.saturating_add(1);
                c.noc_tx_count = c.noc_tx_count.saturating_add(1);
                c.noc_last_dest = if ins.dst == 0x04 { 4 } else { (ins.dst & 3) as u8 };
                cycles = 32;
            }
            Opcode::NocRx => {
                let c = &mut self.clusters[cl];
                if ins.dst < 0x10 || ins.dst > 0x17 { return Err(Trap::IllegalEncoding); }
                if ins.src1 != 0x04 && !(ins.src1 >= 0x30 && ins.src1 <= 0x33) { return Err(Trap::IllegalEncoding); }
                let ea = c.sp[(ins.dst & 7) as usize] as usize + ins.imm as usize;
                if ea % 128 != 0 { return Err(Trap::Alignment); }
                check_mem(c, ea, 128, true)?;
                for i in 0..128 { c.mem[ea + i] = 0; }
                cycles = 32;
            }
            Opcode::SyncNoc => {
                self.clusters[cl].noc_pending = 0;
                self.clusters[cl].noc_last_len = 0;
                cycles = 16;
            }
            Opcode::TelemRd => {
                let inj = self.anomaly_inject;
                let bios_mask = self.bios_brick_mask;
                let c = &mut self.clusters[cl];
                if ins.dst < 0x10 || ins.dst > 0x17 || ins.src1 > 0x0F { return Err(Trap::IllegalEncoding); }
                let sel = c.r[ins.src1 as usize];
                if sel >> 16 != 0 { return Err(Trap::IllegalData); }
                let ea = c.sp[(ins.dst & 7) as usize] as usize + ins.imm as usize;
                if ea % 256 != 0 { return Err(Trap::Alignment); }
                check_mem(c, ea, 2048, true)?;
                if sel == TELEM_DISCOVERY_SEL {
                    // Hito 3: discovery de BIOS en 1 ciclo. Materializa la
                    // máscara de piezas como primera palabra u64 del tile.
                    for b in 0..2048 { c.mem[ea + b] = 0; }
                    c.mem[ea..ea + 8].copy_from_slice(&bios_mask.to_le_bytes());
                    c.bios_discovery_reads = c.bios_discovery_reads.saturating_add(1);
                    cycles = 1;
                } else {
                    let mut seed = 0x9E37_79B9u32 ^ ((sel as u32).wrapping_mul(2654435761))
                        ^ ((c.cycles as u32).wrapping_mul(2246822519)) ^ 0xA5A5_5A5A;
                    for i in 0..2048 {
                        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
                        let mut b = (seed >> 8) as u8;
                        if inj && i < 8 { b = 0x77; }
                        c.mem[ea + i] = b;
                    }
                    cycles = 8;
                }
            }
            Opcode::KrnActIf => {
                if ins.dst < 0x18 || ins.dst > 0x1F || ins.src1 > 0x0F { return Err(Trap::IllegalEncoding); }
                let c = &self.clusters[cl];
                let tn = (ins.dst & 7) as usize;
                let mut mx = 0.0f32;
                for i in 0..TENSOR_N {
                    let a = fabs(c.t[tn].re[i]);
                    if a > mx { mx = a; }
                }
                let thr = (c.r[ins.src1 as usize] as i64) as f32;
                if mx > thr {
                    next_pc = pc.wrapping_add(8).wrapping_add((sext29(ins.imm) * 8) as u64);
                }
            }
            Opcode::MmuSeal => {
                if cl != 3 { return Err(Trap::PrivViolation); }
                let c = &mut self.clusters[cl];
                if ins.dst < 0x10 || ins.dst > 0x17 || ins.src1 > 0x0F { return Err(Trap::IllegalEncoding); }
                let policy = c.r[ins.src1 as usize];
                if policy >> 3 != 0 { return Err(Trap::IllegalData); }
                let seal = policy & 1 != 0;
                let iso = policy & 2 != 0;
                if seal == iso { return Err(Trap::IllegalData); }
                let ea = c.sp[(ins.dst & 7) as usize] as usize + ins.imm as usize;
                if ea % PAGE_SIZE != 0 { return Err(Trap::Alignment); }
                if ea + PAGE_SIZE > SRAM_SIZE { return Err(Trap::SramBounds); }
                let pg = page_of(ea);
                if seal {
                    if c.pages[pg] == PagePerm::Isolated { /* no reabre */ }
                    else { c.pages[pg] = PagePerm::Sealed; }
                } else { c.pages[pg] = PagePerm::Isolated; }
                cycles = 32;
            }
            Opcode::ClkGate => {
                let mask = {
                    let c = &self.clusters[cl];
                    if ins.src1 > 0x0F { return Err(Trap::IllegalEncoding); }
                    c.r[ins.src1 as usize]
                };
                if mask >> 4 != 0 || (mask & 0x0F) == 0 { return Err(Trap::IllegalData); }
                if ins.dst >= 0x30 && ins.dst <= 0x33 {
                    let target = ins.dst - 0x30;
                    if cl != 3 && target != cl as u8 { return Err(Trap::PrivViolation); }
                    if target == cl as u8 { self.clusters[cl].gate_clocks = true; }
                } else if ins.dst == 0x04 {
                    if cl != 3 { return Err(Trap::PrivViolation); }
                } else { return Err(Trap::IllegalEncoding); }
                cycles = 8;
            }

            // ---------------- QPU ----------------
            Opcode::QpuTopo => {
                let cfg = { let c = &self.clusters[cl]; c.r[(ins.src1 & 0x0F) as usize] };
                cycles = self.qpu_topo(cfg)? as u64;
            }
            Opcode::QpuGate => {
                let q0 = ins.dst & 0x07;
                let q1 = ins.src1 & 0x07;
                let theta = sext29(ins.imm) as i32; // miliradianes
                cycles = self.qpu_gate(ins.act, theta, q0, q1)? as u64;
            }
            Opcode::QpuMeas => {
                let mask = { let c = &self.clusters[cl]; c.r[(ins.src1 & 0x0F) as usize] as u32 };
                let td = (ins.dst & 7) as usize;
                let mut vals = [0.0f32; 8];
                let ns = self.qpu_measure(mask, &mut vals)?;
                let c = &mut self.clusters[cl];
                for i in 0..TENSOR_N { c.t[td].re[i] = 0.0; c.t[td].im[i] = 0.0; }
                for q in 0..8 { c.t[td].re[q] = vals[q]; }
                c.tag[td] = DType::I4;
                cycles = ns.max(1) as u64;
            }
            Opcode::QpuSync => {
                let ns = self.qpu_sync()?;
                cycles = ns.max(1) as u64;
            }

            // ---------------- Supercálculo / bio / geometría ----------------
            _ if op.is_supercalc() => {
                cycles = self.execute_super(op, &ins)?;
            }
            _ => return Err(Trap::IllegalInstruction),
        }

        let c = &mut self.clusters[cl];
        if !c.halted { c.pc = next_pc; }
        if op == Opcode::Tload {
            c.prev_tload = true;
            c.prev_tload_dst = (ins.dst & 7) as u8;
        } else {
            c.prev_tload = false;
        }
        Ok(cycles)
    }
}

// -------------------------------------------------------------------------
// Nodo coprocesador C_QPU (hasta 8 qubits, estado |0...0>)
// -------------------------------------------------------------------------

fn qpu_next_rng(q: &mut Qpu) -> u32 {
    q.rng = q.rng.wrapping_mul(1664525).wrapping_add(1013904223);
    q.rng
}

fn normalize_state(state: &mut [Complex; STATE_N]) {
    let mut n = 0.0f32;
    for i in 0..STATE_N { n += state[i].norm2(); }
    if n > 0.0 {
        let inv = 1.0 / fsqrt(n);
        for i in 0..STATE_N { state[i] = state[i].scale(inv); }
    }
}

fn apply_u2(state: &mut [Complex; STATE_N], q: u8, u00: Complex, u01: Complex, u10: Complex, u11: Complex) {
    let bit = 1usize << q;
    for base in 0..STATE_N {
        if base & bit == 0 {
            let i0 = base;
            let i1 = base | bit;
            let a = state[i0];
            let b = state[i1];
            state[i0] = u00.mul(a).add(u01.mul(b));
            state[i1] = u10.mul(a).add(u11.mul(b));
        }
    }
}

fn apply_gate_matrix(state: &mut [Complex; STATE_N], act: Act, theta: f32, q0: u8, q1: u8) {
    match act.code() {
        4 => { // RX
            let (s, c) = fsin_cos(theta * 0.5);
            let ci = Complex::new(0.0, -s);
            apply_u2(state, q0, Complex::new(c, 0.0), ci, ci, Complex::new(c, 0.0));
        }
        5 => { // RY
            let (s, c) = fsin_cos(theta * 0.5);
            apply_u2(state, q0, Complex::new(c, 0.0), Complex::new(-s, 0.0),
                     Complex::new(s, 0.0), Complex::new(c, 0.0));
        }
        6 => { // RZ
            let (s, c) = fsin_cos(-theta * 0.5);
            let p0 = Complex::new(c, s);
            let (s2, c2) = fsin_cos(theta * 0.5);
            let p1 = Complex::new(c2, s2);
            let bit = 1usize << q0;
            for i in 0..STATE_N {
                state[i] = if i & bit == 0 { state[i].mul(p0) } else { state[i].mul(p1) };
            }
        }
        7 => { // H
            let s = 0.707_106_78f32;
            let h = Complex::new(s, 0.0);
            let mh = Complex::new(-s, 0.0);
            apply_u2(state, q0, h, h, h, mh);
        }
        8 => { // CNOT
            let cbit = 1usize << q0;
            let tbit = 1usize << q1;
            if q0 != q1 {
                for i in 0..STATE_N {
                    if i & cbit != 0 && i & tbit == 0 {
                        let j = i | tbit;
                        let tmp = state[i]; state[i] = state[j]; state[j] = tmp;
                    }
                }
            }
        }
        9 => { // CZ
            let m = (1usize << q0) | (1usize << q1);
            for i in 0..STATE_N {
                if i & m == m && q0 != q1 { state[i] = state[i].scale(-1.0); }
            }
        }
        10 => { // PHASE controlada
            let (s, c) = fsin_cos(theta);
            let phase = Complex::new(c, s);
            let m = (1usize << q0) | (1usize << q1);
            for i in 0..STATE_N {
                if i & m == m && q0 != q1 { state[i] = state[i].mul(phase); }
            }
        }
        _ => {}
    }
    normalize_state(state);
}

impl Vm {
    fn qpu_ensure(&mut self) -> Result<(), Trap> {
        if !self.profile.is_qpu() { return Err(Trap::IllegalState); }
        if !self.qpu.initialised {
            for i in 0..STATE_N { self.qpu.state[i] = Complex::ZERO; }
            self.qpu.state[0] = Complex::ONE;
            self.qpu.n_qubits = if self.profile.max_qubits == 0 { 8 } else { self.profile.max_qubits };
            self.qpu.initialised = true;
        }
        Ok(())
    }

    fn qpu_topo(&mut self, cfg: u64) -> Result<u32, Trap> {
        self.qpu_ensure()?;
        if self.profile.mobility == Mobility::FixedLattice && cfg != 0 {
            return Err(Trap::IllegalState);
        }
        if cfg > 15 { return Err(Trap::IllegalData); }
        if self.qpu.alive {
            // Reconfigurar reinicia la ventana coherente y preserva el contador
            // físico total.
        }
        for i in 0..STATE_N { self.qpu.state[i] = Complex::ZERO; }
        self.qpu.state[0] = Complex::ONE;
        self.qpu.alive = true;
        self.qpu.elapsed_ns = 0;
        self.qpu.topology_cfg = cfg as u32;
        self.qpu.last_syndrome = 0;
        let lat = self.profile.topo_ns;
        self.qpu.elapsed_ns = self.qpu.elapsed_ns.saturating_add(lat);
        self.qpu.total_ns += lat as u64;
        Ok(lat)
    }

    fn qpu_gate(&mut self, act: Act, theta_mrad: i32, q0: u8, q1: u8) -> Result<u32, Trap> {
        self.qpu_ensure()?;
        if !self.qpu.alive { return Err(Trap::IllegalState); }
        let mut native = [NativeGate { kind: NativeKind::Rz, q0: 0, q1: 0, angle_mrad: 0 }; 8];
        let n = self.profile.decompose_gate(act, theta_mrad, q0, q1, &mut native)?;
        let lat = (n as u32).saturating_mul(self.profile.gate_ns);
        let theta = theta_mrad as f32 / 1000.0;
        apply_gate_matrix(&mut self.qpu.state, act, theta, q0, q1);
        if self.qpu.noise || self.qpu_noise_inject {
            let r = qpu_next_rng(&mut self.qpu);
            let nq = self.qpu.n_qubits.clamp(1, 8);
            let q = (r & 7) as u8 % nq;
            // Error coherente determinista de baja amplitud.
            apply_gate_matrix(&mut self.qpu.state, Act::RX, 0.035 + ((r >> 8) & 7) as f32 * 0.005, q, 0);
        }
        self.qpu.gates += 1;
        self.qpu.native_ops += n as u32;
        self.qpu.elapsed_ns = self.qpu.elapsed_ns.saturating_add(lat);
        self.qpu.total_ns += lat as u64;
        Ok(lat)
    }

    fn qpu_measure(&mut self, mask: u32, out: &mut [f32; 8]) -> Result<u32, Trap> {
        self.qpu_ensure()?;
        for i in 0..8 { out[i] = 0.0; }
        if !self.qpu.alive { return Err(Trap::IllegalState); }
        let nq = self.qpu.n_qubits.clamp(1, 8);
        let mut syndrome = 0u32;
        for q in 0..nq {
            if mask & (1 << q) == 0 { continue; }
            let bit = 1usize << q;
            let mut p1 = 0.0f32;
            for i in 0..STATE_N { if i & bit != 0 { p1 += self.qpu.state[i].norm2(); } }
            let p1 = p1.clamp(0.0, 1.0);
            let r = (qpu_next_rng(&mut self.qpu) as f32) / 4294967296.0;
            let mut outcome = if r < p1 { 1u32 } else { 0u32 };
            // Colapso y normalización.
            let mut norm = 0.0f32;
            for i in 0..STATE_N {
                let keep = if outcome == 1 { i & bit != 0 } else { i & bit == 0 };
                if !keep { self.qpu.state[i] = Complex::ZERO; }
                else { norm += self.qpu.state[i].norm2(); }
            }
            if norm > 0.0 {
                let inv = 1.0 / fsqrt(norm);
                for i in 0..STATE_N { self.qpu.state[i] = self.qpu.state[i].scale(inv); }
            }
            if self.qpu.noise || self.qpu_noise_inject {
                if qpu_next_rng(&mut self.qpu) & 0x1F == 0 { outcome ^= 1; }
            }
            out[q as usize] = outcome as f32;
            if outcome != 0 { syndrome |= 1 << q; }
        }
        self.qpu.last_syndrome = syndrome;
        self.qpu.measurements += 1;
        let lat = self.profile.readout_ns;
        self.qpu.elapsed_ns = self.qpu.elapsed_ns.saturating_add(lat);
        self.qpu.total_ns += lat as u64;
        Ok(lat)
    }

    fn qpu_sync(&mut self) -> Result<u32, Trap> {
        self.qpu_ensure()?;
        self.profile.check_coherence(self.qpu.elapsed_ns)?;
        self.qpu.alive = false;
        Ok(1)
    }
}

// -------------------------------------------------------------------------
// Motores de supercálculo, biocálculo y geometría compleja
// -------------------------------------------------------------------------

fn fft1_64(a: &mut [Complex; 64]) {
    let mut j = 0usize;
    for i in 1..64 {
        let mut bit = 32usize;
        while j & bit != 0 { j ^= bit; bit >>= 1; }
        j ^= bit;
        if i < j { let tmp = a[i]; a[i] = a[j]; a[j] = tmp; }
    }
    let mut len = 2usize;
    while len <= 64 {
        let ang = -6.283_185_307f32 / (len as f32);
        let (s, c) = fsin_cos(ang);
        let wlen = Complex::new(c, s);
        let half = len / 2;
        let mut base = 0usize;
        while base < 64 {
            let mut w = Complex::ONE;
            for k in 0..half {
                let u = a[base + k];
                let v = a[base + k + half].mul(w);
                a[base + k] = u.add(v);
                a[base + k + half] = u.sub(v);
                w = w.mul(wlen);
            }
            base += len;
        }
        len <<= 1;
    }
}

impl Vm {
    fn execute_super(&mut self, op: Opcode, ins: &Instruction) -> Result<u64, Trap> {
        let cl = self.current as usize;
        match op {
            Opcode::MathFft => {
                if ins.dst < 0x18 || ins.dst > 0x1F || ins.src1 < 0x18 || ins.src1 > 0x1F {
                    return Err(Trap::IllegalEncoding);
                }
                let di = (ins.dst & 7) as usize;
                let si = (ins.src1 & 7) as usize;
                let mut re = [0.0f32; TENSOR_N];
                let mut im = [0.0f32; TENSOR_N];
                {
                    let c = &self.clusters[cl];
                    let src = &c.t[si];
                    for row in 0..64 {
                        let mut line = [Complex::ZERO; 64];
                        for col in 0..64 {
                            let idx = row * 64 + col;
                            line[col] = Complex::new(src.re[idx], src.im[idx]);
                        }
                        fft1_64(&mut line);
                        for col in 0..64 { let idx = row * 64 + col; re[idx] = line[col].re; im[idx] = line[col].im; }
                    }
                    for col in 0..64 {
                        let mut line = [Complex::ZERO; 64];
                        for row in 0..64 { let idx = row * 64 + col; line[row] = Complex::new(re[idx], im[idx]); }
                        fft1_64(&mut line);
                        for row in 0..64 { let idx = row * 64 + col; re[idx] = line[row].re; im[idx] = line[row].im; }
                    }
                }
                let c = &mut self.clusters[cl];
                c.t[di].re = re; c.t[di].im = im; c.tag[di] = ins.dtype;
                Ok(4096)
            }
            Opcode::MathCordic => {
                if ins.dst < 0x18 || ins.dst > 0x1F || ins.src1 < 0x18 || ins.src1 > 0x1F || ins.src2 > 0x0F {
                    return Err(Trap::IllegalEncoding);
                }
                let di = (ins.dst & 7) as usize;
                let si = (ins.src1 & 7) as usize;
                let theta_mrad = { let c = &self.clusters[cl]; c.r[ins.src2 as usize] as i32 };
                let theta = theta_mrad as f32 / 1000.0;
                let mut re = [0.0f32; TENSOR_N];
                let mut im = [0.0f32; TENSOR_N];
                if ins.act.code() == 1 {
                    re[0] = fcosh(theta);
                    re[1] = fsinh(theta);
                } else {
                    let (s, co) = fsin_cos(theta);
                    let c = &self.clusters[cl];
                    let src = &c.t[si];
                    for i in 0..TENSOR_N {
                        re[i] = src.re[i] * co - src.im[i] * s;
                        im[i] = src.re[i] * s + src.im[i] * co;
                    }
                }
                let c = &mut self.clusters[cl];
                c.t[di].re = re; c.t[di].im = im; c.tag[di] = ins.dtype;
                Ok(64)
            }
            Opcode::MathPde => {
                if ins.dst < 0x18 || ins.dst > 0x1F || ins.src1 < 0x10 || ins.src1 > 0x17 {
                    return Err(Trap::IllegalEncoding);
                }
                let di = (ins.dst & 7) as usize;
                let tmp = {
                    let c = &self.clusters[cl];
                    let ea = c.sp[(ins.src1 & 7) as usize] as usize + ins.imm as usize;
                    decode_tile_from_cluster(c, ea, ins.dtype)?
                };
                let mut re = [0.0f32; TENSOR_N];
                let mut im = [0.0f32; TENSOR_N];
                let mode = ins.act.code();
                for row in 0..64 {
                    for col in 0..64 {
                        let idx = row * 64 + col;
                        let c0 = tmp.re[idx];
                        let up = if row > 0 { tmp.re[(row - 1) * 64 + col] } else { c0 };
                        let dn = if row < 63 { tmp.re[(row + 1) * 64 + col] } else { c0 };
                        let lf = if col > 0 { tmp.re[row * 64 + col - 1] } else { c0 };
                        let rt = if col < 63 { tmp.re[row * 64 + col + 1] } else { c0 };
                        if mode == 1 { re[idx] = up + dn + lf + rt - 4.0 * c0; }
                        else {
                            let gx = rt - lf;
                            let gy = dn - up;
                            re[idx] = fsqrt(gx * gx + gy * gy);
                        }
                    }
                }
                let c = &mut self.clusters[cl];
                c.t[di].re = re; c.t[di].im = im; c.tag[di] = ins.dtype;
                Ok(2048)
            }
            Opcode::QpuContract => {
                if ins.dst < 0x18 || ins.dst > 0x1F || ins.src1 < 0x18 || ins.src1 > 0x1F
                    || ins.src2 < 0x18 || ins.src2 > 0x1F { return Err(Trap::IllegalEncoding); }
                let di = (ins.dst & 7) as usize;
                let ai = (ins.src1 & 7) as usize;
                let bi = (ins.src2 & 7) as usize;
                let mut re = [0.0f32; TENSOR_N];
                let mut im = [0.0f32; TENSOR_N];
                {
                    let c = &self.clusters[cl];
                    let a = &c.t[ai]; let b = &c.t[bi];
                    for i1 in 0..8 { for j1 in 0..8 { for i2 in 0..8 { for j2 in 0..8 {
                        let av = Complex::new(a.re[i1 * 64 + j1], a.im[i1 * 64 + j1]);
                        let bv = Complex::new(b.re[i2 * 64 + j2], b.im[i2 * 64 + j2]);
                        let p = av.mul(bv);
                        let idx = (i1 * 8 + i2) * 64 + (j1 * 8 + j2);
                        re[idx] = p.re; im[idx] = p.im;
                    }}}}
                }
                let c = &mut self.clusters[cl];
                c.t[di].re = re; c.t[di].im = im; c.tag[di] = ins.dtype;
                Ok(1024)
            }
            Opcode::BioAlign => {
                if ins.dst < 0x18 || ins.dst > 0x1F || ins.src1 < 0x18 || ins.src1 > 0x1F
                    || ins.src2 < 0x18 || ins.src2 > 0x1F { return Err(Trap::IllegalEncoding); }
                let di = (ins.dst & 7) as usize;
                let ai = (ins.src1 & 7) as usize;
                let bi = (ins.src2 & 7) as usize;
                let mut sa = [0i16; 64];
                let mut sb = [0i16; 64];
                {
                    let c = &self.clusters[cl];
                    for i in 0..64 {
                        sa[i] = round_ties_even(c.t[ai].re[i]) as i16;
                        sb[i] = round_ties_even(c.t[bi].re[i]) as i16;
                    }
                }
                let mut dp = [0i16; 65 * 65];
                let mut re = [0.0f32; TENSOR_N];
                let mut im = [0.0f32; TENSOR_N];
                for i in 1..=64usize {
                    for j in 1..=64usize {
                        let sc = if sa[i - 1] == sb[j - 1] { 2i16 } else { -1i16 };
                        let diag = dp[(i - 1) * 65 + (j - 1)] + sc;
                        let up = dp[(i - 1) * 65 + j] - 2;
                        let left = dp[i * 65 + (j - 1)] - 2;
                        let mut v = diag;
                        if up > v { v = up; }
                        if left > v { v = left; }
                        if v < 0 { v = 0; }
                        dp[i * 65 + j] = v;
                        re[(i - 1) * 64 + (j - 1)] = v as f32;
                    }
                }
                let c = &mut self.clusters[cl];
                c.t[di].re = re; c.t[di].im = im; c.tag[di] = ins.dtype;
                Ok(2048)
            }
            Opcode::BioStoch => {
                if ins.dst < 0x18 || ins.dst > 0x1F || ins.src1 < 0x18 || ins.src1 > 0x1F || ins.src2 > 0x0F {
                    return Err(Trap::IllegalEncoding);
                }
                let di = (ins.dst & 7) as usize;
                let si = (ins.src1 & 7) as usize;
                let mut seed = { let c = &self.clusters[cl]; c.r[ins.src2 as usize] as u32 };
                if seed == 0 { seed = 0xC0FFEE11; }
                let mut re = [0.0f32; TENSOR_N];
                let mut im = [0.0f32; TENSOR_N];
                {
                    let c = &self.clusters[cl];
                    re.copy_from_slice(&c.t[si].re);
                    im.copy_from_slice(&c.t[si].im);
                }
                for i in 0..TENSOR_N {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let u = ((seed >> 8) as f32) / 16777216.0 - 0.5;
                    re[i] += u * 0.02;
                }
                let c = &mut self.clusters[cl];
                c.t[di].re = re; c.t[di].im = im; c.tag[di] = ins.dtype;
                Ok(512)
            }
            Opcode::GeoPyth => {
                if ins.dst < 0x18 || ins.dst > 0x1F || ins.src1 < 0x18 || ins.src1 > 0x1F {
                    return Err(Trap::IllegalEncoding);
                }
                let di = (ins.dst & 7) as usize;
                let ai = (ins.src1 & 7) as usize;
                let mode = ins.act.code();
                let value;
                {
                    let c = &self.clusters[cl];
                    let a = &c.t[ai];
                    if mode == 0 {
                        let mut s = 0.0f32;
                        for i in 0..TENSOR_N { s += a.re[i] * a.re[i] + a.im[i] * a.im[i]; }
                        value = fsqrt(s);
                    } else {
                        if ins.src2 < 0x18 || ins.src2 > 0x1F { return Err(Trap::IllegalEncoding); }
                        let bi = (ins.src2 & 7) as usize;
                        let b = &c.t[bi];
                        let mut s = 0.0f32;
                        for i in 0..TENSOR_N {
                            let dr = a.re[i] - b.re[i]; let di2 = a.im[i] - b.im[i];
                            s += dr * dr + di2 * di2;
                        }
                        let d = fsqrt(s);
                        value = if mode == 1 { d } else { facosh(1.0 + d * d * 0.5) };
                    }
                }
                let mut re = [0.0f32; TENSOR_N];
                let mut im = [0.0f32; TENSOR_N];
                re[0] = value;
                let c = &mut self.clusters[cl];
                c.t[di].re = re; c.t[di].im = im; c.tag[di] = DType::Fp8;
                Ok(128)
            }
            Opcode::GeoVec => {
                if ins.dst < 0x18 || ins.dst > 0x1F || ins.src1 < 0x18 || ins.src1 > 0x1F {
                    return Err(Trap::IllegalEncoding);
                }
                let di = (ins.dst & 7) as usize;
                let ai = (ins.src1 & 7) as usize;
                let mode = ins.act.code();
                let mut a = [0.0f32; 9];
                let mut b = [0.0f32; 9];
                {
                    let c = &self.clusters[cl];
                    for i in 0..9 {
                        a[i] = c.t[ai].re[i];
                        if ins.src2 >= 0x18 && ins.src2 <= 0x1F { b[i] = c.t[(ins.src2 & 7) as usize].re[i]; }
                    }
                }
                let mut re = [0.0f32; TENSOR_N];
                let mut im = [0.0f32; TENSOR_N];
                match mode {
                    1 => { // producto cruz
                        if ins.src2 < 0x18 || ins.src2 > 0x1F { return Err(Trap::IllegalEncoding); }
                        re[0] = a[1] * b[2] - a[2] * b[1];
                        re[1] = a[2] * b[0] - a[0] * b[2];
                        re[2] = a[0] * b[1] - a[1] * b[0];
                    }
                    2 => { // wedge / producto exterior 3x3
                        if ins.src2 < 0x18 || ins.src2 > 0x1F { return Err(Trap::IllegalEncoding); }
                        for i in 0..3 { for j in 0..3 { re[i * 3 + j] = a[i] * b[j] - b[i] * a[j]; } }
                    }
                    3 => { // rotación por cuaternión (w,x,y,z en Tb)
                        if ins.src2 < 0x18 || ins.src2 > 0x1F { return Err(Trap::IllegalEncoding); }
                        let mut qn = fsqrt(b[3] * b[3] + b[4] * b[4] + b[5] * b[5] + b[6] * b[6]);
                        if qn < 1e-9 { qn = 1.0; }
                        let w = b[3] / qn; let x = b[4] / qn; let y = b[5] / qn; let z = b[6] / qn;
                        let vx = a[0]; let vy = a[1]; let vz = a[2];
                        // v' = v + 2*w*(q_v × v) + 2*(q_v × (q_v × v))
                        let cx = y * vz - z * vy; let cy = z * vx - x * vz; let cz = x * vy - y * vx;
                        let ccx = y * cz - z * cy; let ccy = z * cx - x * cz; let ccz = x * cy - y * cx;
                        re[0] = vx + 2.0 * (w * cx + ccx);
                        re[1] = vy + 2.0 * (w * cy + ccy);
                        re[2] = vz + 2.0 * (w * cz + ccz);
                    }
                    4 => { // esfera de Bloch -> matriz densidad 2x2
                        let n = fsqrt(a[0] * a[0] + a[1] * a[1] + a[2] * a[2]);
                        let (x, y, z) = if n > 1e-9 { (a[0] / n, a[1] / n, a[2] / n) } else { (0.0, 0.0, 1.0) };
                        re[0] = 0.5 * (1.0 + z);
                        re[1] = 0.5 * (1.0 - z);
                        re[2] = 0.5 * x; im[2] = -0.5 * y;
                        re[3] = 0.5 * x; im[3] = 0.5 * y;
                    }
                    _ => return Err(Trap::IllegalEncoding),
                }
                let c = &mut self.clusters[cl];
                c.t[di].re = re; c.t[di].im = im; c.tag[di] = DType::Fp8;
                Ok(128)
            }
            Opcode::GeoQuad => {
                if ins.dst < 0x20 || ins.dst > 0x23 || ins.src1 < 0x18 || ins.src1 > 0x1F
                    || ins.src2 < 0x18 || ins.src2 > 0x1F { return Err(Trap::IllegalEncoding); }
                let dk = (ins.dst & 3) as usize;
                let ai = (ins.src1 & 7) as usize;
                let bi = (ins.src2 & 7) as usize;
                let value;
                {
                    let c = &self.clusters[cl];
                    let v = &c.t[ai];
                    let m = &c.t[bi];
                    let mut s = 0.0f32;
                    for i in 0..64 {
                        let vi = v.re[i];
                        if vi == 0.0 { continue; }
                        let mut row = 0.0f32;
                        for j in 0..64 { row += m.re[i * 64 + j] * v.re[j]; }
                        s += vi * row;
                    }
                    value = s;
                }
                let c = &mut self.clusters[cl];
                for i in 0..TENSOR_N { c.acc[dk].re[i] = 0.0; c.acc[dk].im[i] = 0.0; }
                c.acc[dk].re[0] = value;
                Ok(512)
            }
            Opcode::GeoProj => {
                if ins.dst < 0x18 || ins.dst > 0x1F || ins.src1 < 0x18 || ins.src1 > 0x1F {
                    return Err(Trap::IllegalEncoding);
                }
                let di = (ins.dst & 7) as usize;
                let ai = (ins.src1 & 7) as usize;
                let mode = ins.act.code();
                let mut a = [0.0f32; 3];
                let mut b = [0.0f32; 3];
                {
                    let c = &self.clusters[cl];
                    for i in 0..3 { a[i] = c.t[ai].re[i]; }
                    if ins.src2 >= 0x18 && ins.src2 <= 0x1F {
                        for i in 0..3 { b[i] = c.t[(ins.src2 & 7) as usize].re[i]; }
                    }
                }
                let mut re = [0.0f32; TENSOR_N];
                let mut im = [0.0f32; TENSOR_N];
                if mode == 1 {
                    if ins.src2 < 0x18 || ins.src2 > 0x1F { return Err(Trap::IllegalEncoding); }
                    let bb = b[0] * b[0] + b[1] * b[1] + b[2] * b[2];
                    let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
                    let k = if bb > 0.0 { dot / bb } else { 0.0 };
                    re[0] = a[0] - k * b[0]; re[1] = a[1] - k * b[1]; re[2] = a[2] - k * b[2];
                } else {
                    let den = 1.0 - a[2];
                    if fabs(den) > 1e-6 { re[0] = a[0] / den; re[1] = a[1] / den; }
                }
                let c = &mut self.clusters[cl];
                c.t[di].re = re; c.t[di].im = im; c.tag[di] = DType::Fp8;
                Ok(256)
            }
            _ => Err(Trap::IllegalInstruction),
        }
    }
}
