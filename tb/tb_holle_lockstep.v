// =============================================================================
// Hölle-ISA v1.0 (Hito 3) — Testbench de verificación lockstep
// =============================================================================
// Ejecuta el chip ensamblado (piezas Lego) con Icarus Verilog y coteja, paso a
// paso, cada instrucción retirada (R) o trap (T) contra la traza de referencia
// generada por el modelo Rust (`holle-cli trace-ref ... -o ref_trace.txt`).
//
// Uso típico:
//   iverilog -g2012 -o lockstep.vvp tb/tb_holle_lockstep.v \
//            rtl/holle_assembled_chip.v
//   vvp lockstep.vvp +CODE=code.hex +WEIGHTS=weights.hex +WADDR=10000 \
//       +REF=supercalc.ref +SCENARIO=4 +MAXSTEPS=60 +BIOSMASK=140F \
//       +QPU=0 +SUBSTRATE=0 +COHERENCE=0 +GATE_NS=0 +READOUT_NS=0 \
//       +TOPO_NS=0 +MAXQ=0 +FIXED=0 +CLUSTER=3 +ANOMALY=0
//
// Escenarios (+SCENARIO):
//   0 boot_crystallize_topology  -> discovery único, sellos páginas 1 y 24..31,
//                                   TRAP_MEMORY_FAULT, R2/R6 = BIOS_BRICK_MASK
//   1 c0_priv_violation          -> C0 TRAP_PRIV_VIOLATION, sin tocar sellos
//   2 cluster3_boot_propioception-> anomalía T3[0]=7, página 16 aislada,
//                                   alerta NoC (9 tramas), sin trap
//   3 hybrid_qec_circuit_flow    -> QPU gates=6, meas=1, syndrome=1,
//                                   T4[0]=1; tight -> TRAP_COHERENCE_EXCEEDED
//   4 supercalc_bio_geo          -> T4/T5=(3,4), T6[0]=7, T7[0]=5, ACC0=25,
//                                   bio.align max=125
// =============================================================================
`timescale 1ns/1ps
module tb_holle_lockstep;
    reg clk = 1'b0;
    reg rst_n = 1'b0;
    always #5 clk = ~clk;

    // Configuración de arranque / topología (BIOS_BRICK_MASK + perfil QPU)
    reg        run_c3 = 1'b0;
    reg        run_c0 = 1'b0;
    reg        cfg_anomaly = 1'b0;
    reg [63:0] cfg_bios_mask = 64'h0;
    reg        cfg_qpu_enabled = 1'b0;
    reg        cfg_fixed_lattice = 1'b0;
    reg [1:0]  cfg_substrate = 2'd0;
    reg [31:0] cfg_coherence_ns = 32'd0;
    reg [31:0] cfg_gate_ns = 32'd0;
    reg [31:0] cfg_readout_ns = 32'd0;
    reg [31:0] cfg_topo_ns = 32'd0;
    reg [3:0]  cfg_max_qubits = 4'd0;

    // Carga de imagen .himg exportada a hex (code.hex / weights.hex)
    reg        host_we = 1'b0;
    reg [21:0] host_waddr = 22'd0;
    reg [63:0] host_wdata = 64'd0;
    reg [21:0] dbg_raddr = 22'd0;

    // Observabilidad del chip ensamblado
    wire [63:0]   dbg_rdata;
    wire [127:0]  sram_unpack_vals;
    wire [1023:0] noc_bus_ring;
    wire [31:0]   dbg_noc_ring_tx;
    wire [63:0]   dbg_pages_c3;
    wire [31:0]   dbg_bios_reads_c3;
    wire [31:0]   dbg_noc_tx_c3;
    wire [2:0]    dbg_noc_last_dest_c3;
    wire [7:0]    dbg_trap_c3;
    wire [63:0]   dbg_cycles_c3, dbg_total_c3;
    wire          halted_c3;
    wire [63:0]   dbg_pages_c0;
    wire [7:0]    dbg_trap_c0;
    wire [63:0]   dbg_cycles_c0, dbg_total_c0;
    wire          halted_c0;
    wire [31:0]   dbg_elapsed_ns;
    wire [63:0]   dbg_total_ns;
    wire [31:0]   dbg_gates, dbg_meas, dbg_syndrome, dbg_native_ops;
    wire          dbg_alive;
    wire [1151:0] dbg_t_vals;
    wire [255:0]  dbg_tmax;
    wire          trace_valid;
    wire [1:0]    trace_kind;
    wire [63:0]   trace_pc, trace_word, trace_cycles, trace_total;
    wire [7:0]    trace_trap;
    wire [1023:0] trace_regs;
    wire [511:0]  trace_sp;

    holle_assembled_chip dut (
        .clk(clk), .rst_n(rst_n), .run_c3(run_c3), .run_c0(run_c0),
        .cfg_anomaly(cfg_anomaly), .cfg_bios_mask(cfg_bios_mask),
        .cfg_qpu_enabled(cfg_qpu_enabled), .cfg_fixed_lattice(cfg_fixed_lattice),
        .cfg_substrate(cfg_substrate), .cfg_coherence_ns(cfg_coherence_ns),
        .cfg_gate_ns(cfg_gate_ns), .cfg_readout_ns(cfg_readout_ns),
        .cfg_topo_ns(cfg_topo_ns), .cfg_max_qubits(cfg_max_qubits),
        .host_we(host_we), .host_waddr(host_waddr), .host_wdata(host_wdata),
        .dbg_raddr(dbg_raddr), .dbg_rdata(dbg_rdata),
        .sram_unpack_vals(sram_unpack_vals), .noc_bus_ring(noc_bus_ring),
        .dbg_noc_ring_tx(dbg_noc_ring_tx), .dbg_pages_c3(dbg_pages_c3),
        .dbg_bios_reads_c3(dbg_bios_reads_c3), .dbg_noc_tx_c3(dbg_noc_tx_c3),
        .dbg_noc_last_dest_c3(dbg_noc_last_dest_c3), .dbg_trap_c3(dbg_trap_c3),
        .dbg_cycles_c3(dbg_cycles_c3), .dbg_total_c3(dbg_total_c3),
        .halted_c3(halted_c3), .dbg_pages_c0(dbg_pages_c0),
        .dbg_trap_c0(dbg_trap_c0), .dbg_cycles_c0(dbg_cycles_c0),
        .dbg_total_c0(dbg_total_c0), .halted_c0(halted_c0),
        .dbg_elapsed_ns(dbg_elapsed_ns), .dbg_total_ns(dbg_total_ns),
        .dbg_gates(dbg_gates), .dbg_meas(dbg_meas), .dbg_syndrome(dbg_syndrome),
        .dbg_native_ops(dbg_native_ops), .dbg_alive(dbg_alive),
        .dbg_t_vals(dbg_t_vals), .dbg_tmax(dbg_tmax),
        .trace_valid(trace_valid), .trace_kind(trace_kind),
        .trace_pc(trace_pc), .trace_word(trace_word),
        .trace_cycles(trace_cycles), .trace_total(trace_total),
        .trace_trap(trace_trap), .trace_regs(trace_regs),
        .trace_sp(trace_sp)
    );

    // Imagen cargada por puerto host en SRAM (2 MiB por clúster)
    reg [63:0] code_mem [0:4095];
    reg [63:0] weight_mem [0:4095];
    reg [63:0] last_regs [0:15];

    // Parámetros de simulación / referencia
    reg [8*255:0] code_file;
    reg [8*255:0] weight_file;
    reg [8*255:0] ref_file;
    reg [63:0]    code_base;
    reg [63:0]    weight_addr;
    reg [63:0]    bios_mask_arg;
    integer       cluster;
    integer       anomaly;
    integer       max_steps;
    integer       qpu_en;
    integer       fixed_lat;
    integer       substrate;
    integer       coherence;
    integer       gate_ns;
    integer       readout_ns;
    integer       topo_ns;
    integer       max_q;
    integer       scenario;
    integer       tight;
    integer       i;
    integer       steps;
    integer       ref_seen;
    integer       errors;
    integer       traps;
    integer       halted;
    integer       ref_fd;
    integer       rc;
    integer       exp_mask_pass;

    // Campos esperados leídos de ref_trace.txt
    reg [7:0]  exp_kind;
    reg [63:0] exp_pc, exp_word, exp_cycles, exp_total, exp_trap;
    reg [63:0] exp_regs [0:15];
    reg [63:0] exp_sp [0:7];

    task automatic check_eq64;
        input [63:0] got;
        input [63:0] exp;
        input [8*48-1:0] label;
        begin
            if (got !== exp) begin
                errors = errors + 1;
                if (errors <= 24)
                    $display("FAIL %0s got=%016h exp=%016h (step %0d pc=%016h)",
                             label, got, exp, steps, trace_pc);
            end
        end
    endtask

    initial begin
        // --- Argumentos plusargs ---
        if (!$value$plusargs("CODE=%s", code_file)) code_file = "code.hex";
        if (!$value$plusargs("WEIGHTS=%s", weight_file)) weight_file = "weights.hex";
        if (!$value$plusargs("REF=%s", ref_file)) ref_file = "ref_trace.txt";
        if (!$value$plusargs("CODEBASE=%h", code_base)) code_base = 64'h00180000;
        if (!$value$plusargs("WADDR=%h", weight_addr)) weight_addr = 64'h0;
        if (!$value$plusargs("BIOSMASK=%h", bios_mask_arg)) bios_mask_arg = 64'h000000000000140F;
        if (!$value$plusargs("CLUSTER=%d", cluster)) cluster = 3;
        if (!$value$plusargs("ANOMALY=%d", anomaly)) anomaly = 0;
        if (!$value$plusargs("MAXSTEPS=%d", max_steps)) max_steps = 600;
        if (!$value$plusargs("QPU=%d", qpu_en)) qpu_en = 0;
        if (!$value$plusargs("FIXED=%d", fixed_lat)) fixed_lat = 0;
        if (!$value$plusargs("SUBSTRATE=%d", substrate)) substrate = 0;
        if (!$value$plusargs("COHERENCE=%d", coherence)) coherence = 0;
        if (!$value$plusargs("GATE_NS=%d", gate_ns)) gate_ns = 0;
        if (!$value$plusargs("READOUT_NS=%d", readout_ns)) readout_ns = 0;
        if (!$value$plusargs("TOPO_NS=%d", topo_ns)) topo_ns = 0;
        if (!$value$plusargs("MAXQ=%d", max_q)) max_q = 0;
        if (!$value$plusargs("SCENARIO=%d", scenario)) scenario = -1;
        if (!$value$plusargs("TIGHT=%d", tight)) tight = 0;

        $display("LOCKSTEP scenario=%0d cluster=%0d maxsteps=%0d ref=%0s",
                 scenario, cluster, max_steps, ref_file);

        cfg_anomaly = (anomaly != 0);
        cfg_bios_mask = bios_mask_arg;
        cfg_qpu_enabled = (qpu_en != 0);
        cfg_fixed_lattice = (fixed_lat != 0);
        cfg_substrate = substrate[1:0];
        cfg_coherence_ns = coherence;
        cfg_gate_ns = gate_ns;
        cfg_readout_ns = readout_ns;
        cfg_topo_ns = topo_ns;
        cfg_max_qubits = max_q[3:0];

        errors = 0;
        steps = 0;
        ref_seen = 0;
        traps = 0;
        halted = 0;

        // --- Cargar imagen en SRAM mediante el puerto host ---
        if (weight_addr != 64'h0) begin
            $readmemh(weight_file, weight_mem);
        end
        $readmemh(code_file, code_mem);

        rst_n = 1'b0;
        repeat (5) @(posedge clk);
        rst_n = 1'b1;
        @(posedge clk);

        for (i = 0; i < 4096; i = i + 1) begin
            if (^code_mem[i] !== 1'bx) begin
                host_we = 1'b1;
                host_waddr = code_base[21:0] + i[21:0] * 22'd8;
                host_wdata = code_mem[i];
                @(posedge clk);
            end else begin
                i = 4096;
            end
        end
        if (weight_addr != 64'h0) begin
            for (i = 0; i < 4096; i = i + 1) begin
                if (^weight_mem[i] !== 1'bx) begin
                    host_we = 1'b1;
                    host_waddr = weight_addr[21:0] + i[21:0] * 22'd8;
                    host_wdata = weight_mem[i];
                    @(posedge clk);
                end else begin
                    i = 4096;
                end
            end
        end
        host_we = 1'b0;
        @(posedge clk);

        ref_fd = $fopen(ref_file, "r");
        if (ref_fd == 0) begin
            $display("FAIL no se puede abrir referencia %0s", ref_file);
            $finish;
        end
        // Sin referencia cargada, error explícito.
        if (scenario < 0) begin
            $display("FAIL falta +SCENARIO=0..4");
            errors = errors + 1;
        end

        // --- Arrancar clúster ---
        if (cluster == 0) run_c0 = 1'b1; else run_c3 = 1'b1;

        // --- Bucle lockstep: cada traza RTL contra una línea de ref_trace ---
        while (steps < max_steps && !halted && traps == 0) begin
            @(posedge clk);
            #1;
            if (trace_valid) begin
                ref_seen = ref_seen + 1;
                rc = $fscanf(ref_fd,
                    " %c %h %h %d %d %h %h %h %h %h %h %h %h %h %h %h %h %h %h %h %h %h %h %h %h %h %h %h %h %h %h",
                    exp_kind, exp_pc, exp_word, exp_cycles, exp_total, exp_trap,
                    exp_regs[0], exp_regs[1], exp_regs[2], exp_regs[3],
                    exp_regs[4], exp_regs[5], exp_regs[6], exp_regs[7],
                    exp_regs[8], exp_regs[9], exp_regs[10], exp_regs[11],
                    exp_regs[12], exp_regs[13], exp_regs[14], exp_regs[15],
                    exp_sp[0], exp_sp[1], exp_sp[2], exp_sp[3],
                    exp_sp[4], exp_sp[5], exp_sp[6], exp_sp[7]);
                if (rc != 30) begin
                    errors = errors + 1;
                    $display("FAIL línea %0d: referencia incompleta (rc=%0d)", ref_seen, rc);
                end else begin
                    if ((trace_kind == 2'd2 ? 8'h54 : 8'h52) !== exp_kind) begin
                        errors = errors + 1;
                        $display("FAIL línea %0d: kind RTL=%0d ref=%c", ref_seen, trace_kind, exp_kind);
                    end
                    check_eq64(trace_pc, exp_pc, "pc");
                    check_eq64(trace_word, exp_word, "word");
                    check_eq64(trace_cycles, exp_cycles, "cycles");
                    check_eq64(trace_total, exp_total, "total");
                    check_eq64({56'h0, trace_trap}, exp_trap, "trap");
                    for (i = 0; i < 16; i = i + 1) begin
                        check_eq64(trace_regs[64*i +: 64], exp_regs[i], "reg");
                        last_regs[i] = trace_regs[64*i +: 64];
                    end
                    for (i = 0; i < 8; i = i + 1)
                        check_eq64(trace_sp[64*i +: 64], exp_sp[i], "sp");
                end
                if (trace_kind == 2'd2) traps = 1;
                steps = steps + 1;
            end
            if (cluster == 0) halted = halted_c0; else halted = halted_c3;
        end

        // La referencia no debe tener líneas sobrantes (RTL no puede parar antes)
        rc = $fscanf(ref_fd, " %c", exp_kind);
        if (rc == 1) begin
            errors = errors + 1;
            $display("FAIL RTL terminó en %0d pasos pero la referencia tiene más líneas",
                     ref_seen);
        end
        if (ref_seen == 0) begin
            errors = errors + 1;
            $display("FAIL no se retiró ninguna instrucción");
        end
        $fclose(ref_fd);

        // --- Checkpoints de estado final por escenario ---
        case (scenario)
            0: begin // boot_crystallize_topology
                check_eq64(dbg_pages_c3, 64'h5555000000000004, "pages_c3 boot");
                check_eq64({32'h0, dbg_bios_reads_c3}, 64'd1, "bios_reads discovery único");
                check_eq64({56'h0, dbg_trap_c3}, 64'h06, "trap memory fault");
                check_eq64({63'h0, halted_c3}, 64'd1, "halted_c3");
                // Máscara BIOS descubierta una sola vez y replicada en R2/R6
                check_eq64(last_regs[2], cfg_bios_mask, "R2 = BIOS_BRICK_MASK");
                check_eq64(last_regs[6], cfg_bios_mask, "R6 = BIOS_BRICK_MASK");
                check_eq64(cfg_bios_mask, 64'h000000000000140F, "máscara discovery 0x140F");
                check_eq64({56'h0, dbg_trap_c0}, 64'd0, "C0 intacto");
            end
            1: begin // c0_priv_violation
                check_eq64({56'h0, dbg_trap_c0}, 64'h07, "trap priv violation C0");
                check_eq64({63'h0, halted_c0}, 64'd1, "halted_c0");
                check_eq64(dbg_pages_c0, 64'h5555000000000000, "sellos iniciales C0");
                check_eq64({63'h0, halted_c3}, 64'd0, "C3 no arrancado");
            end
            2: begin // cluster3_boot_propioception
                // Anomalía inyectada en T3[0] por sys.fused con dtype .i4
                check_eq64(dbg_t_vals[64*3 +: 64], 64'd7, "T3[0] anomalía");
                check_eq64({32'h0, dbg_tmax[127:96]}, 64'd7, "max|T3| anomalía");
                // Página 16 aislada + página 1 sellada (0x5555... y nibble 2)
                check_eq64(dbg_pages_c3, 64'h5555000200000004, "pages_c3 isolate p16");
                check_eq64({32'h0, dbg_noc_tx_c3}, 64'd9, "noc.tx alertas C3");
                check_eq64({32'h0, dbg_noc_ring_tx}, 64'd9, "NoC ring tx alertas");
                check_eq64({61'h0, dbg_noc_last_dest_c3}, 64'd2, "noc last dest C2");
                check_eq64({32'h0, dbg_trap_c3}, 64'd0, "sin trap C3");
            end
            3: begin // hybrid_qec_circuit_flow
                check_eq64({32'h0, dbg_gates}, 64'd6, "QPU gates");
                check_eq64({32'h0, dbg_meas}, 64'd1, "QPU meas");
                check_eq64({32'h0, dbg_syndrome}, 64'd1, "QPU syndrome");
                check_eq64({32'h0, dbg_elapsed_ns}, 64'd2272, "QPU elapsed_ns");
                check_eq64(dbg_total_ns, 64'd2160, "QPU total_ns");
                // Medición devuelta al tensor T4: Q0=1, Q1=0
                check_eq64(dbg_t_vals[64*4 +: 64], 64'd1, "T4[0] medición");
                check_eq64(dbg_t_vals[64*12 +: 64], 64'd0, "T4[1] medición");
                check_eq64({63'h0, halted_c3}, 64'd1, "halted_c3");
                if (tight != 0) begin
                    // En el fallo de coherencia el trap ocurre antes de apagar
                    // el estado cuántico (alive permanece 1, como en la VM).
                    check_eq64({56'h0, dbg_trap_c3}, 64'h09, "trap coherencia tight");
                    check_eq64({63'h0, dbg_alive}, 64'd1, "QPU alive tras trap");
                end else begin
                    check_eq64({56'h0, dbg_trap_c3}, 64'h00, "sin trap coherencia");
                    check_eq64({63'h0, dbg_alive}, 64'd0, "QPU alive tras sync");
                end
            end
            4: begin // supercalc_bio_geo
                // T4 y T5: DSP .cfp16(3,4) cuantizado E4M3FN y recargado
                check_eq64(dbg_t_vals[64*4 +: 64], 64'd3, "T4[0]");
                check_eq64(dbg_t_vals[64*12 +: 64], 64'd4, "T4[1]");
                check_eq64(dbg_t_vals[64*5 +: 64], 64'd3, "T5[0]");
                check_eq64(dbg_t_vals[64*13 +: 64], 64'd4, "T5[1]");
                check_eq64(dbg_t_vals[64*6 +: 64], 64'd7, "T6[0] FFT2D DC");
                check_eq64(dbg_t_vals[64*7 +: 64], 64'd5, "T7[0] geo.pyth");
                check_eq64(dbg_t_vals[64*16 +: 64], 64'd25, "ACC0 geo.quad");
                check_eq64(dbg_t_vals[64*17 +: 64], 64'd125, "T1[4095] bio.align max");
                check_eq64({32'h0, dbg_tmax[63:32]}, 64'd125, "tmax bio T1");
                check_eq64({63'h0, halted_c3}, 64'd1, "halted_c3");
            end
            default: begin
                $display("FAIL escenario desconocido %0d", scenario);
                errors = errors + 1;
            end
        endcase

        $display("LOCKSTEP STATS steps=%0d ref_lines=%0d cycles_c3=%0d cycles_c0=%0d ring_tx=%0d noc_tx_c3=%0d pages_c3=%016h bios_reads=%0d",
                 steps, ref_seen, dbg_cycles_c3, dbg_cycles_c0, dbg_noc_ring_tx,
                 dbg_noc_tx_c3, dbg_pages_c3, dbg_bios_reads_c3);
        if (errors == 0) begin
            $display("LOCKSTEP PASS scenario=%0d steps=%0d", scenario, steps);
        end else begin
            $display("LOCKSTEP FAIL scenario=%0d errores=%0d", scenario, errors);
        end
        $finish;
    end
endmodule
