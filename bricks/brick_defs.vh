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
