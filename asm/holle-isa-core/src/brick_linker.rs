//! Ensamblador de piezas Lego Hölle-ISA (Hito 3) — `#![no_std]`.
//!
//! Toma la lista de bricks solicitada, aplana sus fuentes Verilog en un único
//! archivo autocontenido (`holle_assembled_chip.v`) cableando directamente
//! `clk`, `rst_n`, `valid/ready`, `bus_1024b`, SRAM, decodificadores C3/C0,
//! motor sistólico, anillo NoC y puente QPU, y emite además el envoltorio de
//! zócalo Gen9 (`holle_gen9_socket.v`).

const DEFS: &str = include_str!("../../../bricks/brick_defs.vh");
const DECODER_C3: &str = include_str!("../../../bricks/brick_decoder_c3.v");
const SRAM_UNPACK: &str = include_str!("../../../bricks/brick_sram_unpack.v");
const SYSTOLIC: &str = include_str!("../../../bricks/brick_systolic_math.v");
const NOC_RING: &str = include_str!("../../../bricks/brick_noc_ring.v");
const QPU_BRIDGE: &str = include_str!("../../../bricks/brick_qpu_bridge.v");

pub const BRICK_C3: u32 = 1 << 0;
pub const BRICK_C0: u32 = 1 << 1;
pub const BRICK_SYSTOLIC: u32 = 1 << 2;
pub const BRICK_NOC: u32 = 1 << 3;
pub const BRICK_QPU: u32 = 1 << 4;
pub const BRICK_SRAM: u32 = 1 << 5;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LinkError {
    BufferTooSmall,
    UnknownBrick,
    NoCpuSelected,
}

impl LinkError {
    pub const fn as_str(self) -> &'static str {
        match self {
            LinkError::BufferTooSmall => "buffer de salida insuficiente para el RTL ensamblado",
            LinkError::UnknownBrick => "brick desconocido en la lista de piezas",
            LinkError::NoCpuSelected => "la lista de bricks debe incluir c3 o c0",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ChipLinkReport {
    pub chip_len: usize,
    pub socket_len: usize,
    pub bios_mask: u64,
    pub flags: u32,
}

/// Parsea la lista de piezas separada por comas. `sram` se incluye siempre.
pub fn parse_bricks(list: &str) -> Result<u32, LinkError> {
    let mut flags = BRICK_SRAM;
    for raw in list.split(',') {
        let name = raw.trim();
        if name.is_empty() { continue; }
        let mut eq_ci = |s: &str| name.eq_ignore_ascii_case(s);
        if eq_ci("c3") { flags |= BRICK_C3; }
        else if eq_ci("c0") { flags |= BRICK_C0; }
        else if eq_ci("systolic") || eq_ci("systolic_math") { flags |= BRICK_SYSTOLIC; }
        else if eq_ci("noc_ring") || eq_ci("noc") { flags |= BRICK_NOC; }
        else if eq_ci("qpu_bridge") || eq_ci("qpu") { flags |= BRICK_QPU; }
        else if eq_ci("sram") || eq_ci("sram_unpack") { flags |= BRICK_SRAM; }
        else { return Err(LinkError::UnknownBrick); }
    }
    if flags & (BRICK_C3 | BRICK_C0) == 0 { return Err(LinkError::NoCpuSelected); }
    Ok(flags)
}

struct W<'a> {
    buf: &'a mut [u8],
    len: usize,
    over: bool,
}

impl<'a> W<'a> {
    fn new(buf: &'a mut [u8]) -> Self { Self { buf, len: 0, over: false } }
    fn bytes(&mut self, b: &[u8]) {
        if self.over { return; }
        if self.len + b.len() > self.buf.len() { self.over = true; return; }
        self.buf[self.len..self.len + b.len()].copy_from_slice(b);
        self.len += b.len();
    }
    fn s(&mut self, s: &str) { self.bytes(s.as_bytes()); }
    fn ch(&mut self, c: u8) { self.bytes(&[c]); }
    fn hex_nib(&mut self, n: u8) { self.ch(if n < 10 { b'0' + n } else { b'a' + n - 10 }); }
    fn hex64(&mut self, v: u64) {
        let mut i = 16;
        while i > 0 { i -= 1; self.hex_nib(((v >> (i * 4)) & 0xF) as u8); }
    }
    fn dec_u64(&mut self, mut v: u64) {
        let mut tmp = [0u8; 20];
        let mut n = 0usize;
        if v == 0 { tmp[0] = b'0'; n = 1; }
        while v > 0 { tmp[n] = b'0' + (v % 10) as u8; v /= 10; n += 1; }
        while n > 0 { n -= 1; self.ch(tmp[n]); }
    }
    fn brick_source(&mut self, src: &str) {
        // Aplana el brick eliminando el `include del contrato ya emitido.
        for line in src.lines() {
            let t = line.trim_start();
            if t.starts_with("`include") && t.contains("brick_defs.vh") { continue; }
            self.s(line);
            self.ch(b'\n');
        }
    }
}

const TOP_PORT_DECLS: &str = r#"    input  wire          clk,
    input  wire          rst_n,
    input  wire          run_c3,
    input  wire          run_c0,
    input  wire          cfg_anomaly,
    input  wire [63:0]   cfg_bios_mask,
    input  wire          cfg_qpu_enabled,
    input  wire          cfg_fixed_lattice,
    input  wire [1:0]    cfg_substrate,
    input  wire [31:0]   cfg_coherence_ns,
    input  wire [31:0]   cfg_gate_ns,
    input  wire [31:0]   cfg_readout_ns,
    input  wire [31:0]   cfg_topo_ns,
    input  wire [3:0]    cfg_max_qubits,
    input  wire          host_we,
    input  wire [21:0]   host_waddr,
    input  wire [63:0]   host_wdata,
    input  wire [21:0]   dbg_raddr,
    output wire [63:0]   dbg_rdata,
    output wire [127:0]  sram_unpack_vals,
    output wire [1023:0] noc_bus_ring,
    output wire [31:0]   dbg_noc_ring_tx,
    output wire [63:0]   dbg_pages_c3,
    output wire [31:0]   dbg_bios_reads_c3,
    output wire [31:0]   dbg_noc_tx_c3,
    output wire [2:0]    dbg_noc_last_dest_c3,
    output wire [7:0]    dbg_trap_c3,
    output wire [63:0]   dbg_cycles_c3,
    output wire [63:0]   dbg_total_c3,
    output wire          halted_c3,
    output wire [63:0]   dbg_pages_c0,
    output wire [7:0]    dbg_trap_c0,
    output wire [63:0]   dbg_cycles_c0,
    output wire [63:0]   dbg_total_c0,
    output wire          halted_c0,
    output wire [31:0]   dbg_elapsed_ns,
    output wire [63:0]   dbg_total_ns,
    output wire [31:0]   dbg_gates,
    output wire [31:0]   dbg_meas,
    output wire [31:0]   dbg_syndrome,
    output wire [31:0]   dbg_native_ops,
    output wire          dbg_alive,
    output wire [1151:0] dbg_t_vals,
    output wire [255:0]  dbg_tmax,
    output wire          trace_valid,
    output wire [1:0]    trace_kind,
    output wire [63:0]   trace_pc,
    output wire [63:0]   trace_word,
    output wire [63:0]   trace_cycles,
    output wire [63:0]   trace_total,
    output wire [7:0]    trace_trap,
    output wire [1023:0] trace_regs,
    output wire [511:0]  trace_sp"#;

const TOP_INST_MAP: &str = r#"        .clk(clk),
        .rst_n(rst_n),
        .run_c3(run_c3),
        .run_c0(run_c0),
        .cfg_anomaly(cfg_anomaly),
        .cfg_bios_mask(cfg_bios_mask),
        .cfg_qpu_enabled(cfg_qpu_enabled),
        .cfg_fixed_lattice(cfg_fixed_lattice),
        .cfg_substrate(cfg_substrate),
        .cfg_coherence_ns(cfg_coherence_ns),
        .cfg_gate_ns(cfg_gate_ns),
        .cfg_readout_ns(cfg_readout_ns),
        .cfg_topo_ns(cfg_topo_ns),
        .cfg_max_qubits(cfg_max_qubits),
        .host_we(host_we),
        .host_waddr(host_waddr),
        .host_wdata(host_wdata),
        .dbg_raddr(dbg_raddr),
        .dbg_rdata(dbg_rdata),
        .sram_unpack_vals(sram_unpack_vals),
        .noc_bus_ring(noc_bus_ring),
        .dbg_noc_ring_tx(dbg_noc_ring_tx),
        .dbg_pages_c3(dbg_pages_c3),
        .dbg_bios_reads_c3(dbg_bios_reads_c3),
        .dbg_noc_tx_c3(dbg_noc_tx_c3),
        .dbg_noc_last_dest_c3(dbg_noc_last_dest_c3),
        .dbg_trap_c3(dbg_trap_c3),
        .dbg_cycles_c3(dbg_cycles_c3),
        .dbg_total_c3(dbg_total_c3),
        .halted_c3(halted_c3),
        .dbg_pages_c0(dbg_pages_c0),
        .dbg_trap_c0(dbg_trap_c0),
        .dbg_cycles_c0(dbg_cycles_c0),
        .dbg_total_c0(dbg_total_c0),
        .halted_c0(halted_c0),
        .dbg_elapsed_ns(dbg_elapsed_ns),
        .dbg_total_ns(dbg_total_ns),
        .dbg_gates(dbg_gates),
        .dbg_meas(dbg_meas),
        .dbg_syndrome(dbg_syndrome),
        .dbg_native_ops(dbg_native_ops),
        .dbg_alive(dbg_alive),
        .dbg_t_vals(dbg_t_vals),
        .dbg_tmax(dbg_tmax),
        .trace_valid(trace_valid),
        .trace_kind(trace_kind),
        .trace_pc(trace_pc),
        .trace_word(trace_word),
        .trace_cycles(trace_cycles),
        .trace_total(trace_total),
        .trace_trap(trace_trap),
        .trace_regs(trace_regs),
        .trace_sp(trace_sp)"#;

fn emit_prelude(w: &mut W, flags: u32) {
    w.s("// =============================================================================\n");
    w.s("// Hölle-ISA v1.0 — Chip ensamblado directamente desde piezas Lego\n");
    w.s("// Generado por holle-isa-core::brick_linker (sin include externo)\n");
    w.s("// =============================================================================\n");
    let mut bsrc = W::new(&mut []);
    let _ = &mut bsrc;
    w.s(DEFS);
    w.ch(b'\n');
    if flags & (BRICK_C3 | BRICK_C0) != 0 { w.brick_source(DECODER_C3); w.ch(b'\n'); }
    if flags & BRICK_SRAM != 0 { w.brick_source(SRAM_UNPACK); w.ch(b'\n'); }
    if flags & BRICK_SYSTOLIC != 0 { w.brick_source(SYSTOLIC); w.ch(b'\n'); }
    if flags & BRICK_NOC != 0 { w.brick_source(NOC_RING); w.ch(b'\n'); }
    if flags & BRICK_QPU != 0 { w.brick_source(QPU_BRIDGE); w.ch(b'\n'); }
}

fn emit_top(w: &mut W, flags: u32, bios_mask: u64) {
    w.s("// -----------------------------------------------------------------------------\n");
    w.s("// Chip cableado físicamente: conectores universales valid/ready/bus_1024b\n");
    w.s("// -----------------------------------------------------------------------------\n");
    w.s("module holle_assembled_chip #(\n    parameter [63:0] EMBEDDED_BIOS_MASK = 64'h");
    w.hex64(bios_mask);
    w.s("\n)(\n");
    w.s(TOP_PORT_DECLS);
    w.s("\n);\n");

    // Wires de decodificador C3 / C0, SRAM, sistólico, NoC y QPU.
    w.s(r#"    wire [63:0]  bios_mask_eff = (cfg_bios_mask == 64'h0) ? EMBEDDED_BIOS_MASK : cfg_bios_mask;
    // Decodificador C3
    wire [21:0] c3_mem_raddr_a;
    wire        c3_cpu_we;
    wire [21:0] c3_cpu_waddr;
    wire [63:0] c3_cpu_wdata;
    wire        c3_sys_cmd_valid;
    wire        c3_sys_cmd_ready;
    wire [1023:0] c3_sys_cmd_bus;
    wire        c3_sys_resp_valid;
    wire        c3_sys_resp_ready;
    wire [1023:0] c3_sys_resp_bus;
    wire        c3_qpu_cmd_valid;
    wire        c3_qpu_cmd_ready;
    wire [1023:0] c3_qpu_cmd_bus;
    wire        c3_qpu_resp_valid;
    wire        c3_qpu_resp_ready;
    wire [1023:0] c3_qpu_resp_bus;
    wire        c3_qpu_tick_valid;
    wire [31:0] c3_qpu_tick_cycles;
    wire        c3_noc_tx_valid;
    wire [2:0]  c3_noc_tx_src;
    wire [2:0]  c3_noc_tx_dst;
    wire [21:0] c3_noc_tx_addr;
    wire        c3_noc_sync_valid;
    wire        c3_noc_sync_done;
    wire        c3_trace_valid;
    wire [1:0]  c3_trace_kind;
    wire [63:0] c3_trace_pc;
    wire [63:0] c3_trace_word;
    wire [63:0] c3_trace_cycles;
    wire [63:0] c3_trace_total;
    wire [7:0]  c3_trace_trap;
    wire [1023:0] c3_trace_regs;
    wire [511:0] c3_trace_sp;
    wire        c3_halted;
    wire [63:0] c3_pages;
    wire [31:0] c3_bios_reads;
    wire [31:0] c3_noc_tx;
    wire [2:0]  c3_noc_last_dest;
    wire [7:0]  c3_trap;
    wire [63:0] c3_cycles;
    wire [63:0] c3_total;
    wire        c3_gate_clocks;
    wire        c3_ready_unused;
    // Decodificador C0
    wire [21:0] c0_mem_raddr_a;
    wire        c0_cpu_we;
    wire [21:0] c0_cpu_waddr;
    wire [63:0] c0_cpu_wdata;
    wire        c0_trace_valid;
    wire [1:0]  c0_trace_kind;
    wire [63:0] c0_trace_pc;
    wire [63:0] c0_trace_word;
    wire [63:0] c0_trace_cycles;
    wire [63:0] c0_trace_total;
    wire [7:0]  c0_trace_trap;
    wire [1023:0] c0_trace_regs;
    wire [511:0] c0_trace_sp;
    wire        c0_halted;
    wire [63:0] c0_pages;
    wire [31:0] c0_bios_reads_u;
    wire [31:0] c0_noc_tx_u;
    wire [2:0]  c0_noc_last_dest_u;
    wire [7:0]  c0_trap;
    wire [63:0] c0_cycles;
    wire [63:0] c0_total;
    wire        c0_gate_clocks_u;
    wire        c0_ready_unused;
    // SRAM
    wire [63:0] sram_rdata_a;
    wire [63:0] sram_rdata_b;
    wire        sram_ready_unused;
    wire [21:0] cpu_raddr_mux;
    wire        cpu_we_mux;
    wire [21:0] cpu_waddr_mux;
    wire [63:0] cpu_wdata_mux;
    // Sistólico
    wire        sys_ready_unused;
    wire [21:0] sys_mem_raddr_b;
    wire        sys_mem_we;
    wire [21:0] sys_mem_waddr;
    wire [63:0] sys_mem_wdata;
    wire [1151:0] sys_dbg_vals;
    wire [255:0] sys_tmax;
    wire [31:0] sys_ttags;
    // NoC
    wire        noc_ready_unused;
    wire        noc_tx_accept;
    wire [31:0] noc_tx_count;
    wire [2:0]  noc_last_dst;
    wire [4:0]  noc_in_flight;
    wire [1023:0] noc_ring_bus;
    // QPU
    wire [31:0] qpu_elapsed_ns;
    wire [63:0] qpu_total_ns;
    wire [31:0] qpu_gates;
    wire [31:0] qpu_meas;
    wire [31:0] qpu_syndrome;
    wire [31:0] qpu_native_ops;
    wire        qpu_alive;
    wire        qpu_ready_unused;

    assign cpu_raddr_mux = run_c0 ? c0_mem_raddr_a : c3_mem_raddr_a;
    assign cpu_we_mux    = run_c0 ? c0_cpu_we     : c3_cpu_we;
    assign cpu_waddr_mux = run_c0 ? c0_cpu_waddr  : c3_cpu_waddr;
    assign cpu_wdata_mux = run_c0 ? c0_cpu_wdata  : c3_cpu_wdata;
"#);

    if flags & BRICK_C3 != 0 {
        w.s(r#"    brick_decoder_c3 u_c3 (
        .clk(clk), .rst_n(rst_n), .valid(1'b1), .ready(c3_ready_unused), .bus_1024b(1024'h0),
        .run_en(run_c3), .cfg_anomaly(cfg_anomaly), .cfg_bios_mask(bios_mask_eff),
        .mem_raddr_a(c3_mem_raddr_a), .mem_rdata_a(sram_rdata_a),
        .cpu_we(c3_cpu_we), .cpu_waddr(c3_cpu_waddr), .cpu_wdata(c3_cpu_wdata),
        .sys_cmd_valid(c3_sys_cmd_valid), .sys_cmd_ready(c3_sys_cmd_ready), .sys_cmd_bus(c3_sys_cmd_bus),
        .sys_resp_valid(c3_sys_resp_valid), .sys_resp_ready(c3_sys_resp_ready), .sys_resp_bus(c3_sys_resp_bus),
        .sys_tmax(sys_tmax), .sys_ttags(sys_ttags),
        .qpu_cmd_valid(c3_qpu_cmd_valid), .qpu_cmd_ready(c3_qpu_cmd_ready), .qpu_cmd_bus(c3_qpu_cmd_bus),
        .qpu_resp_valid(c3_qpu_resp_valid), .qpu_resp_ready(c3_qpu_resp_ready), .qpu_resp_bus(c3_qpu_resp_bus),
        .qpu_tick_valid(c3_qpu_tick_valid), .qpu_tick_cycles(c3_qpu_tick_cycles),
        .noc_tx_valid(c3_noc_tx_valid), .noc_tx_src(c3_noc_tx_src), .noc_tx_dst(c3_noc_tx_dst),
        .noc_tx_addr(c3_noc_tx_addr), .noc_sync_valid(c3_noc_sync_valid), .noc_sync_done(c3_noc_sync_done),
        .trace_valid(c3_trace_valid), .trace_kind(c3_trace_kind), .trace_pc(c3_trace_pc), .trace_word(c3_trace_word),
        .trace_cycles(c3_trace_cycles), .trace_total(c3_trace_total), .trace_trap(c3_trace_trap),
        .trace_regs(c3_trace_regs), .trace_sp(c3_trace_sp), .halted(c3_halted),
        .dbg_pages(c3_pages), .dbg_bios_reads(c3_bios_reads), .dbg_noc_tx(c3_noc_tx),
        .dbg_noc_last_dest(c3_noc_last_dest), .dbg_trap_code(c3_trap),
        .dbg_cycles(c3_cycles), .dbg_total(c3_total), .gate_clocks(c3_gate_clocks)
    );
"#);
    } else {
        w.s(r#"    assign c3_mem_raddr_a = 22'h0; assign c3_cpu_we = 1'b0; assign c3_cpu_waddr = 22'h0; assign c3_cpu_wdata = 64'h0;
    assign c3_sys_cmd_valid = 1'b0; assign c3_sys_cmd_bus = 1024'h0; assign c3_sys_resp_ready = 1'b0;
    assign c3_qpu_cmd_valid = 1'b0; assign c3_qpu_cmd_bus = 1024'h0; assign c3_qpu_resp_ready = 1'b0;
    assign c3_qpu_tick_valid = 1'b0; assign c3_qpu_tick_cycles = 32'h0;
    assign c3_noc_tx_valid = 1'b0; assign c3_noc_tx_src = 3'h0; assign c3_noc_tx_dst = 3'h0;
    assign c3_noc_tx_addr = 22'h0; assign c3_noc_sync_valid = 1'b0;
    assign c3_trace_valid = 1'b0; assign c3_trace_kind = 2'h0; assign c3_trace_pc = 64'h0;
    assign c3_trace_word = 64'h0; assign c3_trace_cycles = 64'h0; assign c3_trace_total = 64'h0;
    assign c3_trace_trap = 8'h0; assign c3_trace_regs = 1024'h0; assign c3_trace_sp = 512'h0;
    assign c3_halted = 1'b0; assign c3_pages = 64'h0; assign c3_bios_reads = 32'h0;
    assign c3_noc_tx = 32'h0; assign c3_noc_last_dest = 3'h0; assign c3_trap = 8'h0;
    assign c3_cycles = 64'h0; assign c3_total = 64'h0; assign c3_gate_clocks = 1'b0;
"#);
    }

    if flags & BRICK_C0 != 0 {
        w.s(r#"    brick_decoder_c0 u_c0 (
        .clk(clk), .rst_n(rst_n), .valid(1'b1), .ready(c0_ready_unused), .bus_1024b(1024'h0),
        .run_en(run_c0), .cfg_anomaly(cfg_anomaly), .cfg_bios_mask(bios_mask_eff),
        .mem_raddr_a(c0_mem_raddr_a), .mem_rdata_a(sram_rdata_a),
        .cpu_we(c0_cpu_we), .cpu_waddr(c0_cpu_waddr), .cpu_wdata(c0_cpu_wdata),
        .trace_valid(c0_trace_valid), .trace_kind(c0_trace_kind), .trace_pc(c0_trace_pc),
        .trace_word(c0_trace_word), .trace_cycles(c0_trace_cycles), .trace_total(c0_trace_total),
        .trace_trap(c0_trace_trap), .trace_regs(c0_trace_regs), .trace_sp(c0_trace_sp),
        .halted(c0_halted), .dbg_pages(c0_pages), .dbg_trap_code(c0_trap),
        .dbg_cycles(c0_cycles), .dbg_total(c0_total)
    );
"#);
    } else {
        w.s(r#"    assign c0_mem_raddr_a = 22'h0; assign c0_cpu_we = 1'b0; assign c0_cpu_waddr = 22'h0; assign c0_cpu_wdata = 64'h0;
    assign c0_trace_valid = 1'b0; assign c0_trace_kind = 2'h0; assign c0_trace_pc = 64'h0;
    assign c0_trace_word = 64'h0; assign c0_trace_cycles = 64'h0; assign c0_trace_total = 64'h0;
    assign c0_trace_trap = 8'h0; assign c0_trace_regs = 1024'h0; assign c0_trace_sp = 512'h0;
    assign c0_halted = 1'b0; assign c0_pages = 64'h0; assign c0_bios_reads_u = 32'h0;
    assign c0_noc_tx_u = 32'h0; assign c0_noc_last_dest_u = 3'h0; assign c0_trap = 8'h0;
    assign c0_cycles = 64'h0; assign c0_total = 64'h0; assign c0_gate_clocks_u = 1'b0;
"#);
    }

    // Systolic
    if flags & BRICK_SYSTOLIC != 0 {
        w.s(r#"    brick_systolic_math u_systolic (
        .clk(clk), .rst_n(rst_n), .valid(1'b1), .ready(sys_ready_unused), .bus_1024b(1024'h0),
        .cmd_valid(c3_sys_cmd_valid), .cmd_ready(c3_sys_cmd_ready), .cmd_bus(c3_sys_cmd_bus),
        .resp_valid(c3_sys_resp_valid), .resp_ready(c3_sys_resp_ready), .resp_bus(c3_sys_resp_bus),
        .mem_raddr_b(sys_mem_raddr_b), .mem_rdata_b(sram_rdata_b),
        .mem_we_sys(sys_mem_we), .mem_waddr_sys(sys_mem_waddr), .mem_wdata_sys(sys_mem_wdata),
        .cfg_anomaly(cfg_anomaly), .dbg_vals(sys_dbg_vals), .tmax_flat(sys_tmax), .ttag_flat(sys_ttags)
    );
"#);
    } else {
        w.s(r#"    assign c3_sys_cmd_ready = 1'b0; assign c3_sys_resp_valid = 1'b0; assign c3_sys_resp_bus = 1024'h0;
    assign sys_mem_raddr_b = 22'h0; assign sys_mem_we = 1'b0; assign sys_mem_waddr = 22'h0; assign sys_mem_wdata = 64'h0;
    assign sys_dbg_vals = 1152'h0; assign sys_tmax = 256'h0; assign sys_ttags = 32'h0;
"#);
    }

    // NoC
    if flags & BRICK_NOC != 0 {
        w.s(r#"    brick_noc_ring u_noc (
        .clk(clk), .rst_n(rst_n), .valid(1'b1), .ready(noc_ready_unused), .bus_1024b(1024'h0),
        .tx_valid(c3_noc_tx_valid), .tx_src(c3_noc_tx_src), .tx_dst(c3_noc_tx_dst),
        .tx_addr(c3_noc_tx_addr), .tx_accept(noc_tx_accept),
        .sync_valid(c3_noc_sync_valid), .sync_done(c3_noc_sync_done),
        .tx_count(noc_tx_count), .last_dst(noc_last_dst), .in_flight(noc_in_flight),
        .bus_ring(noc_ring_bus)
    );
"#);
    } else {
        w.s(r#"    assign c3_noc_sync_done = 1'b0; assign noc_tx_accept = 1'b0;
    assign noc_tx_count = 32'h0; assign noc_last_dst = 3'h0; assign noc_in_flight = 5'h0;
    assign noc_ring_bus = 1024'h0;
"#);
    }

    // QPU
    if flags & BRICK_QPU != 0 {
        w.s(r#"    brick_qpu_bridge u_qpu (
        .clk(clk), .rst_n(rst_n), .valid(1'b1), .ready(qpu_ready_unused), .bus_1024b(1024'h0),
        .cmd_valid(c3_qpu_cmd_valid), .cmd_ready(c3_qpu_cmd_ready), .cmd_bus(c3_qpu_cmd_bus),
        .resp_valid(c3_qpu_resp_valid), .resp_ready(c3_qpu_resp_ready), .resp_bus(c3_qpu_resp_bus),
        .cpu_tick_valid(c3_qpu_tick_valid), .cpu_tick_cycles(c3_qpu_tick_cycles),
        .cfg_coherence_ns(cfg_coherence_ns), .cfg_gate_ns(cfg_gate_ns),
        .cfg_readout_ns(cfg_readout_ns), .cfg_topo_ns(cfg_topo_ns),
        .cfg_substrate(cfg_substrate), .cfg_max_qubits(cfg_max_qubits),
        .cfg_qpu_enabled(cfg_qpu_enabled), .cfg_fixed_lattice(cfg_fixed_lattice),
        .dbg_elapsed_ns(qpu_elapsed_ns), .dbg_total_ns(qpu_total_ns),
        .dbg_gates(qpu_gates), .dbg_meas(qpu_meas), .dbg_syndrome(qpu_syndrome),
        .dbg_native_ops(qpu_native_ops), .dbg_alive(qpu_alive)
    );
"#);
    } else {
        w.s(r#"    assign c3_qpu_cmd_ready = 1'b0; assign c3_qpu_resp_valid = 1'b0; assign c3_qpu_resp_bus = 1024'h0;
    assign qpu_elapsed_ns = 32'h0; assign qpu_total_ns = 64'h0; assign qpu_gates = 32'h0;
    assign qpu_meas = 32'h0; assign qpu_syndrome = 32'h0; assign qpu_native_ops = 32'h0;
    assign qpu_alive = 1'b0;
"#);
    }

    // SRAM siempre presente como sustrato físico
    w.s(r#"    brick_sram_unpack u_sram (
        .clk(clk), .rst_n(rst_n), .valid(1'b1), .ready(sram_ready_unused), .bus_1024b(1024'h0),
        .raddr_a(cpu_raddr_mux), .rdata_a(sram_rdata_a),
        .cpu_we(cpu_we_mux), .cpu_waddr(cpu_waddr_mux), .cpu_wdata(cpu_wdata_mux),
        .raddr_b(sys_mem_raddr_b), .rdata_b(sram_rdata_b),
        .sys_we(sys_mem_we), .sys_waddr(sys_mem_waddr), .sys_wdata(sys_mem_wdata),
        .host_we(host_we), .host_waddr(host_waddr), .host_wdata(host_wdata),
        .dbg_raddr(dbg_raddr), .dbg_rdata(dbg_rdata),
        .unpack_dtype(4'd0), .unpack_raw(64'h0), .unpack_vals(sram_unpack_vals)
    );

    // Traza: el clúster activo (C0 si run_c0, en otro caso C3)
    assign trace_valid  = run_c0 ? c0_trace_valid  : c3_trace_valid;
    assign trace_kind   = run_c0 ? c0_trace_kind   : c3_trace_kind;
    assign trace_pc     = run_c0 ? c0_trace_pc     : c3_trace_pc;
    assign trace_word   = run_c0 ? c0_trace_word   : c3_trace_word;
    assign trace_cycles = run_c0 ? c0_trace_cycles : c3_trace_cycles;
    assign trace_total  = run_c0 ? c0_trace_total  : c3_trace_total;
    assign trace_trap   = run_c0 ? c0_trace_trap   : c3_trace_trap;
    assign trace_regs   = run_c0 ? c0_trace_regs   : c3_trace_regs;
    assign trace_sp     = run_c0 ? c0_trace_sp     : c3_trace_sp;

    assign dbg_pages_c3 = c3_pages;
    assign dbg_bios_reads_c3 = c3_bios_reads;
    assign dbg_noc_tx_c3 = c3_noc_tx;
    assign dbg_noc_last_dest_c3 = c3_noc_last_dest;
    assign dbg_trap_c3 = c3_trap;
    assign dbg_cycles_c3 = c3_cycles;
    assign dbg_total_c3 = c3_total;
    assign halted_c3 = c3_halted;

    assign dbg_pages_c0 = c0_pages;
    assign dbg_trap_c0 = c0_trap;
    assign dbg_cycles_c0 = c0_cycles;
    assign dbg_total_c0 = c0_total;
    assign halted_c0 = c0_halted;

    assign dbg_elapsed_ns = qpu_elapsed_ns;
    assign dbg_total_ns = qpu_total_ns;
    assign dbg_gates = qpu_gates;
    assign dbg_meas = qpu_meas;
    assign dbg_syndrome = qpu_syndrome;
    assign dbg_native_ops = qpu_native_ops;
    assign dbg_alive = qpu_alive;
    assign dbg_t_vals = sys_dbg_vals;
    assign dbg_tmax = sys_tmax;
    assign noc_bus_ring = noc_ring_bus;
    assign dbg_noc_ring_tx = noc_tx_count;

    // Conectores universales de piezas no usados directamente por el TB
    wire unused_ok = &{1'b0, c3_ready_unused, c0_ready_unused, sram_ready_unused,
                       sys_ready_unused, noc_ready_unused, qpu_ready_unused,
                       noc_tx_accept, noc_last_dst, noc_in_flight, c3_gate_clocks,
                       c0_gate_clocks_u, c0_bios_reads_u, c0_noc_tx_u, c0_noc_last_dest_u};
endmodule
"#);
}

fn emit_socket(w: &mut W, bios_mask: u64) {
    w.s("// =============================================================================\n");
    w.s("// Hölle-ISA v1.0 — Zócalo físico Gen9 (envoltorio del chip ensamblado)\n");
    w.s("// =============================================================================\n");
    w.s("module holle_gen9_socket #(\n    parameter [63:0] EMBEDDED_BIOS_MASK = 64'h");
    w.hex64(bios_mask);
    w.s("\n)(\n");
    w.s(TOP_PORT_DECLS);
    w.s("\n);\n");
    w.s("    holle_assembled_chip #(.EMBEDDED_BIOS_MASK(EMBEDDED_BIOS_MASK)) u_chip (\n");
    w.s(TOP_INST_MAP);
    w.s("\n    );\nendmodule\n");
}

/// Ensambla el chip y el zócalo Gen9 en dos buffers proporcionados por el
/// llamador (sin asignación dinámica).
pub fn assemble_chip(bricks: &str, bios_mask: u64,
                     out_chip: &mut [u8], out_socket: &mut [u8]) -> Result<ChipLinkReport, LinkError> {
    let flags = parse_bricks(bricks)?;
    let mut wc = W::new(out_chip);
    emit_prelude(&mut wc, flags);
    emit_top(&mut wc, flags, bios_mask);
    if wc.over { return Err(LinkError::BufferTooSmall); }
    let chip_len = wc.len;
    let mut ws = W::new(out_socket);
    emit_socket(&mut ws, bios_mask);
    if ws.over { return Err(LinkError::BufferTooSmall); }
    let socket_len = ws.len;
    Ok(ChipLinkReport { chip_len, socket_len, bios_mask, flags })
}
