// =============================================================================
// Hölle-ISA v1.0 (Hito 3) — Brick SRAM 2 MiB + Unpack combinacional
// =============================================================================
// 32 páginas MMU de 64 KiB. La memoria es un macro físico (blackbox para
// síntesis Yosys, conductual para simulación Icarus). El brick expone dos
// puertos de lectura (CPU y sistólico) y un puerto de escritura arbitrado,
// además de la expansión combinacional .i4/.i8/.fp8/.t2/.ci8/.cfp16.
`include "brick_defs.vh"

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
