// =============================================================================
// Hölle-ISA v1.0 (Hito 3) — Brick puente QPU (Rubidio/Fotónica/Criogénica)
// =============================================================================
// Se autoconfigura desde la topología y el perfil (.qprf): presupuesto de
// coherencia, latencias y descomposición nativa. Traduce qpu.topo/gate/meas
// y devuelve mediciones al tensor del clúster. Vigila la coherencia y
// dispara TRAP_COHERENCE_EXCEEDED.
`include "brick_defs.vh"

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
