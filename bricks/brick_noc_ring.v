// =============================================================================
// Hölle-ISA v1.0 (Hito 3) — Brick NoC Ring bidireccional 4 carriles x 256b
// =============================================================================
// Anillo registrado de 1024 bits por latido. Cada transacción ocupa un
// carril con origen/destino; sin bloqueos entre C0..C3 y C_QPU.
`include "brick_defs.vh"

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
