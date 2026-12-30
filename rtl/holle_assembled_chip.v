// =============================================================================
// Hölle-ISA v1.0 — Chip ensamblado directamente desde piezas Lego
// Generado por holle-isa-core::brick_linker (sin include externo)
// =============================================================================
// =============================================================================
// Hölle-ISA v1.0 (Hito 3) — Contrato físico de piezas Lego
// =============================================================================
// Conectores universales de toda pieza:
//   input  wire          clk
//   input  wire          rst_n
//   input  wire          valid
//   output wire          ready
//   input  wire [1023:0] bus_1024b
//
// Mapa de BIOS_BRICK_MASK (64 bits):
//   [3:0]    clústeres activos C0..C3
//   [11:4]   TILE_DIM sistólico (8..64)
//   [12]     motor CORDIC/GEO presente
//   [16:13]  tipo QPU (0=ninguna,1=rubidio,2=fotónica,3=criogénica)
//   [48:17]  presupuesto COHERENCE_NS
// =============================================================================
`ifndef HOLLE_BRICK_DEFS_VH
`define HOLLE_BRICK_DEFS_VH

// Opcodes (campo [63:58])
localparam [5:0] OP_NOP        = 6'h00;
localparam [5:0] OP_MOV        = 6'h01;
localparam [5:0] OP_ADD        = 6'h02;
localparam [5:0] OP_SUB        = 6'h03;
localparam [5:0] OP_CMP        = 6'h04;
localparam [5:0] OP_JMP        = 6'h05;
localparam [5:0] OP_BEQ        = 6'h06;
localparam [5:0] OP_BNE        = 6'h07;
localparam [5:0] OP_LD64       = 6'h08;
localparam [5:0] OP_ST64       = 6'h09;
localparam [5:0] OP_IRET       = 6'h0A;
localparam [5:0] OP_HALT       = 6'h0B;
localparam [5:0] OP_DMAPREF    = 6'h10;
localparam [5:0] OP_TLOAD      = 6'h11;
localparam [5:0] OP_TSTORE     = 6'h12;
localparam [5:0] OP_SYSMMUL    = 6'h13;
localparam [5:0] OP_SYSFUSED   = 6'h14;
localparam [5:0] OP_SYSATTN    = 6'h15;
localparam [5:0] OP_SYNCMEM    = 6'h16;
localparam [5:0] OP_SYNCSYS    = 6'h17;
localparam [5:0] OP_NOCTX      = 6'h20;
localparam [5:0] OP_NOCRX      = 6'h21;
localparam [5:0] OP_SYNCNOC    = 6'h22;
localparam [5:0] OP_TELEMRD    = 6'h23;
localparam [5:0] OP_KRNACTIF   = 6'h24;
localparam [5:0] OP_MMUSEAL    = 6'h25;
localparam [5:0] OP_CLKGATE    = 6'h26;
localparam [5:0] OP_QPUTOPO    = 6'h30;
localparam [5:0] OP_QBUGATE    = 6'h31;
localparam [5:0] OP_QPUMEAS    = 6'h32;
localparam [5:0] OP_QPUYSNC    = 6'h33;
localparam [5:0] OP_MATHFFT    = 6'h34;
localparam [5:0] OP_MATHCORDIC = 6'h35;
localparam [5:0] OP_MATHPDE    = 6'h36;
localparam [5:0] OP_QPUCNTR    = 6'h37;
localparam [5:0] OP_BIOALIGN   = 6'h38;
localparam [5:0] OP_BIOCTOCH   = 6'h39;
localparam [5:0] OP_GEOPYTH    = 6'h3A;
localparam [5:0] OP_GEOVEC     = 6'h3B;
localparam [5:0] OP_GEOQUAD    = 6'h3C;
localparam [5:0] OP_GEOPROJ    = 6'h3D;

// DTypes
localparam [3:0] DT_NONE = 4'd0;
localparam [3:0] DT_FP8  = 4'd1;
localparam [3:0] DT_I8   = 4'd2;
localparam [3:0] DT_I4   = 4'd3;
localparam [3:0] DT_T2   = 4'd4;
localparam [3:0] DT_CI8  = 4'd5;
localparam [3:0] DT_CFP16= 4'd6;

// Traps
localparam [7:0] TRAP_ILLEGAL_ENCODING   = 8'd1;
localparam [7:0] TRAP_ILLEGAL_DATA       = 8'd2;
localparam [7:0] TRAP_ILLEGAL_OPERAND    = 8'd3;
localparam [7:0] TRAP_ALIGNMENT          = 8'd4;
localparam [7:0] TRAP_SRAM_BOUNDS        = 8'd5;
localparam [7:0] TRAP_MEMORY_FAULT       = 8'd6;
localparam [7:0] TRAP_PRIV_VIOLATION     = 8'd7;
localparam [7:0] TRAP_ILLEGAL_STATE      = 8'd8;
localparam [7:0] TRAP_COHERENCE_EXCEEDED = 8'd9;
localparam [7:0] TRAP_NOC_PROTOCOL       = 8'd10;
localparam [7:0] TRAP_ILLEGAL_INSTRUCTION= 8'd11;

// Comandos hacia bricks aceleradores (campo [7:0] de bus_1024b)
localparam [7:0] SYSOP_TLOAD     = 8'd1;
localparam [7:0] SYSOP_TSTORE    = 8'd2;
localparam [7:0] SYSOP_MATHCORDIC= 8'd3;
localparam [7:0] SYSOP_MATHFFT   = 8'd4;
localparam [7:0] SYSOP_GEOPYTH   = 8'd5;
localparam [7:0] SYSOP_GEOQUAD   = 8'd6;
localparam [7:0] SYSOP_BIOALIGN  = 8'd7;
localparam [7:0] SYSOP_SYSFUSED  = 8'd8;
localparam [7:0] SYSOP_WRITMEAS  = 8'd9;
localparam [7:0] SYSOP_SYSMMUL   = 8'd10;

localparam [7:0] BIOT_DISCOVERY  = 8'd1; // Rsel=1 para telem.rd
localparam [63:0] BIOS_DEFAULT_MASK = 64'h0000_0000_0000_000F;

`endif

// =============================================================================
// Hölle-ISA v1.0 (Hito 3) — Brick decodificador/control/seguridad
// =============================================================================
// Decodifica palabras de 64 bits en 1 ciclo lógico, ejecuta el ISA escalar,
// gestiona la MMU (32 páginas de 64 KiB), el cortafuegos físico
// TRAP_PRIV_VIOLATION (solo CLUSTER_ID==3 puede mmu.seal / clk.gate global),
// el discovery BIOS_BRICK_MASK en 1 ciclo y la interfaz con SRAM, sistólico,
// NoC y puente QPU.

module brick_cpu_core #(
    parameter integer CLUSTER_ID = 3
)(
    input  wire         clk,
    input  wire         rst_n,
    input  wire         run_en,
    input  wire         cfg_anomaly,
    input  wire [63:0]  cfg_bios_mask,
    // SRAM puerto A / escritura CPU
    output wire [21:0]  mem_raddr_a,
    input  wire [63:0]  mem_rdata_a,
    output reg          cpu_we,
    output reg  [21:0]  cpu_waddr,
    output reg  [63:0]  cpu_wdata,
    // Sistólico
    output reg          sys_cmd_valid,
    input  wire         sys_cmd_ready,
    output reg  [1023:0] sys_cmd_bus,
    input  wire         sys_resp_valid,
    output wire         sys_resp_ready,
    input  wire [1023:0] sys_resp_bus,
    input  wire [255:0] sys_tmax,
    input  wire [31:0]  sys_ttags,
    // QPU
    output reg          qpu_cmd_valid,
    input  wire         qpu_cmd_ready,
    output reg  [1023:0] qpu_cmd_bus,
    input  wire         qpu_resp_valid,
    output wire         qpu_resp_ready,
    input  wire [1023:0] qpu_resp_bus,
    output reg          qpu_tick_valid,
    output reg  [31:0]  qpu_tick_cycles,
    // NoC
    output reg          noc_tx_valid,
    output reg  [2:0]   noc_tx_src,
    output reg  [2:0]   noc_tx_dst,
    output reg  [21:0]  noc_tx_addr,
    output reg          noc_sync_valid,
    input  wire         noc_sync_done,
    // Traza de retiro / trap
    output reg          trace_valid,
    output reg  [1:0]   trace_kind,
    output reg  [63:0]  trace_pc,
    output reg  [63:0]  trace_word,
    output reg  [63:0]  trace_cycles,
    output reg  [63:0]  trace_total,
    output reg  [7:0]   trace_trap,
    output reg  [1023:0] trace_regs,
    output reg  [511:0] trace_sp,
    output reg          halted,
    // Depuración
    output reg  [63:0]  dbg_pages,
    output reg  [31:0]  dbg_bios_reads,
    output reg  [31:0]  dbg_noc_tx,
    output reg  [2:0]   dbg_noc_last_dest,
    output reg  [7:0]   dbg_trap_code,
    output reg  [63:0]  dbg_cycles,
    output reg  [63:0]  dbg_total,
    output reg          gate_clocks
);
    // Estados
    localparam C_IDLE   = 4'd0;
    localparam C_FETCH  = 4'd1;
    localparam C_DECODE = 4'd2;
    localparam C_RETIRE = 4'd3;
    localparam C_TRAP   = 4'd4;
    localparam C_HALT   = 4'd5;
    localparam C_LDWAIT = 4'd6;
    localparam C_WRITE  = 4'd7;
    localparam C_TELEM  = 4'd8;
    localparam C_SYSREQ = 4'd9;
    localparam C_SYSWAIT= 4'd10;
    localparam C_QPUREQ = 4'd11;
    localparam C_QPUWAIT= 4'd12;
    localparam C_NOCSYNC= 4'd13;
    localparam C_NOCRXW = 4'd14;

    reg [3:0] cstate;
    reg [63:0] pc;
    reg [63:0] regs [0:15];
    reg [31:0] sp [0:7];
    reg        zf;
    reg [63:0] cycles;
    reg [63:0] total_cycles;
    reg [63:0] cur_pc, cur_word, cur_cycles, next_pc;
    reg [5:0]  cur_opc, w_dst_r;
    reg [28:0] cur_imm;
    reg        cur_was_qpu;
    reg        cur_is_tload;
    reg [2:0]  cur_tload_dst;
    reg        prev_tload;
    reg [2:0]  prev_tload_dst;
    reg [7:0]  trap_code;
    reg [7:0]  meas_tid;
    reg [21:0] rd_addr;
    reg [31:0] ea_r;
    reg [63:0] ld_val;
    // telem.rd loop
    reg [21:0] telem_base;
    reg [8:0]  telem_idx;
    reg        telem_disc;
    reg [31:0] xs_seed;
    reg [31:0] seed_work, tmpw0, tmpw1;
    reg [63:0] telem_word;
    reg [31:0] sel_save;
    reg        inj_save;
    // NoC local
    reg [31:0] noc_pending;
    reg [21:0] rx_base;
    reg [4:0]  rx_idx;
    reg        noc_tx_dst_r;
    integer ii, jj, kk;
    reg [63:0] val64, a64, b64, br_off;
    reg [31:0] val32, ea32, len32;
    reg [7:0]  tr;
    reg [31:0] tmv;
    reg [7:0]  sel8;
    reg [63:0] policy64;

    assign mem_raddr_a = rd_addr;
    assign sys_resp_ready = (cstate == C_SYSWAIT);
    assign qpu_resp_ready = (cstate == C_QPUWAIT);

    wire [5:0] w_opc  = mem_rdata_a[63:58];
    wire [3:0] w_dt   = mem_rdata_a[57:54];
    wire [3:0] w_act  = mem_rdata_a[53:50];
    wire [2:0] w_norm = mem_rdata_a[49:47];
    wire [5:0] w_dst  = mem_rdata_a[46:41];
    wire [5:0] w_src1 = mem_rdata_a[40:35];
    wire [5:0] w_src2 = mem_rdata_a[34:29];
    wire [28:0] w_imm = mem_rdata_a[28:0];

    function [7:0] chk_mem;
        input [63:0] pg;
        input [31:0] addr;
        input [31:0] len;
        input wr;
        integer enda, p, fp, lp;
        reg [1:0] pm;
        begin
            enda = addr + len;
            if (enda < addr || enda > 2097152) chk_mem = TRAP_SRAM_BOUNDS;
            else begin
                chk_mem = 8'd0;
                if (len > 0) begin
                    fp = addr >> 16;
                    lp = (enda - 1) >> 16;
                    for (p = 0; p < 32; p = p + 1) begin
                        if (p >= fp && p <= lp) begin
                            pm = pg[2*p +: 2];
                            if (pm == 2'd2) chk_mem = TRAP_MEMORY_FAULT;
                            else if (pm == 2'd1 && wr) chk_mem = TRAP_MEMORY_FAULT;
                        end
                    end
                end
            end
        end
    endfunction

    function [31:0] tile_bytes_f;
        input [3:0] d;
        begin
            case (d)
                DT_FP8, DT_I8: tile_bytes_f = 4096;
                DT_I4: tile_bytes_f = 2048;
                DT_T2: tile_bytes_f = 1024;
                DT_CI8, DT_CFP16: tile_bytes_f = 8192;
                default: tile_bytes_f = 0;
            endcase
        end
    endfunction

    function [63:0] branch_tgt;
        input [63:0] p;
        input [28:0] im;
        reg signed [31:0] o;
        begin
            o = $signed({im, 3'b000});
            branch_tgt = p + 64'd8 + {{32{o[31]}}, o};
        end
    endfunction

    task emit_trap_now;
        input [7:0] tc;
        begin
            trap_code <= tc;
            cstate <= C_TRAP;
        end
    endtask

    always @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
            cstate <= C_IDLE;
            pc <= 64'h0018_0000;
            zf <= 1'b0;
            cycles <= 0; total_cycles <= 0;
            halted <= 1'b0;
            dbg_trap_code <= 0;
            dbg_pages <= 64'h5555_0000_0000_0000; // páginas 24..31 selladas
            dbg_bios_reads <= 0; dbg_noc_tx <= 0; dbg_noc_last_dest <= 0;
            dbg_cycles <= 0; dbg_total <= 0;
            gate_clocks <= 0;
            noc_pending <= 0;
            prev_tload <= 0; prev_tload_dst <= 0;
            cpu_we <= 1'b0; cpu_waddr <= 0; cpu_wdata <= 0;
            rd_addr <= 22'h0;
            sys_cmd_valid <= 1'b0; sys_cmd_bus <= 1024'h0;
            qpu_cmd_valid <= 1'b0; qpu_cmd_bus <= 1024'h0;
            qpu_tick_valid <= 1'b0; qpu_tick_cycles <= 0;
            noc_tx_valid <= 1'b0; noc_tx_src <= CLUSTER_ID[2:0]; noc_tx_dst <= 0; noc_tx_addr <= 0;
            noc_sync_valid <= 1'b0;
            trace_valid <= 1'b0; trace_kind <= 0;
            trace_pc <= 0; trace_word <= 0; trace_cycles <= 0; trace_total <= 0;
            trace_trap <= 0; trace_regs <= 0; trace_sp <= 0;
            for (ii = 0; ii < 16; ii = ii + 1) regs[ii] <= 0;
            for (ii = 0; ii < 8; ii = ii + 1) sp[ii] <= 0;
            cur_pc <= 0; cur_word <= 0; cur_cycles <= 0; next_pc <= 0;
            cur_opc <= 0; cur_was_qpu <= 0; cur_is_tload <= 0; cur_tload_dst <= 0;
            trap_code <= 0; meas_tid <= 0;
            telem_base <= 0; telem_idx <= 0; telem_disc <= 0;
            xs_seed <= 0; sel_save <= 0; inj_save <= 0;
            ea_r <= 0; telem_word <= 0;
            rx_base <= 0; rx_idx <= 0;
        end else begin
            // Pulsos de un ciclo
            trace_valid <= 1'b0;
            qpu_tick_valid <= 1'b0;
            noc_tx_valid <= 1'b0;

            case (cstate)
                C_IDLE: begin
                    if (run_en) begin
                        cstate <= C_FETCH;
                    end
                end

                C_FETCH: begin
                    cur_pc <= pc;
                    cur_word <= 64'h0;
                    if (pc[2:0] != 3'b000) begin
                        emit_trap_now(TRAP_ALIGNMENT);
                    end else if ((pc + 64'd8) > 64'd2097152) begin
                        emit_trap_now(TRAP_SRAM_BOUNDS);
                    end else begin
                        rd_addr <= pc[21:0];
                        cstate <= C_DECODE;
                    end
                end

                C_DECODE: begin
                    cur_pc <= pc;
                    cur_word <= mem_rdata_a;
                    cur_opc <= w_opc;
                    cur_cycles <= 64'd1;
                    next_pc <= pc + 64'd8;
                    cur_was_qpu <= 1'b0;
                    cur_is_tload <= 1'b0;
                    cur_tload_dst <= 0;
                    cur_imm <= w_imm;
                    w_dst_r <= w_dst;

                    if (w_dt > 4'd6) begin
                        emit_trap_now(TRAP_ILLEGAL_ENCODING);
                    end else begin
                        case (w_opc)
                            OP_NOP: begin
                                cstate <= C_RETIRE;
                            end
                            OP_MOV: begin
                                if (w_src2 == 6'h3F) val64 = {35'b0, w_imm};
                                else if (w_src1 <= 6'h0F) val64 = regs[w_src1[3:0]];
                                else if (w_src1 >= 6'h10 && w_src1 <= 6'h17) val64 = {32'b0, sp[w_src1[2:0]]};
                                else if (w_src1 >= 6'h30 && w_src1 <= 6'h33) val64 = {60'b0, (w_src1 - 6'h30)};
                                else if (w_src1 == 6'h04) val64 = 64'd4;
                                else val64 = 64'h0;
                                if (!(w_src2 == 6'h3F || w_src1 <= 6'h0F ||
                                      (w_src1 >= 6'h10 && w_src1 <= 6'h17) ||
                                      (w_src1 >= 6'h30 && w_src1 <= 6'h33) || w_src1 == 6'h04)) begin
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                end else if (w_dst >= 6'h10 && w_dst <= 6'h17) begin
                                    if (val64 > 64'h1F_FFFF) emit_trap_now(TRAP_SRAM_BOUNDS);
                                    else begin sp[w_dst[2:0]] <= val64[31:0]; cstate <= C_RETIRE; end
                                end else if (w_dst <= 6'h0F) begin
                                    regs[w_dst[3:0]] <= val64; cstate <= C_RETIRE;
                                end else begin
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                end
                            end
                            OP_ADD, OP_SUB: begin
                                if (w_dst > 6'h0F || w_src1 > 6'h0F) emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else if (w_src2 == 6'h3F) begin
                                    a64 = regs[w_src1[3:0]];
                                    b64 = {35'b0, w_imm};
                                    regs[w_dst[3:0]] <= (w_opc == OP_ADD) ? (a64 + b64) : (a64 - b64);
                                    cstate <= C_RETIRE;
                                end else if (w_src2 <= 6'h0F) begin
                                    a64 = regs[w_src1[3:0]];
                                    b64 = regs[w_src2[3:0]];
                                    regs[w_dst[3:0]] <= (w_opc == OP_ADD) ? (a64 + b64) : (a64 - b64);
                                    cstate <= C_RETIRE;
                                end else emit_trap_now(TRAP_ILLEGAL_ENCODING);
                            end
                            OP_CMP: begin
                                if (w_src1 > 6'h0F) emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else if (w_src2 == 6'h3F) begin
                                    zf <= (regs[w_src1[3:0]] == {35'b0, w_imm});
                                    cstate <= C_RETIRE;
                                end else if (w_src2 <= 6'h0F) begin
                                    zf <= (regs[w_src1[3:0]] == regs[w_src2[3:0]]);
                                    cstate <= C_RETIRE;
                                end else emit_trap_now(TRAP_ILLEGAL_ENCODING);
                            end
                            OP_JMP: begin
                                next_pc <= branch_tgt(pc, w_imm);
                                cstate <= C_RETIRE;
                            end
                            OP_BEQ: begin
                                if (zf) next_pc <= branch_tgt(pc, w_imm);
                                cstate <= C_RETIRE;
                            end
                            OP_BNE: begin
                                if (!zf) next_pc <= branch_tgt(pc, w_imm);
                                cstate <= C_RETIRE;
                            end
                            OP_LD64: begin
                                if (w_dst > 6'h0F || w_src1 < 6'h10 || w_src1 > 6'h17)
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    ea32 = sp[w_src1[2:0]] + {3'b0, w_imm};
                                    ea_r <= ea32[21:0];
                                    if (ea32[2:0] != 3'b000) emit_trap_now(TRAP_ALIGNMENT);
                                    else begin
                                        tr = chk_mem(dbg_pages, ea32, 32'd8, 1'b0);
                                        if (tr != 0) emit_trap_now(tr);
                                        else begin
                                            rd_addr <= ea32[21:0];
                                            cstate <= C_LDWAIT;
                                        end
                                    end
                                end
                            end
                            OP_ST64: begin
                                if (w_dst < 6'h10 || w_dst > 6'h17 || w_src1 > 6'h0F)
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    ea32 = sp[w_dst[2:0]] + {3'b0, w_imm};
                                    ea_r <= ea32[21:0];
                                    if (ea32[2:0] != 3'b000) emit_trap_now(TRAP_ALIGNMENT);
                                    else begin
                                        tr = chk_mem(dbg_pages, ea32, 32'd8, 1'b1);
                                        if (tr != 0) emit_trap_now(tr);
                                        else begin
                                            cpu_we <= 1'b1;
                                            cpu_waddr <= ea32[21:0];
                                            cpu_wdata <= regs[w_src1[3:0]];
                                            cstate <= C_WRITE;
                                        end
                                    end
                                end
                            end
                            OP_HALT: begin
                                next_pc <= pc;
                                cstate <= C_RETIRE;
                            end
                            OP_IRET: begin
                                if (trap_code == 0 && dbg_trap_code != 0) begin
                                    dbg_trap_code <= 0; trap_code <= 0; cstate <= C_RETIRE;
                                end else emit_trap_now(TRAP_ILLEGAL_STATE);
                            end
                            OP_TLOAD: begin
                                if (w_dt == DT_NONE || w_dst < 6'h18 || w_dst > 6'h1F ||
                                    w_src1 < 6'h10 || w_src1 > 6'h17)
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    ea32 = sp[w_src1[2:0]] + {3'b0, w_imm};
                                    ea_r <= ea32[21:0];
                                    len32 = tile_bytes_f(w_dt);
                                    if (ea32[7:0] != 8'h00) emit_trap_now(TRAP_ALIGNMENT);
                                    else begin
                                        tr = chk_mem(dbg_pages, ea32, len32, 1'b0);
                                        if (tr != 0) emit_trap_now(tr);
                                        else begin
                                            cur_is_tload <= 1'b1;
                                            cur_tload_dst <= w_dst[2:0];
                                            if (prev_tload && (prev_tload_dst != w_dst[2:0])) cur_cycles <= 64'd1;
                                            else cur_cycles <= 64'd16;
                                            sys_cmd_bus[7:0] <= SYSOP_TLOAD;
                                            sys_cmd_bus[15:8] <= {4'b0, w_dt};
                                            sys_cmd_bus[23:16] <= {4'b0, w_act};
                                            sys_cmd_bus[31:24] <= {4'b0, w_norm};
                                            sys_cmd_bus[63:32] <= {3'b0, w_imm};
                                            sys_cmd_bus[69:64] <= w_dst;
                                            sys_cmd_bus[75:70] <= w_src1;
                                            sys_cmd_bus[81:76] <= w_src2;
                                            sys_cmd_bus[127:96] <= ea32;
                                            sys_cmd_bus[159:128] <= 32'h0;
                                            sys_cmd_bus[255:192] <= 64'h0;
                                            sys_cmd_valid <= 1'b1;
                                            cstate <= C_SYSREQ;
                                        end
                                    end
                                end
                            end
                            OP_TSTORE: begin
                                if (w_dt == DT_NONE || w_dst < 6'h10 || w_dst > 6'h17 ||
                                    w_src1 < 6'h18 || w_src1 > 6'h1F)
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else if (sys_ttags[4*w_src1[2:0] +: 4] != w_dt)
                                    emit_trap_now(TRAP_ILLEGAL_DATA);
                                else begin
                                    ea32 = sp[w_dst[2:0]] + {3'b0, w_imm};
                                    ea_r <= ea32[21:0];
                                    len32 = tile_bytes_f(w_dt);
                                    if (ea32[7:0] != 8'h00) emit_trap_now(TRAP_ALIGNMENT);
                                    else begin
                                        tr = chk_mem(dbg_pages, ea32, len32, 1'b1);
                                        if (tr != 0) emit_trap_now(tr);
                                        else begin
                                            cur_cycles <= 64'd16;
                                            sys_cmd_bus[7:0] <= SYSOP_TSTORE;
                                            sys_cmd_bus[15:8] <= {4'b0, w_dt};
                                            sys_cmd_bus[23:16] <= {4'b0, w_act};
                                            sys_cmd_bus[31:24] <= {4'b0, w_norm};
                                            sys_cmd_bus[63:32] <= {3'b0, w_imm};
                                            sys_cmd_bus[69:64] <= w_dst;
                                            sys_cmd_bus[75:70] <= w_src1;
                                            sys_cmd_bus[81:76] <= w_src2;
                                            sys_cmd_bus[127:96] <= ea32;
                                            sys_cmd_bus[159:128] <= 32'h0;
                                            sys_cmd_bus[255:192] <= 64'h0;
                                            sys_cmd_valid <= 1'b1;
                                            cstate <= C_SYSREQ;
                                        end
                                    end
                                end
                            end
                            OP_SYSFUSED: begin
                                if (w_dt == DT_NONE || w_src1 < 6'h18 || w_src1 > 6'h1F ||
                                    w_src2 < 6'h18 || w_src2 > 6'h1F ||
                                    w_dst < 6'h18 || w_dst > 6'h1F)
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    cur_cycles <= 64'd68;
                                    sys_cmd_bus[7:0] <= SYSOP_SYSFUSED;
                                    sys_cmd_bus[15:8] <= {4'b0, w_dt};
                                    sys_cmd_bus[23:16] <= {4'b0, w_act};
                                    sys_cmd_bus[31:24] <= {4'b0, w_norm};
                                    sys_cmd_bus[63:32] <= {3'b0, w_imm};
                                    sys_cmd_bus[69:64] <= w_dst;
                                    sys_cmd_bus[75:70] <= w_src1;
                                    sys_cmd_bus[81:76] <= w_src2;
                                    sys_cmd_bus[127:96] <= 32'h0;
                                    sys_cmd_bus[159:128] <= 32'h0;
                                    sys_cmd_bus[255:192] <= 64'h0;
                                    sys_cmd_valid <= 1'b1;
                                    cstate <= C_SYSREQ;
                                end
                            end
                            OP_SYSMMUL: begin
                                if (w_dt == DT_NONE || w_src1 < 6'h18 || w_src1 > 6'h1F ||
                                    w_src2 < 6'h18 || w_src2 > 6'h1F ||
                                    !((w_dst >= 6'h18 && w_dst <= 6'h1F) || (w_dst >= 6'h20 && w_dst <= 6'h23)))
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    cur_cycles <= 64'd64;
                                    sys_cmd_bus[7:0] <= SYSOP_SYSMMUL;
                                    sys_cmd_bus[15:8] <= {4'b0, w_dt};
                                    sys_cmd_bus[23:16] <= {4'b0, w_act};
                                    sys_cmd_bus[31:24] <= {4'b0, w_norm};
                                    sys_cmd_bus[63:32] <= {3'b0, w_imm};
                                    sys_cmd_bus[69:64] <= w_dst;
                                    sys_cmd_bus[75:70] <= w_src1;
                                    sys_cmd_bus[81:76] <= w_src2;
                                    sys_cmd_bus[127:96] <= 32'h0;
                                    sys_cmd_bus[159:128] <= 32'h0;
                                    sys_cmd_bus[255:192] <= 64'h0;
                                    sys_cmd_valid <= 1'b1;
                                    cstate <= C_SYSREQ;
                                end
                            end
                            OP_KRNACTIF: begin
                                if (w_dst < 6'h18 || w_dst > 6'h1F || w_src1 > 6'h0F)
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    case (w_dst[2:0])
                                        3'd0: tmv = sys_tmax[31:0];
                                        3'd1: tmv = sys_tmax[63:32];
                                        3'd2: tmv = sys_tmax[95:64];
                                        3'd3: tmv = sys_tmax[127:96];
                                        3'd4: tmv = sys_tmax[159:128];
                                        3'd5: tmv = sys_tmax[191:160];
                                        3'd6: tmv = sys_tmax[223:192];
                                        default: tmv = sys_tmax[255:224];
                                    endcase
                                    if ((regs[w_src1[3:0]] <= 64'h7FFF_FFFF) &&
                                        ({32'b0, tmv} > regs[w_src1[3:0]]))
                                        next_pc <= branch_tgt(pc, w_imm);
                                    cstate <= C_RETIRE;
                                end
                            end
                            OP_MMUSEAL: begin
                                if (CLUSTER_ID != 3) begin
                                    emit_trap_now(TRAP_PRIV_VIOLATION);
                                end else if (w_dst < 6'h10 || w_dst > 6'h17 || w_src1 > 6'h0F) begin
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                end else begin
                                    policy64 = regs[w_src1[3:0]];
                                    if (policy64[63:3] != 61'b0) emit_trap_now(TRAP_ILLEGAL_DATA);
                                    else if (policy64[0] == policy64[1]) emit_trap_now(TRAP_ILLEGAL_DATA);
                                    else begin
                                        ea32 = sp[w_dst[2:0]] + {3'b0, w_imm};
                                        if (ea32[15:0] != 16'h0000) emit_trap_now(TRAP_ALIGNMENT);
                                        else if ((ea32 + 32'd65536) > 32'd2097152) emit_trap_now(TRAP_SRAM_BOUNDS);
                                        else begin
                                            if (policy64[0]) begin
                                                if (dbg_pages[2*(ea32>>16) +: 2] != 2'd2)
                                                    dbg_pages[2*(ea32>>16) +: 2] <= 2'd1;
                                            end else begin
                                                dbg_pages[2*(ea32>>16) +: 2] <= 2'd2;
                                            end
                                            cur_cycles <= 64'd32;
                                            cstate <= C_RETIRE;
                                        end
                                    end
                                end
                            end
                            OP_CLKGATE: begin
                                if (w_src1 > 6'h0F) emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    policy64 = regs[w_src1[3:0]];
                                    if (policy64[63:4] != 60'b0 || policy64[3:0] == 4'b0)
                                        emit_trap_now(TRAP_ILLEGAL_DATA);
                                    else if (w_dst >= 6'h30 && w_dst <= 6'h33) begin
                                        if (CLUSTER_ID != 3 && ((w_dst - 6'h30) != CLUSTER_ID))
                                            emit_trap_now(TRAP_PRIV_VIOLATION);
                                        else begin
                                            if ((w_dst - 6'h30) == CLUSTER_ID) gate_clocks <= 1'b1;
                                            cur_cycles <= 64'd8;
                                            cstate <= C_RETIRE;
                                        end
                                    end else if (w_dst == 6'h04) begin
                                        if (CLUSTER_ID != 3) emit_trap_now(TRAP_PRIV_VIOLATION);
                                        else begin cur_cycles <= 64'd8; cstate <= C_RETIRE; end
                                    end else emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                end
                            end
                            OP_TELEMRD: begin
                                if (w_dst < 6'h10 || w_dst > 6'h17 || w_src1 > 6'h0F)
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    sel8 = regs[w_src1[3:0]][15:0];
                                    if (regs[w_src1[3:0]] >> 16 != 0)
                                        emit_trap_now(TRAP_ILLEGAL_DATA);
                                    else begin
                                        ea32 = sp[w_dst[2:0]] + {3'b0, w_imm};
                                        if (ea32[7:0] != 8'h00) emit_trap_now(TRAP_ALIGNMENT);
                                        else begin
                                            tr = chk_mem(dbg_pages, ea32, 32'd2048, 1'b1);
                                            if (tr != 0) emit_trap_now(tr);
                                            else begin
                                                sel_save <= regs[w_src1[3:0]][31:0];
                                                telem_base <= ea32[21:0];
                                                telem_idx <= 0;
                                                inj_save <= cfg_anomaly;
                                                if (regs[w_src1[3:0]][31:0] == 32'd1) begin
                                                    telem_disc <= 1'b1;
                                                    dbg_bios_reads <= dbg_bios_reads + 1;
                                                    cur_cycles <= 64'd1;
                                                    cpu_we <= 1'b1;
                                                    cpu_waddr <= ea32[21:0];
                                                    cpu_wdata <= cfg_bios_mask;
                                                    xs_seed <= 32'h0;
                                                end else begin
                                                    telem_disc <= 1'b0;
                                                    cur_cycles <= 64'd8;
                                                    seed_work = 32'h9E37_79B9 ^
                                                        (regs[w_src1[3:0]][31:0] * 32'd2654435761) ^
                                                        (cycles[31:0] * 32'd2246822519) ^ 32'hA5A5_5A5A;
                                                    telem_word = 64'h0;
                                                    for (kk = 0; kk < 8; kk = kk + 1) begin
                                                        seed_work = seed_work ^ (seed_work << 13);
                                                        seed_work = seed_work ^ (seed_work >> 17);
                                                        seed_work = seed_work ^ (seed_work << 5);
                                                        if (cfg_anomaly && kk < 8) tmpw0 = 32'h77;
                                                        else tmpw0 = (seed_work >> 8) & 32'hFF;
                                                        telem_word[8*kk +: 8] = tmpw0[7:0];
                                                    end
                                                    xs_seed <= seed_work;
                                                    cpu_we <= 1'b1;
                                                    cpu_waddr <= ea32[21:0];
                                                    cpu_wdata <= telem_word;
                                                end
                                                cstate <= C_TELEM;
                                            end
                                        end
                                    end
                                end
                            end
                            OP_NOCTX: begin
                                if (!(w_dst == 6'h04 || (w_dst >= 6'h30 && w_dst <= 6'h33)) ||
                                    w_src1 < 6'h10 || w_src1 > 6'h17)
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    ea32 = sp[w_src1[2:0]] + {3'b0, w_imm};
                                    if (ea32[6:0] != 7'h00) emit_trap_now(TRAP_ALIGNMENT);
                                    else begin
                                        tr = chk_mem(dbg_pages, ea32, 32'd128, 1'b0);
                                        if (tr != 0) emit_trap_now(tr);
                                        else begin
                                            noc_pending <= noc_pending + 1;
                                            dbg_noc_tx <= dbg_noc_tx + 1;
                                            if (w_dst == 6'h04) dbg_noc_last_dest <= 3'd4;
                                            else dbg_noc_last_dest <= w_dst[2:0];
                                            noc_tx_src <= CLUSTER_ID[2:0];
                                            noc_tx_dst <= (w_dst == 6'h04) ? 3'd4 : w_dst[2:0];
                                            noc_tx_addr <= ea32[21:0];
                                            noc_tx_valid <= 1'b1;
                                            cur_cycles <= 64'd32;
                                            cstate <= C_RETIRE;
                                        end
                                    end
                                end
                            end
                            OP_NOCRX: begin
                                if (w_dst < 6'h10 || w_dst > 6'h17 ||
                                    !(w_src1 == 6'h04 || (w_src1 >= 6'h30 && w_src1 <= 6'h33)))
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    ea32 = sp[w_dst[2:0]] + {3'b0, w_imm};
                                    if (ea32[6:0] != 7'h00) emit_trap_now(TRAP_ALIGNMENT);
                                    else begin
                                        tr = chk_mem(dbg_pages, ea32, 32'd128, 1'b1);
                                        if (tr != 0) emit_trap_now(tr);
                                        else begin
                                            rx_base <= ea32[21:0];
                                            rx_idx <= 5'd0;
                                            cpu_we <= 1'b1;
                                            cpu_waddr <= ea32[21:0];
                                            cpu_wdata <= 64'h0;
                                            cur_cycles <= 64'd32;
                                            cstate <= C_NOCRXW;
                                        end
                                    end
                                end
                            end
                            OP_SYNCNOC: begin
                                noc_pending <= 0;
                                noc_sync_valid <= 1'b1;
                                cstate <= C_NOCSYNC;
                            end
                            OP_SYNCMEM: begin cur_cycles <= 64'd4; cstate <= C_RETIRE; end
                            OP_SYNCSYS: begin cur_cycles <= 64'd8; cstate <= C_RETIRE; end
                            OP_QPUTOPO, OP_QBUGATE, OP_QPUMEAS, OP_QPUYSNC: begin
                                cur_was_qpu <= 1'b1;
                                qpu_cmd_valid <= 1'b1;
                                qpu_cmd_bus[7:0] <= {2'b0, w_opc};
                                qpu_cmd_bus[15:8] <= {4'b0, w_dt};
                                qpu_cmd_bus[23:16] <= {4'b0, w_act};
                                qpu_cmd_bus[63:32] <= {3'b0, w_imm};
                                qpu_cmd_bus[69:64] <= w_dst;
                                qpu_cmd_bus[75:70] <= w_src1;
                                qpu_cmd_bus[81:76] <= w_src2;
                                qpu_cmd_bus[127:96] <= 32'h0;
                                if (w_opc == OP_QBUGATE) begin
                                    qpu_cmd_bus[63:32] <= {{3{w_imm[28]}}, w_imm};
                                    qpu_cmd_bus[159:128] <= 32'h0;
                                end else if (w_opc == OP_QPUTOPO || w_opc == OP_QPUMEAS) begin
                                    qpu_cmd_bus[159:128] <= regs[w_src1[3:0]][31:0];
                                end else begin
                                    qpu_cmd_bus[159:128] <= 32'h0;
                                end
                                qpu_cmd_bus[255:192] <= 64'h0;
                                meas_tid <= w_dst[2:0] | 3'd0;
                                cstate <= C_QPUREQ;
                            end
                            OP_MATHFFT: begin
                                if (w_dst < 6'h18 || w_dst > 6'h1F ||
                                    w_src1 < 6'h18 || w_src1 > 6'h1F)
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    cur_cycles <= 64'd4096;
                                    sys_cmd_bus[7:0] <= SYSOP_MATHFFT;
                                    sys_cmd_bus[15:8] <= {4'b0, w_dt};
                                    sys_cmd_bus[23:16] <= {4'b0, w_act};
                                    sys_cmd_bus[31:24] <= {4'b0, w_norm};
                                    sys_cmd_bus[63:32] <= {3'b0, w_imm};
                                    sys_cmd_bus[69:64] <= w_dst;
                                    sys_cmd_bus[75:70] <= w_src1;
                                    sys_cmd_bus[81:76] <= w_src2;
                                    sys_cmd_bus[127:96] <= 32'h0;
                                    sys_cmd_bus[159:128] <= 32'h0;
                                    sys_cmd_bus[255:192] <= 64'h0;
                                    sys_cmd_valid <= 1'b1;
                                    cstate <= C_SYSREQ;
                                end
                            end
                            OP_MATHCORDIC: begin
                                if (w_dst < 6'h18 || w_dst > 6'h1F ||
                                    w_src1 < 6'h18 || w_src1 > 6'h1F || w_src2 > 6'h0F)
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    cur_cycles <= 64'd64;
                                    sys_cmd_bus[7:0] <= SYSOP_MATHCORDIC;
                                    sys_cmd_bus[15:8] <= {4'b0, w_dt};
                                    sys_cmd_bus[23:16] <= {4'b0, w_act};
                                    sys_cmd_bus[31:24] <= {4'b0, w_norm};
                                    sys_cmd_bus[63:32] <= {3'b0, w_imm};
                                    sys_cmd_bus[69:64] <= w_dst;
                                    sys_cmd_bus[75:70] <= w_src1;
                                    sys_cmd_bus[81:76] <= w_src2;
                                    sys_cmd_bus[127:96] <= 32'h0;
                                    sys_cmd_bus[159:128] <= regs[w_src2[3:0]][31:0];
                                    sys_cmd_bus[255:192] <= 64'h0;
                                    sys_cmd_valid <= 1'b1;
                                    cstate <= C_SYSREQ;
                                end
                            end
                            OP_BIOALIGN: begin
                                if (w_dst < 6'h18 || w_dst > 6'h1F ||
                                    w_src1 < 6'h18 || w_src1 > 6'h1F ||
                                    w_src2 < 6'h18 || w_src2 > 6'h1F)
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    cur_cycles <= 64'd2048;
                                    sys_cmd_bus[7:0] <= SYSOP_BIOALIGN;
                                    sys_cmd_bus[15:8] <= {4'b0, w_dt};
                                    sys_cmd_bus[23:16] <= {4'b0, w_act};
                                    sys_cmd_bus[31:24] <= {4'b0, w_norm};
                                    sys_cmd_bus[63:32] <= {3'b0, w_imm};
                                    sys_cmd_bus[69:64] <= w_dst;
                                    sys_cmd_bus[75:70] <= w_src1;
                                    sys_cmd_bus[81:76] <= w_src2;
                                    sys_cmd_bus[127:96] <= 32'h0;
                                    sys_cmd_bus[159:128] <= 32'h0;
                                    sys_cmd_bus[255:192] <= 64'h0;
                                    sys_cmd_valid <= 1'b1;
                                    cstate <= C_SYSREQ;
                                end
                            end
                            OP_GEOPYTH: begin
                                if (w_dst < 6'h18 || w_dst > 6'h1F ||
                                    w_src1 < 6'h18 || w_src1 > 6'h1F ||
                                    (w_act != 4'd0 && (w_src2 < 6'h18 || w_src2 > 6'h1F)))
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    cur_cycles <= 64'd128;
                                    sys_cmd_bus[7:0] <= SYSOP_GEOPYTH;
                                    sys_cmd_bus[15:8] <= {4'b0, w_dt};
                                    sys_cmd_bus[23:16] <= {4'b0, w_act};
                                    sys_cmd_bus[31:24] <= {4'b0, w_norm};
                                    sys_cmd_bus[63:32] <= {3'b0, w_imm};
                                    sys_cmd_bus[69:64] <= w_dst;
                                    sys_cmd_bus[75:70] <= w_src1;
                                    sys_cmd_bus[81:76] <= w_src2;
                                    sys_cmd_bus[127:96] <= 32'h0;
                                    sys_cmd_bus[159:128] <= 32'h0;
                                    sys_cmd_bus[255:192] <= 64'h0;
                                    sys_cmd_valid <= 1'b1;
                                    cstate <= C_SYSREQ;
                                end
                            end
                            OP_GEOQUAD: begin
                                if (w_dst < 6'h20 || w_dst > 6'h23 ||
                                    w_src1 < 6'h18 || w_src1 > 6'h1F ||
                                    w_src2 < 6'h18 || w_src2 > 6'h1F)
                                    emit_trap_now(TRAP_ILLEGAL_ENCODING);
                                else begin
                                    cur_cycles <= 64'd512;
                                    sys_cmd_bus[7:0] <= SYSOP_GEOQUAD;
                                    sys_cmd_bus[15:8] <= {4'b0, w_dt};
                                    sys_cmd_bus[23:16] <= {4'b0, w_act};
                                    sys_cmd_bus[31:24] <= {4'b0, w_norm};
                                    sys_cmd_bus[63:32] <= {3'b0, w_imm};
                                    sys_cmd_bus[69:64] <= w_dst;
                                    sys_cmd_bus[75:70] <= w_src1;
                                    sys_cmd_bus[81:76] <= w_src2;
                                    sys_cmd_bus[127:96] <= 32'h0;
                                    sys_cmd_bus[159:128] <= 32'h0;
                                    sys_cmd_bus[255:192] <= 64'h0;
                                    sys_cmd_valid <= 1'b1;
                                    cstate <= C_SYSREQ;
                                end
                            end
                            default: begin
                                emit_trap_now(TRAP_ILLEGAL_ENCODING);
                            end
                        endcase
                    end
                end

                C_LDWAIT: begin
                    regs[w_dst_r[3:0]] <= mem_rdata_a;
                    cstate <= C_RETIRE;
                end

                C_WRITE: begin
                    cpu_we <= 1'b0;
                    cstate <= C_RETIRE;
                end

                C_TELEM: begin
                    if (telem_idx == 9'd255) begin
                        cpu_we <= 1'b0;
                        cstate <= C_RETIRE;
                    end else begin
                        telem_idx <= telem_idx + 1;
                        cpu_waddr <= telem_base + ((telem_idx + 1) * 8);
                        if (telem_disc) begin
                            cpu_wdata <= 64'h0;
                        end else begin
                            seed_work = xs_seed;
                            telem_word = 64'h0;
                            for (kk = 0; kk < 8; kk = kk + 1) begin
                                seed_work = seed_work ^ (seed_work << 13);
                                seed_work = seed_work ^ (seed_work >> 17);
                                seed_work = seed_work ^ (seed_work << 5);
                                if (inj_save && ((telem_idx * 8 + kk) < 8)) tmpw0 = 32'h77;
                                else tmpw0 = (seed_work >> 8) & 32'hFF;
                                telem_word[8*kk +: 8] = tmpw0[7:0];
                            end
                            xs_seed <= seed_work;
                            cpu_wdata <= telem_word;
                        end
                    end
                end

                C_SYSREQ: begin
                    if (sys_cmd_ready) begin
                        sys_cmd_valid <= 1'b0;
                        cstate <= C_SYSWAIT;
                    end
                end
                C_SYSWAIT: begin
                    if (sys_resp_valid) begin
                        if (sys_resp_bus[7:0] != 8'd0) begin
                            emit_trap_now(sys_resp_bus[7:0]);
                        end else begin
                            cstate <= C_RETIRE;
                        end
                    end
                end

                C_QPUREQ: begin
                    if (qpu_cmd_ready) begin
                        qpu_cmd_valid <= 1'b0;
                        cstate <= C_QPUWAIT;
                    end
                end
                C_QPUWAIT: begin
                    if (qpu_resp_valid) begin
                        if (qpu_resp_bus[7:0] != 8'd0) begin
                            emit_trap_now(qpu_resp_bus[7:0]);
                        end else begin
                            cur_cycles <= {32'b0, qpu_resp_bus[39:8]};
                            if (cur_opc == OP_QPUMEAS) begin
                                sys_cmd_valid <= 1'b1;
                                sys_cmd_bus <= 1024'h0;
                                sys_cmd_bus[7:0] <= SYSOP_WRITMEAS;
                                sys_cmd_bus[15:8] <= {4'b0, DT_I4};
                                sys_cmd_bus[69:64] <= {3'b0, meas_tid};
                                sys_cmd_bus[255:192] <= qpu_resp_bus[103:40];
                                cstate <= C_SYSREQ;
                            end else begin
                                cstate <= C_RETIRE;
                            end
                        end
                    end
                end

                C_NOCSYNC: begin
                    if (noc_sync_done) begin
                        noc_sync_valid <= 1'b0;
                        cur_cycles <= 64'd16;
                        cstate <= C_RETIRE;
                    end
                end

                C_NOCRXW: begin
                    if (rx_idx == 5'd15) begin
                        cpu_we <= 1'b0;
                        cstate <= C_RETIRE;
                    end else begin
                        rx_idx <= rx_idx + 5'd1;
                        cpu_waddr <= rx_base + ((rx_idx + 1) * 8);
                        cpu_we <= 1'b1;
                        cpu_wdata <= 64'h0;
                    end
                end

                C_TRAP: begin
                    halted <= 1'b1;
                    dbg_trap_code <= trap_code;
                    trace_valid <= 1'b1;
                    trace_kind <= 2'd2;
                    trace_pc <= cur_pc;
                    trace_word <= cur_word;
                    trace_cycles <= 64'd0;
                    trace_total <= total_cycles;
                    trace_trap <= trap_code;
                    for (ii = 0; ii < 16; ii = ii + 1)
                        trace_regs[64*ii +: 64] <= regs[ii];
                    for (ii = 0; ii < 8; ii = ii + 1)
                        trace_sp[64*ii +: 64] <= {32'b0, sp[ii]};
                    cstate <= C_HALT;
                end

                C_RETIRE: begin
                    cycles <= cycles + cur_cycles;
                    total_cycles <= total_cycles + cur_cycles;
                    dbg_cycles <= cycles + cur_cycles;
                    dbg_total <= total_cycles + cur_cycles;
                    trace_valid <= 1'b1;
                    trace_kind <= 2'd1;
                    trace_pc <= cur_pc;
                    trace_word <= cur_word;
                    trace_cycles <= cur_cycles;
                    trace_total <= total_cycles + cur_cycles;
                    trace_trap <= 8'd0;
                    for (ii = 0; ii < 16; ii = ii + 1)
                        trace_regs[64*ii +: 64] <= regs[ii];
                    for (ii = 0; ii < 8; ii = ii + 1)
                        trace_sp[64*ii +: 64] <= {32'b0, sp[ii]};
                    if (cur_opc == OP_HALT) begin
                        halted <= 1'b1;
                        pc <= cur_pc;
                        cstate <= C_HALT;
                    end else begin
                        pc <= next_pc;
                        cstate <= C_FETCH;
                    end
                    if (cur_opc == OP_TLOAD) begin
                        prev_tload <= 1'b1;
                        prev_tload_dst <= cur_tload_dst;
                    end else begin
                        prev_tload <= 1'b0;
                    end
                    if (!cur_was_qpu) begin
                        qpu_tick_valid <= 1'b1;
                        qpu_tick_cycles <= cur_cycles[31:0];
                    end
                end

                C_HALT: begin
                    // Núcleo detenido (halt o trap)
                end
                default: cstate <= C_IDLE;
            endcase
        end
    end

    // Wrapper de ladrillo C3 / C0 (conectores universales expuestos)
    // (los módulos brick_decoder_c3 y brick_decoder_c0 se definen abajo)
endmodule

module brick_decoder_c3(
    input  wire          clk,
    input  wire          rst_n,
    input  wire          valid,
    output wire          ready,
    input  wire [1023:0] bus_1024b,
    input  wire          run_en,
    input  wire          cfg_anomaly,
    input  wire [63:0]   cfg_bios_mask,
    output wire [21:0]   mem_raddr_a,
    input  wire [63:0]   mem_rdata_a,
    output wire          cpu_we,
    output wire [21:0]   cpu_waddr,
    output wire [63:0]   cpu_wdata,
    output wire          sys_cmd_valid,
    input  wire          sys_cmd_ready,
    output wire [1023:0] sys_cmd_bus,
    input  wire          sys_resp_valid,
    output wire          sys_resp_ready,
    input  wire [1023:0] sys_resp_bus,
    input  wire [255:0]  sys_tmax,
    input  wire [31:0]   sys_ttags,
    output wire          qpu_cmd_valid,
    input  wire          qpu_cmd_ready,
    output wire [1023:0] qpu_cmd_bus,
    input  wire          qpu_resp_valid,
    output wire          qpu_resp_ready,
    input  wire [1023:0] qpu_resp_bus,
    output wire          qpu_tick_valid,
    output wire [31:0]   qpu_tick_cycles,
    output wire          noc_tx_valid,
    output wire [2:0]    noc_tx_src,
    output wire [2:0]    noc_tx_dst,
    output wire [21:0]   noc_tx_addr,
    output wire          noc_sync_valid,
    input  wire          noc_sync_done,
    output wire          trace_valid,
    output wire [1:0]    trace_kind,
    output wire [63:0]   trace_pc,
    output wire [63:0]   trace_word,
    output wire [63:0]   trace_cycles,
    output wire [63:0]   trace_total,
    output wire [7:0]    trace_trap,
    output wire [1023:0] trace_regs,
    output wire [511:0]  trace_sp,
    output wire          halted,
    output wire [63:0]   dbg_pages,
    output wire [31:0]   dbg_bios_reads,
    output wire [31:0]   dbg_noc_tx,
    output wire [2:0]    dbg_noc_last_dest,
    output wire [7:0]    dbg_trap_code,
    output wire [63:0]   dbg_cycles,
    output wire [63:0]   dbg_total,
    output wire          gate_clocks
);
    assign ready = 1'b1;
    brick_cpu_core #(.CLUSTER_ID(3)) u_core(
        .clk(clk), .rst_n(rst_n), .run_en(run_en), .cfg_anomaly(cfg_anomaly),
        .cfg_bios_mask(cfg_bios_mask),
        .mem_raddr_a(mem_raddr_a), .mem_rdata_a(mem_rdata_a),
        .cpu_we(cpu_we), .cpu_waddr(cpu_waddr), .cpu_wdata(cpu_wdata),
        .sys_cmd_valid(sys_cmd_valid), .sys_cmd_ready(sys_cmd_ready), .sys_cmd_bus(sys_cmd_bus),
        .sys_resp_valid(sys_resp_valid), .sys_resp_ready(sys_resp_ready), .sys_resp_bus(sys_resp_bus),
        .sys_tmax(sys_tmax), .sys_ttags(sys_ttags),
        .qpu_cmd_valid(qpu_cmd_valid), .qpu_cmd_ready(qpu_cmd_ready), .qpu_cmd_bus(qpu_cmd_bus),
        .qpu_resp_valid(qpu_resp_valid), .qpu_resp_ready(qpu_resp_ready), .qpu_resp_bus(qpu_resp_bus),
        .qpu_tick_valid(qpu_tick_valid), .qpu_tick_cycles(qpu_tick_cycles),
        .noc_tx_valid(noc_tx_valid), .noc_tx_src(noc_tx_src), .noc_tx_dst(noc_tx_dst),
        .noc_tx_addr(noc_tx_addr), .noc_sync_valid(noc_sync_valid), .noc_sync_done(noc_sync_done),
        .trace_valid(trace_valid), .trace_kind(trace_kind), .trace_pc(trace_pc), .trace_word(trace_word),
        .trace_cycles(trace_cycles), .trace_total(trace_total), .trace_trap(trace_trap),
        .trace_regs(trace_regs), .trace_sp(trace_sp), .halted(halted),
        .dbg_pages(dbg_pages), .dbg_bios_reads(dbg_bios_reads), .dbg_noc_tx(dbg_noc_tx),
        .dbg_noc_last_dest(dbg_noc_last_dest), .dbg_trap_code(dbg_trap_code),
        .dbg_cycles(dbg_cycles), .dbg_total(dbg_total), .gate_clocks(gate_clocks)
    );
endmodule

module brick_decoder_c0(
    input  wire          clk,
    input  wire          rst_n,
    input  wire          valid,
    output wire          ready,
    input  wire [1023:0] bus_1024b,
    input  wire          run_en,
    input  wire          cfg_anomaly,
    input  wire [63:0]   cfg_bios_mask,
    output wire [21:0]   mem_raddr_a,
    input  wire [63:0]   mem_rdata_a,
    output wire          cpu_we,
    output wire [21:0]   cpu_waddr,
    output wire [63:0]   cpu_wdata,
    output wire          trace_valid,
    output wire [1:0]    trace_kind,
    output wire [63:0]   trace_pc,
    output wire [63:0]   trace_word,
    output wire [63:0]   trace_cycles,
    output wire [63:0]   trace_total,
    output wire [7:0]    trace_trap,
    output wire [1023:0] trace_regs,
    output wire [511:0]  trace_sp,
    output wire          halted,
    output wire [63:0]   dbg_pages,
    output wire [7:0]    dbg_trap_code,
    output wire [63:0]   dbg_cycles,
    output wire [63:0]   dbg_total
);
    assign ready = 1'b1;
    wire sys_cmd_valid_u, sys_resp_ready_u, qpu_cmd_valid_u, qpu_resp_ready_u;
    wire qpu_tick_valid_u, noc_tx_valid_u, noc_sync_valid_u, gate_clocks_u;
    wire [1023:0] sys_cmd_bus_u, qpu_cmd_bus_u;
    wire [31:0] qpu_tick_cycles_u, dbg_bios_reads_u, dbg_noc_tx_u;
    wire [2:0] noc_tx_src_u, noc_tx_dst_u, dbg_noc_last_dest_u;
    wire [21:0] noc_tx_addr_u;
    brick_cpu_core #(.CLUSTER_ID(0)) u_core(
        .clk(clk), .rst_n(rst_n), .run_en(run_en), .cfg_anomaly(cfg_anomaly),
        .cfg_bios_mask(cfg_bios_mask),
        .mem_raddr_a(mem_raddr_a), .mem_rdata_a(mem_rdata_a),
        .cpu_we(cpu_we), .cpu_waddr(cpu_waddr), .cpu_wdata(cpu_wdata),
        .sys_cmd_valid(sys_cmd_valid_u), .sys_cmd_ready(1'b0), .sys_cmd_bus(sys_cmd_bus_u),
        .sys_resp_valid(1'b0), .sys_resp_ready(sys_resp_ready_u), .sys_resp_bus(1024'h0),
        .sys_tmax(256'h0), .sys_ttags(32'h0),
        .qpu_cmd_valid(qpu_cmd_valid_u), .qpu_cmd_ready(1'b0), .qpu_cmd_bus(qpu_cmd_bus_u),
        .qpu_resp_valid(1'b0), .qpu_resp_ready(qpu_resp_ready_u), .qpu_resp_bus(1024'h0),
        .qpu_tick_valid(qpu_tick_valid_u), .qpu_tick_cycles(qpu_tick_cycles_u),
        .noc_tx_valid(noc_tx_valid_u), .noc_tx_src(noc_tx_src_u), .noc_tx_dst(noc_tx_dst_u),
        .noc_tx_addr(noc_tx_addr_u), .noc_sync_valid(noc_sync_valid_u), .noc_sync_done(1'b0),
        .trace_valid(trace_valid), .trace_kind(trace_kind), .trace_pc(trace_pc), .trace_word(trace_word),
        .trace_cycles(trace_cycles), .trace_total(trace_total), .trace_trap(trace_trap),
        .trace_regs(trace_regs), .trace_sp(trace_sp), .halted(halted),
        .dbg_pages(dbg_pages), .dbg_bios_reads(dbg_bios_reads_u), .dbg_noc_tx(dbg_noc_tx_u),
        .dbg_noc_last_dest(dbg_noc_last_dest_u), .dbg_trap_code(dbg_trap_code),
        .dbg_cycles(dbg_cycles), .dbg_total(dbg_total), .gate_clocks(gate_clocks_u)
    );
endmodule

// =============================================================================
// Hölle-ISA v1.0 (Hito 3) — Brick SRAM 2 MiB + Unpack combinacional
// =============================================================================
// 32 páginas MMU de 64 KiB. La memoria es un macro físico (blackbox para
// síntesis Yosys, conductual para simulación Icarus). El brick expone dos
// puertos de lectura (CPU y sistólico) y un puerto de escritura arbitrado,
// además de la expansión combinacional .i4/.i8/.fp8/.t2/.ci8/.cfp16.

(* blackbox *)
module sram_2m(
    input  wire        clk,
    input  wire        we,
    input  wire [21:0] waddr,
    input  wire [63:0] wdata,
    input  wire [21:0] raddr_a,
    output wire [63:0] rdata_a,
    input  wire [21:0] raddr_b,
    output wire [63:0] rdata_b,
    input  wire [21:0] dbg_raddr,
    output wire [63:0] dbg_rdata
);
`ifndef SYNTHESIS
    reg [7:0] mem [0:2097151];
    integer ii;
    initial begin
        for (ii = 0; ii < 2097152; ii = ii + 1) mem[ii] = 8'h00;
    end
    assign rdata_a = {mem[raddr_a+7], mem[raddr_a+6], mem[raddr_a+5], mem[raddr_a+4],
                      mem[raddr_a+3], mem[raddr_a+2], mem[raddr_a+1], mem[raddr_a]};
    assign rdata_b = {mem[raddr_b+7], mem[raddr_b+6], mem[raddr_b+5], mem[raddr_b+4],
                      mem[raddr_b+3], mem[raddr_b+2], mem[raddr_b+1], mem[raddr_b]};
    assign dbg_rdata = {mem[dbg_raddr+7], mem[dbg_raddr+6], mem[dbg_raddr+5], mem[dbg_raddr+4],
                        mem[dbg_raddr+3], mem[dbg_raddr+2], mem[dbg_raddr+1], mem[dbg_raddr]};
    always @(posedge clk) begin
        if (we) begin
            mem[waddr]   <= wdata[7:0];
            mem[waddr+1] <= wdata[15:8];
            mem[waddr+2] <= wdata[23:16];
            mem[waddr+3] <= wdata[31:24];
            mem[waddr+4] <= wdata[39:32];
            mem[waddr+5] <= wdata[47:40];
            mem[waddr+6] <= wdata[55:48];
            mem[waddr+7] <= wdata[63:56];
        end
    end
`endif
endmodule

// Expansión combinacional de un bloque de 64 bits a 16 valores con signo
// (8 bits cada uno, empaquetados en [127:0]).
module brick_unpack_comb(
    input  wire [3:0]   dtype,
    input  wire [63:0]  raw,
    output reg  [127:0] vals
);
    integer b;
    reg [7:0] by;
    reg [3:0] nib;
    reg signed [15:0] tmp;
    function signed [15:0] fp8_dec;
        input [7:0] v;
        reg [3:0] e;
        reg [2:0] m;
        integer ev;
        begin
            e = v[6:3];
            m = v[2:0];
            if (v[7:6] == 2'b00 && e == 0 && m == 0) ev = 0;
            else if (e == 15 && m == 7) ev = 0; // NaN -> 0
            else if (e == 0) ev = 0;
            else begin
                // redondeo entero de 2^(e-7)*(1+m/8)
                ev = ((8 + m) << (e - 7)) >> 3;
                if (e < 7) ev = 0;
            end
            if (v[7]) fp8_dec = -ev; else fp8_dec = ev;
        end
    endfunction
    always @* begin
        vals = 128'h0;
        case (dtype)
            4'd3: begin // I4: 16 nibbles
                for (b = 0; b < 8; b = b + 1) begin
                    nib = raw[8*b +: 4];
                    tmp = nib[3] ? (nib - 16) : nib;
                    vals[8*(2*b) +: 8] = tmp[7:0];
                    nib = raw[8*b+4 +: 4];
                    tmp = nib[3] ? (nib - 16) : nib;
                    vals[8*(2*b+1) +: 8] = tmp[7:0];
                end
            end
            4'd2, 4'd5: begin // I8/CI8: bytes con signo
                for (b = 0; b < 8; b = b + 1) begin
                    tmp = raw[8*b +: 8];
                    if (tmp[7]) tmp = tmp | 16'hff00;
                    vals[8*b +: 8] = tmp[7:0];
                end
            end
            4'd1: begin // FP8
                for (b = 0; b < 8; b = b + 1) begin
                    tmp = fp8_dec(raw[8*b +: 8]);
                    vals[8*b +: 8] = tmp[7:0];
                end
            end
            4'd6: begin // CFP16: 4 pares (re,im) fp8
                for (b = 0; b < 8; b = b + 1) begin
                    tmp = fp8_dec(raw[8*b +: 8]);
                    vals[8*b +: 8] = tmp[7:0];
                end
            end
            4'd4: begin // T2: 16 primeros códigos 2-bit
                for (b = 0; b < 16; b = b + 1) begin
                    nib = (raw >> (2*b)) & 3;
                    if (nib == 1) vals[8*b +: 8] = 8'h01;
                    else if (nib == 3) vals[8*b +: 8] = 8'hff;
                    else vals[8*b +: 8] = 8'h00;
                end
            end
            default: vals = 128'h0;
        endcase
    end
endmodule

module brick_sram_unpack(
    input  wire          clk,
    input  wire          rst_n,
    input  wire          valid,
    output wire          ready,
    input  wire [1023:0] bus_1024b,
    // Puerto CPU (lectura A / escritura CPU)
    input  wire [21:0]   raddr_a,
    output wire [63:0]   rdata_a,
    input  wire          cpu_we,
    input  wire [21:0]   cpu_waddr,
    input  wire [63:0]   cpu_wdata,
    // Puerto sistólico (lectura B / escritura sistólica)
    input  wire [21:0]   raddr_b,
    output wire [63:0]   rdata_b,
    input  wire          sys_we,
    input  wire [21:0]   sys_waddr,
    input  wire [63:0]   sys_wdata,
    // Puerto host de carga
    input  wire          host_we,
    input  wire [21:0]   host_waddr,
    input  wire [63:0]   host_wdata,
    // Puerto de depuración
    input  wire [21:0]   dbg_raddr,
    output wire [63:0]   dbg_rdata,
    // Unpack combinacional expuesto
    input  wire [3:0]    unpack_dtype,
    input  wire [63:0]   unpack_raw,
    output wire [127:0]  unpack_vals
);
    assign ready = 1'b1;
    wire we = sys_we | cpu_we | host_we;
    wire [21:0] waddr = sys_we ? sys_waddr : (cpu_we ? cpu_waddr : host_waddr);
    wire [63:0] wdata = sys_we ? sys_wdata : (cpu_we ? cpu_wdata : host_wdata);

    sram_2m u_mem(
        .clk(clk), .we(we), .waddr(waddr), .wdata(wdata),
        .raddr_a(raddr_a), .rdata_a(rdata_a),
        .raddr_b(raddr_b), .rdata_b(rdata_b),
        .dbg_raddr(dbg_raddr), .dbg_rdata(dbg_rdata)
    );

    brick_unpack_comb u_unpack(
        .dtype(unpack_dtype), .raw(unpack_raw), .vals(unpack_vals)
    );
endmodule

// =============================================================================
// Hölle-ISA v1.0 (Hito 3) — Brick sistólico / geométrico / bio
// =============================================================================
// Motor parametrizable TILE_DIM=64 (escalable a 64x64). Implementa
// Tload/Tstore .i4/.i8/.fp8/.t2/.ci8/.cfp16, multiplicación matricial,
// RMSNorm, activaciones ReLU/SiLU/GELU, CORDIC, geo.pyth, geo.quad,
// math.fft 64x64 y bio.align. Para síntesis Yosys es un macro físico
// (blackbox) con interfaz universal valid/ready/bus_1024b.

(* blackbox *)
module brick_systolic_math(
    input  wire          clk,
    input  wire          rst_n,
    input  wire          valid,
    output wire          ready,
    input  wire [1023:0] bus_1024b,
    // Comandos desde el decodificador
    input  wire          cmd_valid,
    output wire          cmd_ready,
    input  wire [1023:0] cmd_bus,
    output reg           resp_valid,
    input  wire          resp_ready,
    output reg  [1023:0] resp_bus,
    // Memoria SRAM (puerto B lectura, maestro escritura)
    output reg  [21:0]   mem_raddr_b,
    input  wire [63:0]   mem_rdata_b,
    output wire          mem_we_sys,
    output wire [21:0]   mem_waddr_sys,
    output wire [63:0]   mem_wdata_sys,
    // Configuración física
    input  wire          cfg_anomaly,
    // Observabilidad de checkpoints
    output wire [1151:0] dbg_vals,
    output wire [255:0]  tmax_flat,
    output wire [31:0]   ttag_flat
);
`ifndef SYNTHESIS
    localparam S_IDLE  = 2'd0;
    localparam S_LOAD  = 2'd1;
    localparam S_STORE = 2'd2;
    localparam S_COMP  = 2'd3;

    reg [1:0] state;
    reg [7:0] cmd_op;
    reg [3:0] cdt;
    reg [3:0] cact;
    reg [3:0] cnorm;
    reg [31:0] cimm;
    reg [5:0] cdst;
    reg [5:0] csrc1;
    reg [5:0] csrc2;
    reg [31:0] cea;
    reg [31:0] caux;
    reg [63:0] cmeas;

    assign ready = (state == S_IDLE);
    assign cmd_ready = (state == S_IDLE) && !resp_valid;

    // Almacenamiento de tensores (8 x 4096) y acumuladores (4 x 4096).
    integer tre [0:32767];
    integer tim [0:32767];
    integer acc [0:16383];
    integer w_re [0:4095];
    integer w_im [0:4095];
    integer sa [0:63];
    integer sb [0:63];
    integer dp [0:4224];
    integer ttag [0:7];
    integer tmaxv [0:7];
    integer tsumsq [0:7];
    real fr [0:4095];
    real fi [0:4095];

    // Puertos de escritura
    reg [21:0] st_addr;
    reg [63:0] st_word;
    reg [15:0] st_cnt;
    reg [15:0] st_words;
    integer st_tidx;
    integer st_dtype;
    assign mem_we_sys = (state == S_STORE);
    assign mem_waddr_sys = st_addr;
    assign mem_wdata_sys = st_word;

    // Lectura
    reg [21:0] ld_addr;
    reg [15:0] ld_cnt;
    reg [15:0] ld_words;
    integer ld_accmax;
    integer ld_accsq;
    integer load_error;

    // Variables de trabajo (secuencial, un solo always)
    integer i, j, k, l, m, n, row, col, base, len, half, idx, idx0, idx1;
    integer val, val2, bx, by, nb, eidx, widx, bitrev, tmpi;
    integer sum, sum2, mx, thr, tgt, di, si, bi;
    integer theta_i, norm_v, mval;
    reg [63:0] wtmp;
    reg [7:0] byte0, byte1;
    real ra, rb, rc, rs, rsum, rinv, rx, ry, ur, ui, vr, vi, wr, wi, ang, tpr, tpi;

    function integer round_int;
        input real x;
        begin
            if (x >= 0.0) round_int = $rtoi(x + 0.5);
            else round_int = $rtoi(x - 0.5);
        end
    endfunction

    function integer fp8_dec_int;
        input [7:0] b;
        integer e, mm, ev;
        begin
            e = b[6:3];
            mm = b[2:0];
            if (e == 0) ev = 0;
            else if (e == 15 && mm == 7) ev = 0;
            else if (e < 7) ev = 0;
            else ev = ((8 + mm) << (e - 7)) >> 3;
            if (b[7]) fp8_dec_int = -ev; else fp8_dec_int = ev;
        end
    endfunction

    function [7:0] fp8_enc_int;
        input integer x;
        integer ax, ee, aa, nv, mv;
        reg sgn;
        begin
            if (x == 0) fp8_enc_int = 8'h00;
            else begin
                sgn = (x < 0);
                ax = sgn ? -x : x;
                if (ax >= 448) fp8_enc_int = 8'h7e | (sgn ? 8'h80 : 8'h00);
                else begin
                    aa = ax << 10;
                    ee = 1;
                    while (ee < 15 && aa >= (16 << ee)) ee = ee + 1;
                    nv = aa >> ee;
                    mv = nv - 8;
                    if (mv < 0) mv = 0;
                    if (mv > 7) mv = 7;
                    fp8_enc_int = {sgn, ee[3:0], mv[2:0]};
                end
            end
        end
    endfunction

    function integer abs_i;
        input integer x;
        begin
            abs_i = (x < 0) ? -x : x;
        end
    endfunction

    function [63:0] make_store_word;
        input integer widx;
        input integer sdtype;
        input integer st;
        integer b, c, ii, jj, vv0, vv1;
        reg [7:0] by0, by1;
        reg [63:0] ww;
        begin
            ww = 64'h0;
            case (sdtype)
                3: begin // I4: 16 nibbles
                    for (b = 0; b < 8; b = b + 1) begin
                        ii = widx * 16 + 2 * b;
                        jj = widx * 16 + 2 * b + 1;
                        vv0 = tre[st*4096 + ii];
                        vv1 = tre[st*4096 + jj];
                        if (vv0 < -8) vv0 = -8; if (vv0 > 7) vv0 = 7;
                        if (vv1 < -8) vv1 = -8; if (vv1 > 7) vv1 = 7;
                        by0 = {vv1[3:0], vv0[3:0]};
                        ww[8*b +: 8] = by0;
                    end
                end
                2: begin // I8
                    for (b = 0; b < 8; b = b + 1) begin
                        ii = widx * 8 + b;
                        vv0 = tre[st*4096 + ii];
                        if (vv0 < -128) vv0 = -128; if (vv0 > 127) vv0 = 127;
                        ww[8*b +: 8] = vv0[7:0];
                    end
                end
                1: begin // FP8
                    for (b = 0; b < 8; b = b + 1) begin
                        ii = widx * 8 + b;
                        ww[8*b +: 8] = fp8_enc_int(tre[st*4096 + ii]);
                    end
                end
                5, 6: begin // CI8 / CFP16: 4 complejos por palabra
                    for (b = 0; b < 4; b = b + 1) begin
                        ii = widx * 4 + b;
                        if (sdtype == 5) begin
                            vv0 = tre[st*4096 + ii]; vv1 = tim[st*4096 + ii];
                            if (vv0 < -128) vv0 = -128; if (vv0 > 127) vv0 = 127;
                            if (vv1 < -128) vv1 = -128; if (vv1 > 127) vv1 = 127;
                            ww[16*b +: 8] = vv0[7:0];
                            ww[16*b+8 +: 8] = vv1[7:0];
                        end else begin
                            ww[16*b +: 8] = fp8_enc_int(tre[st*4096 + ii]);
                            ww[16*b+8 +: 8] = fp8_enc_int(tim[st*4096 + ii]);
                        end
                    end
                end
                4: begin // T2: 16 códigos por palabra
                    for (b = 0; b < 16; b = b + 1) begin
                        ii = widx * 16 + b;
                        vv0 = tre[st*4096 + ii];
                        if (vv0 > 0) by0 = 8'h01;
                        else if (vv0 < 0) by0 = 8'h03;
                        else by0 = 8'h00;
                        ww[2*b +: 2] = by0[1:0];
                    end
                end
                default: ww = 64'h0;
            endcase
            make_store_word = ww;
        end
    endfunction

    function integer words_for_dt;
        input [3:0] d;
        begin
            case (d)
                3: words_for_dt = 256;
                4: words_for_dt = 128;
                1, 2: words_for_dt = 512;
                5, 6: words_for_dt = 1024;
                default: words_for_dt = 0;
            endcase
        end
    endfunction

    assign dbg_vals[64*0 +: 64] = tre[0*4096 + 0];
    assign dbg_vals[64*1 +: 64] = tre[1*4096 + 0];
    assign dbg_vals[64*2 +: 64] = tre[2*4096 + 0];
    assign dbg_vals[64*3 +: 64] = tre[3*4096 + 0];
    assign dbg_vals[64*4 +: 64] = tre[4*4096 + 0];
    assign dbg_vals[64*5 +: 64] = tre[5*4096 + 0];
    assign dbg_vals[64*6 +: 64] = tre[6*4096 + 0];
    assign dbg_vals[64*7 +: 64] = tre[7*4096 + 0];
    assign dbg_vals[64*8 +: 64] = tre[0*4096 + 1];
    assign dbg_vals[64*9 +: 64] = tre[1*4096 + 1];
    assign dbg_vals[64*10 +: 64] = tre[2*4096 + 1];
    assign dbg_vals[64*11 +: 64] = tre[3*4096 + 1];
    assign dbg_vals[64*12 +: 64] = tre[4*4096 + 1];
    assign dbg_vals[64*13 +: 64] = tre[5*4096 + 1];
    assign dbg_vals[64*14 +: 64] = tre[6*4096 + 1];
    assign dbg_vals[64*15 +: 64] = tre[7*4096 + 1];
    assign dbg_vals[64*16 +: 64] = acc[0];
    assign dbg_vals[64*17 +: 64] = tre[1*4096 + 4095];

    assign tmax_flat[31:0]   = tmaxv[0];
    assign tmax_flat[63:32]  = tmaxv[1];
    assign tmax_flat[95:64]  = tmaxv[2];
    assign tmax_flat[127:96] = tmaxv[3];
    assign tmax_flat[159:128]= tmaxv[4];
    assign tmax_flat[191:160]= tmaxv[5];
    assign tmax_flat[223:192]= tmaxv[6];
    assign tmax_flat[255:224]= tmaxv[7];
    assign ttag_flat[3:0]   = ttag[0][3:0];
    assign ttag_flat[7:4]   = ttag[1][3:0];
    assign ttag_flat[11:8]  = ttag[2][3:0];
    assign ttag_flat[15:12] = ttag[3][3:0];
    assign ttag_flat[19:16] = ttag[4][3:0];
    assign ttag_flat[23:20] = ttag[5][3:0];
    assign ttag_flat[27:24] = ttag[6][3:0];
    assign ttag_flat[31:28] = ttag[7][3:0];

    always @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
            state <= S_IDLE;
            resp_valid <= 1'b0;
            resp_bus <= 1024'h0;
            mem_raddr_b <= 22'h0;
            st_addr <= 22'h0; st_word <= 64'h0; st_cnt <= 0; st_words <= 0;
            ld_addr <= 22'h0; ld_cnt <= 0; ld_words <= 0;
            for (i = 0; i < 8; i = i + 1) begin
                ttag[i] = 0; tmaxv[i] = 0; tsumsq[i] = 0;
            end
            for (i = 0; i < 32768; i = i + 1) begin tre[i] = 0; tim[i] = 0; end
            for (i = 0; i < 16384; i = i + 1) acc[i] = 0;
        end else begin
            if (resp_valid && resp_ready) resp_valid <= 1'b0;

            if (state == S_IDLE) begin
                if (cmd_valid && cmd_ready) begin
                    cmd_op <= cmd_bus[7:0];
                    cdt    <= cmd_bus[15:8];
                    cact   <= cmd_bus[23:16];
                    cnorm  <= cmd_bus[31:24];
                    cimm   <= cmd_bus[63:32];
                    cdst   <= cmd_bus[69:64];
                    csrc1  <= cmd_bus[75:70];
                    csrc2  <= cmd_bus[81:76];
                    cea    <= cmd_bus[127:96];
                    caux   <= cmd_bus[159:128];
                    cmeas  <= cmd_bus[255:192];
                    di <= cmd_bus[69:64] & 7;
                    si <= cmd_bus[75:70] & 7;
                    bi <= cmd_bus[81:76] & 7;
                    resp_bus[1023:0] <= 1024'h0;
                    case (cmd_bus[7:0])
                        SYSOP_TLOAD: begin
                            ld_addr <= cmd_bus[127:96];
                            mem_raddr_b <= cmd_bus[127:96];
                            ld_cnt <= 0;
                            ld_words <= words_for_dt(cmd_bus[15:8]);
                            ld_accmax = 0; ld_accsq = 0; load_error = 0;
                            state <= S_LOAD;
                        end
                        SYSOP_TSTORE: begin
                            st_tidx = cmd_bus[75:70] & 7;
                            st_dtype = cmd_bus[15:8];
                            st_addr <= cmd_bus[127:96];
                            if (ttag[cmd_bus[75:70] & 7] != cmd_bus[15:8]) begin
                                resp_bus[7:0] <= TRAP_ILLEGAL_DATA;
                                resp_valid <= 1'b1;
                            end else begin
                                st_words <= words_for_dt(cmd_bus[15:8]);
                                st_cnt <= 0;
                                st_word <= make_store_word(0, cmd_bus[15:8], cmd_bus[75:70] & 7);
                                state <= S_STORE;
                            end
                        end
                        default: begin
                            state <= S_COMP;
                        end
                    endcase
                end
            end else if (state == S_LOAD) begin
                // Procesar la palabra actual de SRAM según dtype
                case (cdt)
                    3: begin // I4: 16 nibbles
                        for (j = 0; j < 8; j = j + 1) begin
                            bx = ld_cnt * 8 + j;
                            row = bx / 32;
                            nb = bx % 32;
                            byte0 = mem_rdata_b[8*j +: 8];
                            // nibble bajo -> col 2*nb
                            val = byte0[3:0];
                            if (val >= 8) val = val - 16;
                            idx = row * 64 + 2 * nb;
                            tre[di*4096 + idx] = val;
                            tim[di*4096 + idx] = 0;
                            val2 = abs_i(val);
                            if (val2 > ld_accmax) ld_accmax = val2;
                            ld_accsq = ld_accsq + val * val;
                            // nibble alto -> col 2*nb+1
                            val = byte0[7:4];
                            if (val >= 8) val = val - 16;
                            idx = row * 64 + 2 * nb + 1;
                            tre[di*4096 + idx] = val;
                            tim[di*4096 + idx] = 0;
                            val2 = abs_i(val);
                            if (val2 > ld_accmax) ld_accmax = val2;
                            ld_accsq = ld_accsq + val * val;
                        end
                    end
                    1: begin // FP8
                        for (j = 0; j < 8; j = j + 1) begin
                            idx = ld_cnt * 8 + j;
                            val = fp8_dec_int(mem_rdata_b[8*j +: 8]);
                            tre[di*4096 + idx] = val; tim[di*4096 + idx] = 0;
                            val2 = abs_i(val);
                            if (val2 > ld_accmax) ld_accmax = val2;
                            ld_accsq = ld_accsq + val * val;
                        end
                    end
                    2: begin // I8
                        for (j = 0; j < 8; j = j + 1) begin
                            idx = ld_cnt * 8 + j;
                            val = mem_rdata_b[8*j +: 8];
                            if (val >= 128) val = val - 256;
                            tre[di*4096 + idx] = val; tim[di*4096 + idx] = 0;
                            val2 = abs_i(val);
                            if (val2 > ld_accmax) ld_accmax = val2;
                            ld_accsq = ld_accsq + val * val;
                        end
                    end
                    5, 6: begin // CI8 / CFP16: 4 complejos/palabra
                        for (j = 0; j < 4; j = j + 1) begin
                            idx = ld_cnt * 4 + j;
                            if (cdt == 5) begin
                                val = mem_rdata_b[16*j +: 8];
                                if (val >= 128) val = val - 256;
                                val2 = mem_rdata_b[16*j+8 +: 8];
                                if (val2 >= 128) val2 = val2 - 256;
                            end else begin
                                val = fp8_dec_int(mem_rdata_b[16*j +: 8]);
                                val2 = fp8_dec_int(mem_rdata_b[16*j+8 +: 8]);
                            end
                            tre[di*4096 + idx] = val;
                            tim[di*4096 + idx] = val2;
                            tmpi = abs_i(val); if (tmpi > ld_accmax) ld_accmax = tmpi;
                            ld_accsq = ld_accsq + val*val + val2*val2;
                        end
                    end
                    4: begin // T2: 32 códigos/palabra
                        for (j = 0; j < 32; j = j + 1) begin
                            idx = ld_cnt * 32 + j;
                            nb = (mem_rdata_b >> (2*j)) & 3;
                            if (nb == 1) val = 1;
                            else if (nb == 3) val = -1;
                            else if (nb == 0) val = 0;
                            else begin val = 0; load_error = 1; end
                            tre[di*4096 + idx] = val; tim[di*4096 + idx] = 0;
                            tmpi = abs_i(val); if (tmpi > ld_accmax) ld_accmax = tmpi;
                            ld_accsq = ld_accsq + val*val;
                        end
                    end
                    default: load_error = 1;
                endcase
                if (ld_cnt + 1 >= ld_words) begin
                    ttag[di] = cdt;
                    tmaxv[di] = ld_accmax;
                    tsumsq[di] = ld_accsq;
                    if (load_error) resp_bus[7:0] <= TRAP_ILLEGAL_DATA;
                    else resp_bus[7:0] <= 8'd0;
                    resp_valid <= 1'b1;
                    state <= S_IDLE;
                end else begin
                    ld_cnt <= ld_cnt + 1;
                    ld_addr <= ld_addr + 22'd8;
                    mem_raddr_b <= ld_addr + 22'd8;
                end
            end else if (state == S_STORE) begin
                if (st_cnt + 1 >= st_words) begin
                    resp_bus[7:0] <= 8'd0;
                    resp_valid <= 1'b1;
                    state <= S_IDLE;
                end else begin
                    st_cnt <= st_cnt + 1;
                    st_addr <= st_addr + 22'd8;
                    st_word <= make_store_word(st_cnt + 1, st_dtype, st_tidx);
                end
            end else if (state == S_COMP) begin
                resp_bus[7:0] <= 8'd0;
                case (cmd_op)
                    SYSOP_WRITMEAS: begin
                        for (i = 0; i < 4096; i = i + 1) begin
                            tre[di*4096+i] = 0; tim[di*4096+i] = 0;
                        end
                        mx = 0; sum = 0;
                        for (i = 0; i < 8; i = i + 1) begin
                            val = cmeas[8*i +: 8];
                            tre[di*4096+i] = val;
                            if (abs_i(val) > mx) mx = abs_i(val);
                            sum = sum + val*val;
                        end
                        ttag[di] = DT_I4; tmaxv[di] = mx; tsumsq[di] = sum;
                    end
                    SYSOP_MATHCORDIC: begin
                        theta_i = $signed(caux);
                        ra = theta_i / 1000.0;
                        if (cact == 4'd1) begin
                            // hiperbólico: cosh/sinh
                            for (i = 0; i < 4096; i = i + 1) begin
                                tre[di*4096+i] = 0; tim[di*4096+i] = 0;
                            end
                            rx = $exp(ra); ry = $exp(-ra);
                            tre[di*4096+0] = round_int((rx+ry)/2.0);
                            tre[di*4096+1] = round_int((rx-ry)/2.0);
                            tmaxv[di] = abs_i(tre[di*4096+0]);
                            tsumsq[di] = tre[di*4096+0]*tre[di*4096+0] + tre[di*4096+1]*tre[di*4096+1];
                        end else begin
                            rc = $cos(ra); rs = $sin(ra);
                            mx = 0; sum = 0;
                            for (i = 0; i < 4096; i = i + 1) begin
                                rx = tre[si*4096+i]; ry = tim[si*4096+i];
                                val = round_int(rx*rc - ry*rs);
                                val2 = round_int(rx*rs + ry*rc);
                                tre[di*4096+i] = val; tim[di*4096+i] = val2;
                                tmpi = abs_i(val); if (tmpi > mx) mx = tmpi;
                                sum = sum + val*val + val2*val2;
                            end
                            tmaxv[di] = mx; tsumsq[di] = sum;
                        end
                        ttag[di] = cdt;
                    end
                    SYSOP_MATHFFT: begin
                        for (i = 0; i < 4096; i = i + 1) begin
                            fr[i] = tre[si*4096+i];
                            fi[i] = tim[si*4096+i];
                        end
                        // FFT 1D filas
                        for (row = 0; row < 64; row = row + 1) begin
                            j = 0;
                            for (i = 1; i < 64; i = i + 1) begin
                                bitrev = 32;
                                while ((j & bitrev) != 0) begin j = j ^ bitrev; bitrev = bitrev >> 1; end
                                j = j ^ bitrev;
                                if (i < j) begin
                                    idx0 = row*64 + i; idx1 = row*64 + j;
                                    rx = fr[idx0]; fr[idx0] = fr[idx1]; fr[idx1] = rx;
                                    rx = fi[idx0]; fi[idx0] = fi[idx1]; fi[idx1] = rx;
                                end
                            end
                            len = 2;
                            while (len <= 64) begin
                                ang = -6.283185307179586 / len;
                                wr = $cos(ang); wi = $sin(ang);
                                half = len / 2;
                                base = 0;
                                while (base < 64) begin
                                    rx = 1.0; ry = 0.0;
                                    for (k = 0; k < half; k = k + 1) begin
                                        idx0 = row*64 + base + k;
                                        idx1 = idx0 + half;
                                        ur = fr[idx0]; ui = fi[idx0];
                                        vr = fr[idx1]*rx - fi[idx1]*ry;
                                        vi = fr[idx1]*ry + fi[idx1]*rx;
                                        fr[idx0] = ur + vr; fi[idx0] = ui + vi;
                                        fr[idx1] = ur - vr; fi[idx1] = ui - vi;
                                        tpr = rx*wr - ry*wi;
                                        tpi = rx*wi + ry*wr;
                                        rx = tpr; ry = tpi;
                                    end
                                    base = base + len;
                                end
                                len = len * 2;
                            end
                        end
                        // FFT 1D columnas (se usa la misma rutina)
                        for (col = 0; col < 64; col = col + 1) begin
                            j = 0;
                            for (i = 1; i < 64; i = i + 1) begin
                                bitrev = 32;
                                while ((j & bitrev) != 0) begin j = j ^ bitrev; bitrev = bitrev >> 1; end
                                j = j ^ bitrev;
                                if (i < j) begin
                                    idx0 = i*64 + col; idx1 = j*64 + col;
                                    rx = fr[idx0]; fr[idx0] = fr[idx1]; fr[idx1] = rx;
                                    rx = fi[idx0]; fi[idx0] = fi[idx1]; fi[idx1] = rx;
                                end
                            end
                            len = 2;
                            while (len <= 64) begin
                                ang = -6.283185307179586 / len;
                                wr = $cos(ang); wi = $sin(ang);
                                half = len / 2;
                                base = 0;
                                while (base < 64) begin
                                    rx = 1.0; ry = 0.0;
                                    for (k = 0; k < half; k = k + 1) begin
                                        idx0 = (base + k)*64 + col;
                                        idx1 = (base + k + half)*64 + col;
                                        ur = fr[idx0]; ui = fi[idx0];
                                        vr = fr[idx1]*rx - fi[idx1]*ry;
                                        vi = fr[idx1]*ry + fi[idx1]*rx;
                                        fr[idx0] = ur + vr; fi[idx0] = ui + vi;
                                        fr[idx1] = ur - vr; fi[idx1] = ui - vi;
                                        tpr = rx*wr - ry*wi;
                                        tpi = rx*wi + ry*wr;
                                        rx = tpr; ry = tpi;
                                    end
                                    base = base + len;
                                end
                                len = len * 2;
                            end
                        end
                        mx = 0; sum = 0;
                        for (i = 0; i < 4096; i = i + 1) begin
                            val = round_int(fr[i]); val2 = round_int(fi[i]);
                            tre[di*4096+i] = val; tim[di*4096+i] = val2;
                            tmpi = abs_i(val); if (tmpi > mx) mx = tmpi;
                            sum = sum + val*val + val2*val2;
                        end
                        ttag[di] = cdt; tmaxv[di] = mx; tsumsq[di] = sum;
                    end
                    SYSOP_GEOPYTH: begin
                        if (cact == 0) begin
                            rs = $sqrt(tsumsq[si] * 1.0);
                        end else begin
                            sum = 0;
                            for (i = 0; i < 4096; i = i + 1) begin
                                val = tre[si*4096+i] - tre[bi*4096+i];
                                val2 = tim[si*4096+i] - tim[bi*4096+i];
                                sum = sum + val*val + val2*val2;
                            end
                            rs = $sqrt(sum * 1.0);
                            if (cact == 2) begin
                                rx = 1.0 + (rs*rs)/2.0;
                                rs = $ln(rx + $sqrt(rx*rx - 1.0));
                            end
                        end
                        for (i = 0; i < 4096; i = i + 1) begin
                            tre[di*4096+i] = 0; tim[di*4096+i] = 0;
                        end
                        val = round_int(rs);
                        tre[di*4096+0] = val;
                        ttag[di] = DT_FP8; tmaxv[di] = abs_i(val); tsumsq[di] = val*val;
                    end
                    SYSOP_GEOQUAD: begin
                        sum = 0;
                        for (i = 0; i < 64; i = i + 1) begin
                            val = tre[si*4096+i];
                            if (val != 0) begin
                                sum2 = 0;
                                for (j = 0; j < 64; j = j + 1) begin
                                    sum2 = sum2 + tre[bi*4096 + i*64 + j] * tre[si*4096+j];
                                end
                                sum = sum + val * sum2;
                            end
                        end
                        for (i = 0; i < 4096; i = i + 1) begin
                            acc[(cdst & 3)*4096 + i] = 0;
                        end
                        acc[(cdst & 3)*4096 + 0] = sum;
                    end
                    SYSOP_BIOALIGN: begin
                        for (i = 0; i < 64; i = i + 1) begin
                            sa[i] = tre[si*4096+i];
                            sb[i] = tre[bi*4096+i];
                        end
                        for (i = 0; i < 4225; i = i + 1) dp[i] = 0;
                        mx = 0; sum = 0;
                        for (i = 1; i <= 64; i = i + 1) begin
                            for (j = 1; j <= 64; j = j + 1) begin
                                if (sa[i-1] == sb[j-1]) k = 2; else k = -1;
                                val = dp[(i-1)*65 + (j-1)] + k;
                                if (dp[(i-1)*65 + j] - 2 > val) val = dp[(i-1)*65 + j] - 2;
                                if (dp[i*65 + (j-1)] - 2 > val) val = dp[i*65 + (j-1)] - 2;
                                if (val < 0) val = 0;
                                dp[i*65 + j] = val;
                                tre[di*4096 + (i-1)*64 + (j-1)] = val;
                                tim[di*4096 + (i-1)*64 + (j-1)] = 0;
                                if (val > mx) mx = val;
                                sum = sum + val*val;
                            end
                        end
                        ttag[di] = cdt; tmaxv[di] = mx; tsumsq[di] = sum;
                    end
                    SYSOP_SYSFUSED, SYSOP_SYSMMUL: begin
                        // Matmul 64x64 con epílogo ReLU/RMSNorm y cuantización
                        for (i = 0; i < 4096; i = i + 1) begin
                            w_re[i] = 0; w_im[i] = 0;
                        end
                        for (i = 0; i < 64; i = i + 1) begin
                            for (j = 0; j < 64; j = j + 1) begin
                                sum = 0; sum2 = 0;
                                for (k = 0; k < 64; k = k + 1) begin
                                    sum = sum + tre[si*4096 + i*64 + k] * tre[bi*4096 + k*64 + j];
                                end
                                w_re[i*64+j] = sum;
                                w_im[i*64+j] = 0;
                            end
                        end
                        if (cmd_op == SYSOP_SYSFUSED) begin
                            if (cact == 1) begin
                                for (i = 0; i < 4096; i = i + 1) if (w_re[i] < 0) w_re[i] = 0;
                            end
                            if (cnorm == 1) begin
                                for (row = 0; row < 64; row = row + 1) begin
                                    rsum = 0.0;
                                    for (j = 0; j < 64; j = j + 1) begin
                                        rx = w_re[row*64+j]; rsum = rsum + rx*rx;
                                    end
                                    rinv = 1.0 / $sqrt(rsum/64.0 + 1.0/4096.0);
                                    for (j = 0; j < 64; j = j + 1) begin
                                        rx = w_re[row*64+j] * rinv;
                                        mval = round_int(rx);
                                        w_re[row*64+j] = mval;
                                    end
                                end
                            end
                            if (cdt == DT_I4) begin
                                for (i = 0; i < 4096; i = i + 1) begin
                                    if (w_re[i] < -8) w_re[i] = -8;
                                    if (w_re[i] > 7) w_re[i] = 7;
                                end
                            end
                            if (cfg_anomaly && cdt == DT_I4) w_re[0] = 7;
                        end
                        mx = 0; sum = 0;
                        for (i = 0; i < 4096; i = i + 1) begin
                            tre[di*4096+i] = w_re[i];
                            tim[di*4096+i] = 0;
                            tmpi = abs_i(w_re[i]); if (tmpi > mx) mx = tmpi;
                            sum = sum + w_re[i]*w_re[i];
                        end
                        ttag[di] = cdt; tmaxv[di] = mx; tsumsq[di] = sum;
                    end
                    default: resp_bus[7:0] <= TRAP_ILLEGAL_INSTRUCTION;
                endcase
                resp_valid <= 1'b1;
                state <= S_IDLE;
            end
        end
    end
`endif
endmodule

// =============================================================================
// Hölle-ISA v1.0 (Hito 3) — Brick NoC Ring bidireccional 4 carriles x 256b
// =============================================================================
// Anillo registrado de 1024 bits por latido. Cada transacción ocupa un
// carril con origen/destino; sin bloqueos entre C0..C3 y C_QPU.

module brick_noc_ring(
    input  wire          clk,
    input  wire          rst_n,
    input  wire          valid,
    output wire          ready,
    input  wire [1023:0] bus_1024b,
    // Interfaz de transacción desde el CPU
    input  wire          tx_valid,
    input  wire [2:0]    tx_src,
    input  wire [2:0]    tx_dst,
    input  wire [21:0]   tx_addr,
    output wire          tx_accept,
    input  wire          sync_valid,
    output reg           sync_done,
    // Observabilidad
    output reg  [31:0]   tx_count,
    output reg  [2:0]    last_dst,
    output reg  [4:0]    in_flight,
    output wire [1023:0] bus_ring
);
    // Cuatro carriles × 256 bits = 1024 bits, registrados en anillo.
    reg [255:0] lane [0:3];
    reg [2:0]   lane_dst [0:3];
    reg [2:0]   lane_src [0:3];
    reg [21:0]  lane_addr [0:3];
    reg [2:0]   rr;
    integer k;
    assign ready = 1'b1;
    assign tx_accept = tx_valid && (in_flight < 5'd16);
    assign bus_ring = {lane[3], lane[2], lane[1], lane[0]};

    always @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
            tx_count <= 0; last_dst <= 0; in_flight <= 0; rr <= 0; sync_done <= 0;
            for (k = 0; k < 4; k = k + 1) begin
                lane[k] <= 256'h0; lane_dst[k] <= 0; lane_src[k] <= 0; lane_addr[k] <= 0;
            end
        end else begin
            sync_done <= 1'b0;
            if (sync_valid) begin
                if (in_flight == 0) begin
                    sync_done <= 1'b1;
                end else begin
                    in_flight <= in_flight - 1'b1;
                end
            end
            if (tx_accept) begin
                // Inyección en el carril rotatorio; los 256 bits codifican
                // cabecera y dirección del frame (el payload reside en SRAM).
                lane[rr] <= {196'h0, 32'h484F4C4C, tx_src, tx_dst, tx_addr};
                lane_dst[rr] <= tx_dst;
                lane_src[rr] <= tx_src;
                lane_addr[rr] <= tx_addr;
                rr <= rr + 1'b1;
                tx_count <= tx_count + 1'b1;
                last_dst <= tx_dst;
                in_flight <= in_flight + 1'b1;
            end
        end
    end
endmodule

// =============================================================================
// Hölle-ISA v1.0 (Hito 3) — Brick puente QPU (Rubidio/Fotónica/Criogénica)
// =============================================================================
// Se autoconfigura desde la topología y el perfil (.qprf): presupuesto de
// coherencia, latencias y descomposición nativa. Traduce qpu.topo/gate/meas
// y devuelve mediciones al tensor del clúster. Vigila la coherencia y
// dispara TRAP_COHERENCE_EXCEEDED.

(* blackbox *)
module brick_qpu_bridge(
    input  wire          clk,
    input  wire          rst_n,
    input  wire          valid,
    output wire          ready,
    input  wire [1023:0] bus_1024b,
    input  wire          cmd_valid,
    output wire          cmd_ready,
    input  wire [1023:0] cmd_bus,
    output reg           resp_valid,
    input  wire          resp_ready,
    output reg  [1023:0] resp_bus,
    input  wire          cpu_tick_valid,
    input  wire [31:0]   cpu_tick_cycles,
    input  wire [31:0]   cfg_coherence_ns,
    input  wire [31:0]   cfg_gate_ns,
    input  wire [31:0]   cfg_readout_ns,
    input  wire [31:0]   cfg_topo_ns,
    input  wire [1:0]    cfg_substrate,
    input  wire [3:0]    cfg_max_qubits,
    input  wire          cfg_qpu_enabled,
    input  wire          cfg_fixed_lattice,
    output reg  [31:0]   dbg_elapsed_ns,
    output reg  [63:0]   dbg_total_ns,
    output reg  [31:0]   dbg_gates,
    output reg  [31:0]   dbg_meas,
    output reg  [31:0]   dbg_syndrome,
    output reg  [31:0]   dbg_native_ops,
    output reg           dbg_alive
);
`ifndef SYNTHESIS
    localparam Q_IDLE = 2'd0, Q_GATE = 2'd1, Q_MEAS = 2'd2;
    reg [1:0] state;
    reg [31:0] rng;
    reg [31:0] topo_cfg;
    real sr [0:255];
    real si [0:255];
    real r0, r1, r2, r3, rp, rq, p1, norm, inv, ang, s, c;
    integer i, j, q, nq, cnt, outcome, maskv, lat, nact, nnat;
    integer cycles_r;
    integer syn_acc;
    reg [31:0] syn_out;
    reg [7:0] trap_r;
    reg [63:0] vals_pack;
    reg [31:0] q0, q1;
    reg [31:0] auxv, imms;
    reg [3:0] actv;
    reg [31:0] tmp32;

    assign ready = (state == Q_IDLE);
    assign cmd_ready = (state == Q_IDLE) && !resp_valid;

    function integer native_count;
        input [1:0] subst;
        input [3:0] act;
        begin
            if (subst == 2'd1) begin // Rubidio
                if (act == 4) native_count = 3;
                else if (act == 5 || act == 6) native_count = 1;
                else if (act == 7) native_count = 3;
                else if (act == 8) native_count = 4;
                else if (act == 9) native_count = 1;
                else if (act == 10) native_count = 1;
                else native_count = 0;
            end else if (subst == 2'd2) begin // Fotónica
                if (act == 4 || act == 5) native_count = 3;
                else if (act == 6) native_count = 1;
                else if (act == 7) native_count = 1;
                else if (act == 8) native_count = 3;
                else if (act == 9) native_count = 1;
                else if (act == 10) native_count = 1;
                else native_count = 0;
            end else if (subst == 2'd3) begin // Criogénica
                if (act >= 4 && act <= 10) native_count = 1; else native_count = 0;
            end else native_count = 0;
        end
    endfunction

    task done_cmd;
        input [7:0] tr;
        input integer cyc;
        begin
            trap_r = tr;
            cycles_r = cyc;
            resp_bus = 1024'h0;
            resp_bus[7:0] = tr;
            resp_bus[39:8] = cyc[31:0];
            resp_bus[103:40] = vals_pack;
            resp_bus[135:104] = syn_out;
            resp_valid <= 1'b1;
        end
    endtask

    task normalize_all;
        begin
            norm = 0.0;
            for (i = 0; i < 256; i = i + 1)
                norm = norm + sr[i]*sr[i] + si[i]*si[i];
            if (norm > 0.0) begin
                inv = 1.0 / $sqrt(norm);
                for (i = 0; i < 256; i = i + 1) begin
                    sr[i] = sr[i] * inv;
                    si[i] = si[i] * inv;
                end
            end
        end
    endtask

    task apply_u2;
        input integer qb;
        input real u00r, u00i, u01r, u01i, u10r, u10i, u11r, u11i;
        integer ii, i0, i1, bitb;
        real ar, ai, br, bi;
        begin
            bitb = 1 << qb;
            for (ii = 0; ii < 256; ii = ii + 1) begin
                if ((ii & bitb) == 0) begin
                    i0 = ii; i1 = ii | bitb;
                    ar = sr[i0]; ai = si[i0]; br = sr[i1]; bi = si[i1];
                    sr[i0] = u00r*ar - u00i*ai + u01r*br - u01i*bi;
                    si[i0] = u00r*ai + u00i*ar + u01r*bi + u01i*br;
                    sr[i1] = u10r*ar - u10i*ai + u11r*br - u11i*bi;
                    si[i1] = u10r*ai + u10i*ar + u11r*bi + u11i*br;
                end
            end
        end
    endtask

    task apply_gate_rtl;
        input [3:0] act;
        input real theta;
        input integer qq0, qq1;
        integer ii, jj, cbit, tbit, mbits;
        real p0r, p0i, p1r, p1i, tr, ti;
        begin
            case (act)
                4: begin // RX
                    s = $sin(theta * 0.5); c = $cos(theta * 0.5);
                    apply_u2(qq0, c, 0.0, 0.0, -s, 0.0, -s, c, 0.0);
                end
                5: begin // RY
                    s = $sin(theta * 0.5); c = $cos(theta * 0.5);
                    apply_u2(qq0, c, 0.0, -s, 0.0, s, 0.0, c, 0.0);
                end
                6: begin // RZ
                    p0r = $cos(-theta * 0.5); p0i = $sin(-theta * 0.5);
                    p1r = $cos(theta * 0.5);  p1i = $sin(theta * 0.5);
                    cbit = 1 << qq0;
                    for (ii = 0; ii < 256; ii = ii + 1) begin
                        if ((ii & cbit) == 0) begin
                            tr = sr[ii]*p0r - si[ii]*p0i;
                            ti = sr[ii]*p0i + si[ii]*p0r;
                        end else begin
                            tr = sr[ii]*p1r - si[ii]*p1i;
                            ti = sr[ii]*p1i + si[ii]*p1r;
                        end
                        sr[ii] = tr; si[ii] = ti;
                    end
                end
                7: begin // H
                    s = 0.7071067811865476;
                    apply_u2(qq0, s, 0.0, s, 0.0, s, 0.0, -s, 0.0);
                end
                8: begin // CNOT
                    cbit = 1 << qq0; tbit = 1 << qq1;
                    if (qq0 != qq1) begin
                        for (ii = 0; ii < 256; ii = ii + 1) begin
                            if ((ii & cbit) != 0 && (ii & tbit) == 0) begin
                                jj = ii | tbit;
                                tr = sr[ii]; ti = si[ii];
                                sr[ii] = sr[jj]; si[ii] = si[jj];
                                sr[jj] = tr; si[jj] = ti;
                            end
                        end
                    end
                end
                9: begin // CZ
                    if (qq0 != qq1) begin
                        mbits = (1 << qq0) | (1 << qq1);
                        for (ii = 0; ii < 256; ii = ii + 1) begin
                            if ((ii & mbits) == mbits) begin
                                sr[ii] = -sr[ii]; si[ii] = -si[ii];
                            end
                        end
                    end
                end
                10: begin // PHASE controlada
                    if (qq0 != qq1) begin
                        mbits = (1 << qq0) | (1 << qq1);
                        c = $cos(theta); s = $sin(theta);
                        for (ii = 0; ii < 256; ii = ii + 1) begin
                            if ((ii & mbits) == mbits) begin
                                tr = sr[ii]*c - si[ii]*s;
                                ti = sr[ii]*s + si[ii]*c;
                                sr[ii] = tr; si[ii] = ti;
                            end
                        end
                    end
                end
                default: ;
            endcase
            normalize_all;
        end
    endtask

    always @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
            state <= Q_IDLE;
            resp_valid <= 1'b0;
            resp_bus <= 1024'h0;
            rng <= 32'h6D2B_79F5;
            topo_cfg <= 0;
            dbg_elapsed_ns <= 0; dbg_total_ns <= 0;
            dbg_gates <= 0; dbg_meas <= 0; dbg_syndrome <= 0;
            dbg_native_ops <= 0; dbg_alive <= 0;
            syn_out = 0;
            for (i = 0; i < 256; i = i + 1) begin sr[i] = 0.0; si[i] = 0.0; end
            sr[0] = 1.0;
        end else begin
            if (resp_valid && resp_ready) resp_valid <= 1'b0;
            if (cpu_tick_valid && dbg_alive) begin
                if ((dbg_elapsed_ns + cpu_tick_cycles) < dbg_elapsed_ns)
                    dbg_elapsed_ns <= 32'hffff_ffff;
                else
                    dbg_elapsed_ns <= dbg_elapsed_ns + cpu_tick_cycles;
            end
            if (state == Q_IDLE) begin
                if (cmd_valid && cmd_ready) begin
                    auxv = cmd_bus[159:128];
                    actv = cmd_bus[23:16];
                    imms = cmd_bus[63:32];
                    vals_pack = 64'h0;
                    cycles_r = 0;
                    trap_r = 8'd0;
                    if (cmd_bus[7:0] == OP_QPUTOPO) begin
                        if (!cfg_qpu_enabled) done_cmd(TRAP_ILLEGAL_STATE, 0);
                        else if (cfg_fixed_lattice && auxv != 0) done_cmd(TRAP_ILLEGAL_STATE, 0);
                        else if (auxv > 15) done_cmd(TRAP_ILLEGAL_DATA, 0);
                        else begin
                            for (i = 0; i < 256; i = i + 1) begin sr[i] = 0.0; si[i] = 0.0; end
                            sr[0] = 1.0;
                            dbg_alive <= 1'b1;
                            dbg_elapsed_ns <= cfg_topo_ns;
                            dbg_total_ns <= dbg_total_ns + cfg_topo_ns;
                            topo_cfg <= auxv;
                            dbg_syndrome <= 0; syn_out = 0;
                            done_cmd(8'd0, cfg_topo_ns);
                        end
                    end else if (cmd_bus[7:0] == OP_QBUGATE) begin
                        q0 = cmd_bus[69:64] & 7;
                        q1 = cmd_bus[75:70] & 7;
                        nnat = native_count(cfg_substrate, actv);
                        if (!cfg_qpu_enabled) done_cmd(TRAP_ILLEGAL_STATE, 0);
                        else if (!dbg_alive) done_cmd(TRAP_ILLEGAL_STATE, 0);
                        else if (q0 >= cfg_max_qubits || q1 >= cfg_max_qubits) done_cmd(TRAP_ILLEGAL_OPERAND, 0);
                        else if (nnat == 0) done_cmd(TRAP_ILLEGAL_OPERAND, 0);
                        else begin
                            lat = nnat * cfg_gate_ns;
                            ang = $signed(imms);
                            ang = ang / 1000.0;
                            apply_gate_rtl(actv, ang, q0, q1);
                            dbg_gates <= dbg_gates + 1;
                            dbg_native_ops <= dbg_native_ops + nnat;
                            dbg_elapsed_ns <= dbg_elapsed_ns + lat;
                            dbg_total_ns <= dbg_total_ns + lat;
                            done_cmd(8'd0, lat);
                        end
                    end else if (cmd_bus[7:0] == OP_QPUMEAS) begin
                        maskv = auxv;
                        if (!cfg_qpu_enabled) done_cmd(TRAP_ILLEGAL_STATE, 0);
                        else if (!dbg_alive) done_cmd(TRAP_ILLEGAL_STATE, 0);
                        else begin
                            nq = (cfg_max_qubits == 0) ? 8 : cfg_max_qubits;
                            if (nq > 8) nq = 8;
                            vals_pack = 64'h0;
                            syn_acc = 0;
                            for (q = 0; q < nq; q = q + 1) begin
                                if ((maskv & (1 << q)) != 0) begin
                                    p1 = 0.0;
                                    for (i = 0; i < 256; i = i + 1)
                                        if ((i & (1 << q)) != 0)
                                            p1 = p1 + sr[i]*sr[i] + si[i]*si[i];
                                    if (p1 > 1.0) p1 = 1.0;
                                    if (p1 < 0.0) p1 = 0.0;
                                    rng = rng * 32'd1664525 + 32'd1013904223;
                                    r0 = rng;
                                    r0 = r0 / 4294967296.0;
                                    outcome = (r0 < p1) ? 1 : 0;
                                    norm = 0.0;
                                    for (i = 0; i < 256; i = i + 1) begin
                                        if ((((i & (1 << q)) != 0) ? 1 : 0) != outcome) begin
                                            sr[i] = 0.0; si[i] = 0.0;
                                        end else begin
                                            norm = norm + sr[i]*sr[i] + si[i]*si[i];
                                        end
                                    end
                                    if (norm > 0.0) begin
                                        inv = 1.0 / $sqrt(norm);
                                        for (i = 0; i < 256; i = i + 1) begin
                                            sr[i] = sr[i] * inv; si[i] = si[i] * inv;
                                        end
                                    end
                                    vals_pack[8*q +: 8] = outcome[7:0];
                                    if (outcome != 0) syn_acc = syn_acc | (1 << q);
                                end
                            end
                            dbg_syndrome <= syn_acc; syn_out = syn_acc;
                            dbg_meas <= dbg_meas + 1;
                            dbg_elapsed_ns <= dbg_elapsed_ns + cfg_readout_ns;
                            dbg_total_ns <= dbg_total_ns + cfg_readout_ns;
                            done_cmd(8'd0, cfg_readout_ns);
                        end
                    end else if (cmd_bus[7:0] == OP_QPUYSNC) begin
                        if (!cfg_qpu_enabled) done_cmd(TRAP_ILLEGAL_STATE, 0);
                        else if (dbg_elapsed_ns > cfg_coherence_ns) done_cmd(TRAP_COHERENCE_EXCEEDED, 0);
                        else begin
                            dbg_alive <= 1'b0;
                            done_cmd(8'd0, 1);
                        end
                    end else done_cmd(TRAP_ILLEGAL_ENCODING, 0);
                end
            end
        end
    end
`endif
endmodule

// -----------------------------------------------------------------------------
// Chip cableado físicamente: conectores universales valid/ready/bus_1024b
// -----------------------------------------------------------------------------
module holle_assembled_chip #(
    parameter [63:0] EMBEDDED_BIOS_MASK = 64'h000000000000140f
)(
    input  wire          clk,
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
    output wire [511:0]  trace_sp
);
    wire [63:0]  bios_mask_eff = (cfg_bios_mask == 64'h0) ? EMBEDDED_BIOS_MASK : cfg_bios_mask;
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
    brick_decoder_c3 u_c3 (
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
    brick_decoder_c0 u_c0 (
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
    brick_systolic_math u_systolic (
        .clk(clk), .rst_n(rst_n), .valid(1'b1), .ready(sys_ready_unused), .bus_1024b(1024'h0),
        .cmd_valid(c3_sys_cmd_valid), .cmd_ready(c3_sys_cmd_ready), .cmd_bus(c3_sys_cmd_bus),
        .resp_valid(c3_sys_resp_valid), .resp_ready(c3_sys_resp_ready), .resp_bus(c3_sys_resp_bus),
        .mem_raddr_b(sys_mem_raddr_b), .mem_rdata_b(sram_rdata_b),
        .mem_we_sys(sys_mem_we), .mem_waddr_sys(sys_mem_waddr), .mem_wdata_sys(sys_mem_wdata),
        .cfg_anomaly(cfg_anomaly), .dbg_vals(sys_dbg_vals), .tmax_flat(sys_tmax), .ttag_flat(sys_ttags)
    );
    brick_noc_ring u_noc (
        .clk(clk), .rst_n(rst_n), .valid(1'b1), .ready(noc_ready_unused), .bus_1024b(1024'h0),
        .tx_valid(c3_noc_tx_valid), .tx_src(c3_noc_tx_src), .tx_dst(c3_noc_tx_dst),
        .tx_addr(c3_noc_tx_addr), .tx_accept(noc_tx_accept),
        .sync_valid(c3_noc_sync_valid), .sync_done(c3_noc_sync_done),
        .tx_count(noc_tx_count), .last_dst(noc_last_dst), .in_flight(noc_in_flight),
        .bus_ring(noc_ring_bus)
    );
    brick_qpu_bridge u_qpu (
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
    brick_sram_unpack u_sram (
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
