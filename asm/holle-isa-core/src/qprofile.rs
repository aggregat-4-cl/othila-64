//! Descriptores de perfil hardware `.qprf` (Othila Profile) y motor de
//! validación temporal.
//!
//! Formato `clave=valor` idéntico al histórico `.qdrv`; el parser y la CLI
//! aceptan también ficheros `.qdrv` heredados sin cambios (compatibilidad
//! retroactiva interna).

use crate::isa::{Act, Trap};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Substrate { Silicon, Rubidium, Photonic, Cryogenic }

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Mobility { DynamicTweezers, StreamPipeline, FixedLattice }

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct QProfile {
    name: [u8; 32],
    name_len: u8,
    pub substrate: Substrate,
    pub mobility: Mobility,
    pub coherence_ns: u32,
    pub gate_ns: u32,
    pub readout_ns: u32,
    pub topo_ns: u32,
    pub max_qubits: u8,
    pub native_mask: u32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ProfileError { pub line: u32, pub code: &'static str }

// Bits de NATIVE=...
pub const NAT_RX: u32 = 1 << 0;
pub const NAT_RY: u32 = 1 << 1;
pub const NAT_RZ: u32 = 1 << 2;
pub const NAT_H: u32 = 1 << 3;
pub const NAT_CNOT: u32 = 1 << 4;
pub const NAT_CZ: u32 = 1 << 5;
pub const NAT_PHASE: u32 = 1 << 6;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum NativeKind { Rx, Ry, Rz, H, Cnot, Cz, Phase }

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct NativeGate {
    pub kind: NativeKind, pub q0: u8, pub q1: u8, pub angle_mrad: i32,
}

impl QProfile {
    pub fn name(&self) -> &str { core::str::from_utf8(&self.name[..self.name_len as usize]).unwrap_or("") }

    pub const fn silicon_gen9() -> Self {
        let mut name = [0u8; 32];
        let b = b"silicon_gen9";
        let mut i = 0; while i < b.len() { name[i] = b[i]; i += 1; }
        Self { name, name_len: b.len() as u8, substrate: Substrate::Silicon,
            mobility: Mobility::StreamPipeline, coherence_ns: 0, gate_ns: 0,
            readout_ns: 0, topo_ns: 0, max_qubits: 0, native_mask: 0 }
    }
    pub const fn rubidium() -> Self {
        let mut name = [0u8; 32];
        let b = b"qpu_rubidium_tweezers";
        let mut i = 0; while i < b.len() { name[i] = b[i]; i += 1; }
        Self { name, name_len: b.len() as u8, substrate: Substrate::Rubidium,
            mobility: Mobility::DynamicTweezers, coherence_ns: 6400, gate_ns: 120,
            readout_ns: 180, topo_ns: 420, max_qubits: 8,
            native_mask: NAT_RY | NAT_RZ | NAT_CZ }
    }
    pub const fn photonic() -> Self {
        let mut name = [0u8; 32];
        let b = b"qpu_photonic";
        let mut i = 0; while i < b.len() { name[i] = b[i]; i += 1; }
        Self { name, name_len: b.len() as u8, substrate: Substrate::Photonic,
            mobility: Mobility::StreamPipeline, coherence_ns: 2200, gate_ns: 35,
            readout_ns: 60, topo_ns: 90, max_qubits: 8,
            native_mask: NAT_RZ | NAT_H | NAT_CZ }
    }
    pub const fn cryogenic() -> Self {
        let mut name = [0u8; 32];
        let b = b"qpu_cryogenic";
        let mut i = 0; while i < b.len() { name[i] = b[i]; i += 1; }
        Self { name, name_len: b.len() as u8, substrate: Substrate::Cryogenic,
            mobility: Mobility::FixedLattice, coherence_ns: 50000, gate_ns: 20,
            readout_ns: 40, topo_ns: 300, max_qubits: 8,
            native_mask: NAT_RX | NAT_RY | NAT_RZ | NAT_H | NAT_CNOT | NAT_CZ | NAT_PHASE }
    }

    pub fn from_str(text: &str) -> Result<Self, ProfileError> {
        let mut p = QProfile::silicon_gen9();
        let mut got_substrate = false;
        let mut line_no = 0u32;
        for raw in text.lines() {
            line_no += 1;
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') { continue; }
            let eq = line.find('=').ok_or(ProfileError { line: line_no, code: "QDRV_SYNTAX" })?;
            let key = line[..eq].trim();
            let val = line[eq + 1..].trim();
            if key.eq_ignore_ascii_case("name") {
                let b = val.as_bytes();
                if b.len() > 32 { return Err(ProfileError { line: line_no, code: "QDRV_NAME_LONG" }); }
                p.name = [0u8; 32]; p.name[..b.len()].copy_from_slice(b); p.name_len = b.len() as u8;
            } else if key.eq_ignore_ascii_case("substrate") {
                let lv = LowerBuf::new(val);
                p.substrate = if lv.eq("silicon") || lv.eq("silicon_gen9") { Substrate::Silicon }
                    else if lv.eq("rubidium") || lv.eq("rubidium_tweezers") || lv.eq("neutral_atoms") { Substrate::Rubidium }
                    else if lv.eq("photonic") || lv.eq("photonic_fusion") { Substrate::Photonic }
                    else if lv.eq("cryogenic") || lv.eq("superconducting") { Substrate::Cryogenic }
                    else { return Err(ProfileError { line: line_no, code: "QDRV_SUBSTRATE" }); };
                got_substrate = true;
            } else if key.eq_ignore_ascii_case("mobility") {
                let lv = LowerBuf::new(val);
                p.mobility = if lv.eq("dynamic_tweezers") { Mobility::DynamicTweezers }
                    else if lv.eq("stream_pipeline") { Mobility::StreamPipeline }
                    else if lv.eq("fixed_lattice") { Mobility::FixedLattice }
                    else { return Err(ProfileError { line: line_no, code: "QDRV_MOBILITY" }); };
            } else if key.eq_ignore_ascii_case("COHERENCE_NS") {
                p.coherence_ns = parse_u32(val).ok_or(ProfileError { line: line_no, code: "QDRV_NUM" })?;
            } else if key.eq_ignore_ascii_case("GATE_NS") {
                p.gate_ns = parse_u32(val).ok_or(ProfileError { line: line_no, code: "QDRV_NUM" })?;
            } else if key.eq_ignore_ascii_case("READOUT_NS") {
                p.readout_ns = parse_u32(val).ok_or(ProfileError { line: line_no, code: "QDRV_NUM" })?;
            } else if key.eq_ignore_ascii_case("TOPO_NS") {
                p.topo_ns = parse_u32(val).ok_or(ProfileError { line: line_no, code: "QDRV_NUM" })?;
            } else if key.eq_ignore_ascii_case("MAX_QUBITS") {
                let q = parse_u32(val).ok_or(ProfileError { line: line_no, code: "QDRV_NUM" })?;
                if q > 8 { return Err(ProfileError { line: line_no, code: "QDRV_QUBITS" }); }
                p.max_qubits = q as u8;
            } else if key.eq_ignore_ascii_case("NATIVE") {
                let mut mask = 0u32;
                for tok in val.split(',') {
                    let t = tok.trim();
                    if t.is_empty() { continue; }
                    let lv = LowerBuf::new(t);
                    mask |= if lv.eq("rx") { NAT_RX } else if lv.eq("ry") { NAT_RY }
                        else if lv.eq("rz") { NAT_RZ } else if lv.eq("h") { NAT_H }
                        else if lv.eq("cnot") { NAT_CNOT } else if lv.eq("cz") { NAT_CZ }
                        else if lv.eq("phase") { NAT_PHASE }
                        else { return Err(ProfileError { line: line_no, code: "QDRV_NATIVE" }); };
                }
                p.native_mask = mask;
            } else if key.eq_ignore_ascii_case("version") || key.eq_ignore_ascii_case("description") {
                // Metadatos informativos.
            } else {
                return Err(ProfileError { line: line_no, code: "QDRV_KEY" });
            }
        }
        if !got_substrate { return Err(ProfileError { line: line_no, code: "QDRV_NO_SUBSTRATE" }); }
        if p.substrate != Substrate::Silicon && p.coherence_ns == 0 {
            return Err(ProfileError { line: line_no, code: "QDRV_NO_COHERENCE" });
        }
        Ok(p)
    }

    pub fn is_qpu(&self) -> bool { self.substrate != Substrate::Silicon }

    /// Número de puertas nativas tras descomponer la operación lógica.
    pub fn native_count(&self, act: Act) -> Result<u32, Trap> {
        let n = match self.substrate {
            Substrate::Silicon => return Err(Trap::IllegalState),
            Substrate::Cryogenic => 1,
            Substrate::Rubidium => match act {
                Act::RX | Act::RY => 3, Act::RZ => 1, Act::H => 3,
                Act::CNOT => 4, Act::CZ => 1, Act::PHASE => 1, _ => return Err(Trap::IllegalOperand),
            },
            Substrate::Photonic => match act {
                Act::RX | Act::RY => 3, Act::RZ => 1, Act::H => 1,
                Act::CNOT => 3, Act::CZ => 1, Act::PHASE => 1, _ => return Err(Trap::IllegalOperand),
            },
        };
        Ok(n)
    }

    pub fn gate_latency_ns(&self, act: Act) -> Result<u32, Trap> {
        Ok(self.native_count(act)? * self.gate_ns)
    }

    /// Descompone la puerta lógica en puertas nativas del sustrato. La lista
    /// es la que contabiliza el motor de perfiles; el VM aplica la unitaria
    /// equivalente y usa esta descomposición para latencia y presupuesto.
    pub fn decompose_gate(&self, act: Act, theta_mrad: i32, q0: u8, q1: u8,
                          out: &mut [NativeGate]) -> Result<usize, Trap> {
        if !self.is_qpu() { return Err(Trap::IllegalState); }
        if q0 >= self.max_qubits || q1 >= self.max_qubits { return Err(Trap::IllegalOperand); }
        let mut n = 0usize;
        let mut put = |g: NativeGate| -> Result<(), Trap> {
            if n >= out.len() { return Err(Trap::IllegalState); }
            out[n] = g; n += 1; Ok(())
        };
        match self.substrate {
            Substrate::Cryogenic => {
                let kind = match act { Act::RX => NativeKind::Rx, Act::RY => NativeKind::Ry,
                    Act::RZ => NativeKind::Rz, Act::H => NativeKind::H, Act::CNOT => NativeKind::Cnot,
                    Act::CZ => NativeKind::Cz, Act::PHASE => NativeKind::Phase,
                    _ => return Err(Trap::IllegalOperand) };
                put(NativeGate { kind, q0, q1, angle_mrad: theta_mrad })?;
            }
            Substrate::Rubidium => match act {
                Act::RZ => put(NativeGate { kind: NativeKind::Rz, q0, q1: 0, angle_mrad: theta_mrad })?,
                Act::RY => put(NativeGate { kind: NativeKind::Ry, q0, q1: 0, angle_mrad: theta_mrad })?,
                Act::RX => {
                    put(NativeGate { kind: NativeKind::Ry, q0, q1: 0, angle_mrad: 1571 })?;
                    put(NativeGate { kind: NativeKind::Rz, q0, q1: 0, angle_mrad: theta_mrad })?;
                    put(NativeGate { kind: NativeKind::Ry, q0, q1: 0, angle_mrad: -1571 })?;
                }
                Act::H => {
                    put(NativeGate { kind: NativeKind::Ry, q0, q1: 0, angle_mrad: 1571 })?;
                    put(NativeGate { kind: NativeKind::Rz, q0, q1: 0, angle_mrad: 3142 })?;
                    put(NativeGate { kind: NativeKind::Ry, q0, q1: 0, angle_mrad: -1571 })?;
                }
                Act::CNOT | Act::CZ => {
                    // CZ nativo; CNOT = H(target) CZ H(target) en tres piezas.
                    if act == Act::CNOT {
                        put(NativeGate { kind: NativeKind::Ry, q0: q1, q1: 0, angle_mrad: 1571 })?;
                        put(NativeGate { kind: NativeKind::Rz, q0: q1, q1: 0, angle_mrad: 3142 })?;
                    }
                    put(NativeGate { kind: NativeKind::Cz, q0, q1, angle_mrad: 0 })?;
                    if act == Act::CNOT {
                        put(NativeGate { kind: NativeKind::Rz, q0: q1, q1: 0, angle_mrad: -3142 })?;
                    }
                }
                Act::PHASE => put(NativeGate { kind: NativeKind::Rz, q0, q1, angle_mrad: theta_mrad })?,
                _ => return Err(Trap::IllegalOperand),
            },
            Substrate::Photonic => match act {
                Act::RZ => put(NativeGate { kind: NativeKind::Rz, q0, q1: 0, angle_mrad: theta_mrad })?,
                Act::H => put(NativeGate { kind: NativeKind::H, q0, q1: 0, angle_mrad: 0 })?,
                Act::CZ => put(NativeGate { kind: NativeKind::Cz, q0, q1, angle_mrad: 0 })?,
                Act::PHASE => put(NativeGate { kind: NativeKind::Phase, q0, q1, angle_mrad: theta_mrad })?,
                Act::CNOT => {
                    put(NativeGate { kind: NativeKind::H, q0: q1, q1: 0, angle_mrad: 0 })?;
                    put(NativeGate { kind: NativeKind::Cz, q0, q1, angle_mrad: 0 })?;
                    put(NativeGate { kind: NativeKind::H, q0: q1, q1: 0, angle_mrad: 0 })?;
                }
                Act::RX | Act::RY => {
                    put(NativeGate { kind: NativeKind::H, q0, q1: 0, angle_mrad: 0 })?;
                    put(NativeGate { kind: NativeKind::Rz, q0, q1: 0, angle_mrad: theta_mrad })?;
                    put(NativeGate { kind: NativeKind::H, q0, q1: 0, angle_mrad: 0 })?;
                }
                _ => return Err(Trap::IllegalOperand),
            },
            Substrate::Silicon => return Err(Trap::IllegalState),
        }
        Ok(n)
    }

    pub fn check_coherence(&self, elapsed_ns: u32) -> Result<(), Trap> {
        if self.substrate == Substrate::Silicon { return Err(Trap::IllegalState); }
        if elapsed_ns > self.coherence_ns { Err(Trap::CoherenceExceeded) } else { Ok(()) }
    }
}

/// Normaliza ASCII a minúsculas en un búfer fijo (sin asignación dinámica).
struct LowerBuf { buf: [u8; 32], len: usize }
impl LowerBuf {
    fn new(s: &str) -> Self {
        let b = s.as_bytes();
        let n = if b.len() > 32 { 32 } else { b.len() };
        let mut buf = [0u8; 32];
        let mut i = 0;
        while i < n { buf[i] = b[i].to_ascii_lowercase(); i += 1; }
        Self { buf, len: n }
    }
    fn eq(&self, lower: &str) -> bool {
        let b = lower.as_bytes();
        if b.len() != self.len { return false; }
        let mut i = 0;
        while i < self.len { if self.buf[i] != b[i] { return false; } i += 1; }
        true
    }
}

fn parse_u32(s: &str) -> Option<u32> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(h, 16).ok()
    } else {
        s.parse::<u32>().ok()
    }
}
