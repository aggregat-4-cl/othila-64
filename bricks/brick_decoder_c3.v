// =============================================================================
// Hölle-ISA v1.0 (Hito 3) — Brick decodificador/control/seguridad
// =============================================================================
// Decodifica palabras de 64 bits en 1 ciclo lógico, ejecuta el ISA escalar,
// gestiona la MMU (32 páginas de 64 KiB), el cortafuegos físico
// TRAP_PRIV_VIOLATION (solo CLUSTER_ID==3 puede mmu.seal / clk.gate global),
// el discovery BIOS_BRICK_MASK en 1 ciclo y la interfaz con SRAM, sistólico,
// NoC y puente QPU.
`include "brick_defs.vh"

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
