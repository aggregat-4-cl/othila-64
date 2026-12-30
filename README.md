![Othila 64 — 64-Bit Hybrid ISA](docs/banner_othila64.png)

# Othila 64 & Hipatia Suite

**A 64-bit hybrid programming language and deterministic ISA bridging scalar silicon, tensor cores, and quantum coprocessors (CPU + Tensor + QPU) for next-generation heterogeneous computing.**

**Author, maintainer, and copyright holder:** Aggregat 4 - Chile  
**License:** MIT (see [`LICENSE`](LICENSE))

---

## What is Othila 64?

Othila 64 is a statically verified, deterministic-by-construction programming
language for a heterogeneous system-on-chip that combines four asymmetric CPU
clusters, 64x64 systolic tensor engines, a 1024-bit Network-on-Chip, an
MMU-isolated trust cluster, and a coherent quantum processing node. The
Hipatia suite compiles, assembles, links, simulates, and language-serves the
entire stack — from high-level `.oth` programs down to a cycle-accurate Rust
golden model and synthesizable Verilog bricks.

The toolchain is deliberately self-contained and auditable:

- **No hidden runtime:** programs execute against a flat 2 MiB SRAM map, fixed
  register files, deterministic instruction timing, and explicit NoC/MMU/QPU
  semantics.
- **No dynamic allocation in the core:** `holle-isa-core` is `#![no_std]` with
  fixed-size tables; compiler, verifier, assembler, VM, and LSP share the same
  implementation.
- **Safety as a language feature:** privilege checks for Clustered MMU sealing,
  strict scalar ranges, 64x64 tensor shape enforcement, worst-case QPU coherence
  budgeting across loops, structured diagnostics with real source ranges, and a
  source map back to `.oth` lines.
- **Hardware/software parity:** the Rust golden VM and the assembled RTL chip
  are checked against each other with instruction-retired lockstep traces.

---

## System Topology

```text
                    +-------------------------------------------+
                    |          Othila 64 source (.oth)          |
                    | ScalarTy | 64x64 Tensor | QPU | NoC | MMU |
                    +---------------------+---------------------+
                                          | hipatia-64
                    +---------------------+---------------------+
                    |                     |                     |
          +---------+---------+ +---------+---------+ +---------+---------+
          |    CLUSTER C0     | |    CLUSTER C1     | |    CLUSTER C2     |
          | compute/execution | | compute/execution | | compute/execution |
          | 2 cores | 2 MiB   | | 2 cores | 2 MiB   | | 2 cores | 2 MiB   |
          | 64x64 systolic    | | 64x64 systolic    | | 64x64 systolic    |
          +---------+---------+ +---------+---------+ +---------+---------+
                    |                     |                     |
                    +----------+----------+----------+----------+
                               |                     |
                    +----------+----------+  +-------+-------------------+
                    |    CLUSTER C3       |  |      NoC RING             |
                    | trust / security    |<>| 1024 bits = 128 B frames  |
                    | 2 cores | 2 MiB     |  | tag metadata in SRAM      |
                    | MMU seal / isolate  |  | 0x32000 (8 B, out-of-band)|
                    | telemetry           |  +-------+-------------------+
                    | 64x64 systolic      |          |
                    +----------+----------+          |
                               |                     |
                               +----------+----------+
                                          |
                                +---------+---------+
                                |     C_QPU NODE      |
                                | rubidium / photonic |
                                | / cryogenic         |
                                | COHERENCE_NS budget |
                                | topo / gate / meas  |
                                +---------------------+

   +---------------------------- BRICKS / RTL (bricks/) ----------------------------+
   | brick_decoder_c3 | brick_decoder_c0 | brick_systolic_math | brick_noc_ring  |
   | brick_sram_unpack | brick_qpu_bridge | brick_defs.vh                           |
   +---------------------------------------------------------------------------------+
```

Every cluster owns a private deterministic 2 MiB scratchpad SRAM (no cache, no
implicit coherence). Inter-cluster communication is explicit through the
128-byte NoC frame protocol. Only Cluster C3 can seal or isolate 64 KiB MMU
pages. The QPU node is selected by a declarative `.qprf` profile, and its
coherence budget is checked at compile time — including worst-case loop
multiplication.

---

## Official File Extensions

| Extension | Artifact | Role |
|---|---|---|
| `.oth` | Othila 64 source | High-level hybrid language: scalar control, 64x64 tensors, explicit MMU/QPU/NoC primitives, prelude templates, structured diagnostics |
| `.hisa` | Othila ISA | Human-readable assembly with `;@oth` source-map annotations, `.org` sections, `.i4row` weight data, and Hölle-ISA mnemonics |
| `.himg` | Othila Image | Deterministic executable image loaded by the Rust golden VM and the RTL lockstep testbench |
| `.qprf` | Othila Profile | Declarative hardware profile: substrate, coherence budget, gate/readout/topology latency, native QPU gates, qubit limits |

Legacy `.qdrv` profiles remain readable as a compatibility alias.

---

## The Hipatia Compiler Suite

| Binary | Crate | Purpose |
|---|---|---|
| `hipatia-64` | `asm/hipatia-64` | Primary compiler/checker/runner: `check`, `compile`, `run --trace`, JSON diagnostics, `;@oth` source map, profile-aware worst-case budgeting |
| `hipatia-asm` | `asm/hipatia-asm` | Othila ISA assembler with Circuit-Flow preprocessing, optional optimization/reordering, and deterministic `.himg` emission |
| `hipatia-brick` | `asm/hipatia-brick` | RTL brick linker: assembles the modular Verilog pieces in `bricks/` into a chip with socket wrapper and BIOS mask |
| `hipatia-lsp` | `asm/hipatia-lsp` | Dependency-free JSON-RPC 2.0 language server over stdio: multi-diagnostics with real LSP ranges, completion, source-map hover, live `.qprf` budget reload |

Supporting crates:

- `asm/holle-isa-core` — `#![no_std]` compiler, verifier, assembler, linker,
  QPU profile engine, diagnostics, and golden VM.
- `asm/holle-cli` — deterministic build/export/trace utilities used by the
  lockstep harness.
- `editor-ext/` — VS Code-compatible language extension and TextMate grammar.

---

## Quickstart

From the repository root (the Cargo workspace manifest is at the root):

```bash
# 1. Build and run the full Rust test suite (31 tests)
cargo test --release --workspace
cargo build --release -p hipatia-64

# 2. Static verification with structured diagnostics
./target/release/hipatia-64 check tests/neural_net_c0.oth

# 3. Compile to Othila Image and trace execution step by step
./target/release/hipatia-64 compile tests/neural_net_c0.oth \
    --emit-hisa neural.hisa -o neural.himg
./target/release/hipatia-64 run tests/neural_net_c0.oth --trace
```

Expected highlights:

- `check` exits `0` with `errores=0`. The sample emits advisory `W2010`
  because its 2048-byte `.i4` output tensor exceeds the 128-byte NoC frame;
  the tag is preserved as SRAM metadata at `0x32000`, matching the hardware
  contract.
- `compile` reports `16 instructions`, `fusions=2`, `barriers=2`,
  `est_cycles=236`, `qpu_ns=0`, and `4096 bytes de pesos`.
- `run --trace` prints each retired step with its origin `.oth` line and
  annotation label, for example:
  `trace: step=1 pc=0x00180000 oth=tests/neural_net_c0.oth:17:5 17-17:30 [let x] linea=17`.

Additional diagnostic modes:

```bash
./target/release/hipatia-64 check tests/neural_net_c0.oth --diagnostics=json
./target/release/hipatia-64 check <archivo.oth> --profile profiles/qpu_rubidium_tight.qprf
```

---

## Verified Metrics

| Metric | Result | How it is verified |
|---|---|---|
| Rust test suite | **31 / 31 PASS** | `cargo test --release --workspace` (22 original + 9 semantic-hardening tests) |
| RTL lockstep | **6 / 6 PASS** | `tb/run_lockstep.sh`: Icarus Verilog vs Rust golden VM on boot, C0 privilege violation, C3 proprioception/anomaly, hybrid QPU normal, hybrid QPU tight, and supercalc scenarios |
| Yosys latches | **0 latches** | Yosys 0.33 `read_verilog rtl/holle_assembled_chip.v; hierarchy -check -top holle_assembled_chip; proc; opt; select -assert-none t:$dlatch t:$adlatch t:$dlatchsr; stat` |
| Neural network `.i4` (2 layers) | **16 instructions / 236 cycles** | `tests/neural_net_c0.oth`: 2 fused `sys.fused.i4` layers, 3 `tload`, 1 `noc.tx`, 4096 bytes of weights |

The semantic-hardening test suite additionally covers: NoC contract `W2010`,
QPU worst-case `E2005` in loops, multi-diagnostic statement recovery with real
ranges, `ScalarTy` range checks and constant casts, strict `Tensor<dtype, 64,
64>` shape validation, `;@oth` annotations, CLI JSON/trace behavior, and LSP
multi-diagnostics/hover source mapping.

---

## Language and Toolchain Guarantees

- **NoC contract:** 1024-bit bus = 128-byte frame. Oversized tensors are flagged
  with structured warning `W2010`; the out-of-band tag lives in SRAM at
  `0x32000` and does not consume frame bytes.
- **QPU coherence:** profiles declare `COHERENCE_NS`; loops with constant bounds
  multiply body cost by iteration count, and violations produce `E2005` with
  available vs. worst-case nanoseconds.
- **Strict scalars:** `ScalarTy` covers `i64/u64/i32/u32/i16/u16/i8/u8`; out-of-
  range literals and typed constants fail with expected/actual range diagnostics.
  Constant casts fold deterministically; non-constant narrow casts are rejected
  with actionable help.
- **Strict tensors:** the only supported physical shape is `Tensor<dtype, 64,
  64>` (or shorthand `Tensor<dtype>`); invalid shapes fail with `E2004`.
- **Structured diagnostics:** `E2001..E2007` and `W2010` carry real source
  ranges, severity, title, explanation, and help. Statement-level recovery at
  `;` reports multiple errors in one pass.
- **Source mapping:** every generated `.hisa` block is preceded by
  `;@oth line:col-line:col label`; `run --trace`, LSP hover, and `inspect_othila`
  consume this map.

---

## Architectural Philosophy

Othila 64 is designed around four interlocking principles:

1. **Modular** — hardware is composed from small, independently linkable RTL
   bricks; software is split into a `no_std` core, thin CLI front ends, and a
   standalone language server. No monolith and no hidden dependency graph.
2. **Decentralized** — four asymmetric clusters own private SRAM and
   deterministic execution domains. Communication is explicit through the NoC,
   not through an implicit shared-memory hierarchy. Only the trust cluster C3
   holds MMU mutation authority.
3. **Adaptive** — the same `.oth` source targets silicon, neutral-atom rubidium,
   photonic, or cryogenic QPU profiles via `.qprf`. Worst-case resource
   envelopes are checked statically so adaptation never relies on optimistic
   runtime luck.
4. **Autopoietic** — the system contains its own maintenance organs: C3
   proprioception and telemetry, MMU seal/isolation for quarantine, a golden
   VM that continuously reproduces the hardware behavior, lockstep traces that
   verify the RTL, and a self-hosted toolchain (`hipatia-64`, `hipatia-asm`,
   `hipatia-brick`, `hipatia-lsp`) that can inspect, explain, and reproduce
   itself from source.

---

## Repository Layout

```text
.
├── Cargo.toml / Cargo.lock        # workspace manifest (root)
├── LICENSE                        # MIT — Aggregat 4 - Chile
├── README.md                      # this document
├── .gitignore
├── asm/
│   ├── holle-isa-core/            # no_std compiler, assembler, VM, profiles, diagnostics
│   ├── holle-cli/                 # deterministic build/export/trace helpers
│   ├── hipatia-64/                # compiler/checker/runner CLI
│   ├── hipatia-asm/               # Othila ISA assembler
│   ├── hipatia-brick/             # RTL brick linker
│   └── hipatia-lsp/               # JSON-RPC language server
├── bricks/                        # RTL pieces (CPU decoders, systolic, NoC, QPU bridge)
├── rtl/                           # assembled chip + socket wrapper (generated/reproducible)
├── docs/                          # architecture, opcodes, grammar, Othila 64 guide
├── editor-ext/                    # editor extension + TextMate grammar
├── prelude/                       # neural_blocks and geo_quantum templates
├── profiles/                      # silicon_gen9, rubidium, photonic, cryogenic .qprf
├── tests/                         # Othila 64 and Othila ISA example programs
└── tb/                            # Icarus Verilog lockstep testbench + runner
```

---

## Community and Contributions

Othila 64 is published for open study, reproducible research, and community
collaboration. Contributions, issue reports, documentation improvements, and
independent verification are welcome. The project asks only that derivatives
preserve the MIT copyright and credit **Aggregat 4 - Chile**.

---

## License

MIT License — Copyright (c) 2026 **Aggregat 4 - Chile**. See [`LICENSE`](LICENSE).

---

## Resumen ejecutivo (Español)

**Othila 64 & Hipatia Suite** es un lenguaje de programación híbrido de 64 bits
y una ISA determinista que integra CPU escalar, motores tensoriales 64x64 y
coprocesadores cuánticos (CPU + Tensor + QPU) sobre una topología de cuatro
clústeres asimétricos, anillo NoC de 1024 bits (tramas de 128 B) y un nodo QPU
coherente controlado por perfiles `.qprf`.

La suite Hipatia incluye:

- **`hipatia-64`**: compilador, verificador (`check`), ejecutor (`run --trace`),
  diagnósticos estructurados con rangos reales y salida JSON.
- **`hipatia-asm`**: ensamblador de Othila ISA (`.hisa`) a Othila Image
  (`.himg`) con Circuit-Flow.
- **`hipatia-brick`**: enlazador de piezas RTL modulares en `bricks/`.
- **`hipatia-lsp`**: servidor de lenguaje JSON-RPC con diagnósticos múltiples,
  autocompletado y hover con mapa de fuentes `.oth`.
- **`holle-isa-core`**: núcleo `#![no_std]` sin asignación dinámica con
  compilador, ensamblador, VM áurea y perfiles.

**Métricas verificadas:** 31/31 pruebas Rust en verde, 6/6 escenarios RTL
lockstep PASS frente al modelo áureo Rust, 0 latches inferidos en Yosys 0.33,
y la red neuronal `.i4` de dos capas compila a 16 instrucciones / 236 ciclos.

**Filosofía:** modular, descentralizada, adaptativa y autopoiética: piezas
pequeñas y verificables, comunicación explícita por NoC, adaptación declarativa
a distintos sustratos QPU y órganos propios de telemetría, aislamiento MMU,
verificación lockstep y un toolchain que se inspecciona y reproduce a sí mismo.

**Firma:** Aggregat 4 - Chile — Licencia MIT, 2026.
