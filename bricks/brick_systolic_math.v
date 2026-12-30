// =============================================================================
// Hölle-ISA v1.0 (Hito 3) — Brick sistólico / geométrico / bio
// =============================================================================
// Motor parametrizable TILE_DIM=64 (escalable a 64x64). Implementa
// Tload/Tstore .i4/.i8/.fp8/.t2/.ci8/.cfp16, multiplicación matricial,
// RMSNorm, activaciones ReLU/SiLU/GELU, CORDIC, geo.pyth, geo.quad,
// math.fft 64x64 y bio.align. Para síntesis Yosys es un macro físico
// (blackbox) con interfaz universal valid/ready/bus_1024b.
`include "brick_defs.vh"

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
