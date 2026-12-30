#![no_std]
#![allow(clippy::needless_range_loop)]

//! Núcleo portable de Hölle-ISA v1.0 (Hito 2).
//!
//! El crate no usa el asignador global: todas las estructuras de datos son
//! arreglos de tamaño fijo o slices prestados por el llamador. `holle-cli`
//! puede colocar un `Vm` en el heap del host, pero el núcleo nunca asigna.

pub mod isa;
pub mod algebraic_opt;
pub mod circuit_flow;
pub mod qprofile;
pub mod assembler;
pub mod vm;
pub mod diag;
pub mod brick_linker;
pub mod othila_compiler;

pub use isa::{Instruction, Opcode, DType, Act, Norm, Reg, ClusterId, Trap};
