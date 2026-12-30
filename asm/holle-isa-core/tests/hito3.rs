//! Pruebas de integración del Hito 3: piezas Lego, discovery único de
//! topología, sellos MMU, anomalía propioceptiva con alerta NoC y QPU tight.

use std::fs;
use std::path::PathBuf;

use holle_isa_core::assembler::{assemble, parse_image};
use holle_isa_core::brick_linker::{
    assemble_chip, parse_bricks, ChipLinkReport, LinkError,
    BRICK_C0, BRICK_C3, BRICK_NOC, BRICK_QPU, BRICK_SRAM, BRICK_SYSTOLIC,
};
use holle_isa_core::circuit_flow;
use holle_isa_core::qprofile::QProfile;
use holle_isa_core::vm::{init_in_place, PagePerm, Vm};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent().unwrap().parent().unwrap().to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel))
        .unwrap_or_else(|e| panic!("no se pudo leer {}: {}", rel, e))
}

fn build(src: &str, profile: &str) -> Vec<u8> {
    let mut pre = vec![0u8; src.len() * 8 + 4096];
    let n = circuit_flow::preprocess(src, &mut pre).expect("Circuit-Flow debe preprocesar");
    let canonical = core::str::from_utf8(&pre[..n]).unwrap();
    let mut out = vec![0u8; 8 * 1024 * 1024];
    let rep = assemble(canonical, profile, 0, &mut out)
        .unwrap_or_else(|d| panic!("error de ensamblado {}:{}: E{:04} {}", d.line, d.column, d.code, d.message()));
    out.truncate(rep.image_bytes as usize);
    out
}

fn new_vm(profile: QProfile) -> Box<Vm> {
    let mut b = Box::<Vm>::new_uninit();
    unsafe {
        init_in_place(b.as_mut_ptr(), profile);
        b.assume_init()
    }
}

// ---------------------------------------------------------------------------
// 1. Ensamblador de piezas Lego: parseo y generación de chip/zócalo
// ---------------------------------------------------------------------------

#[test]
fn brick_linker_parse_and_assemble_chip() {
    let flags = parse_bricks("c3,c0,systolic,noc_ring,qpu_bridge").unwrap();
    assert_eq!(flags, BRICK_SRAM | BRICK_C3 | BRICK_C0 | BRICK_SYSTOLIC | BRICK_NOC | BRICK_QPU);
    // Alias y espacios/tolerencias
    assert_eq!(parse_bricks(" c3 , sram_unpack , qpu , noc ").unwrap(),
               BRICK_SRAM | BRICK_C3 | BRICK_QPU | BRICK_NOC);
    assert_eq!(parse_bricks("c0").unwrap(), BRICK_SRAM | BRICK_C0);
    assert_eq!(parse_bricks("systolic"), Err(LinkError::NoCpuSelected));
    assert_eq!(parse_bricks("c3,bogus"), Err(LinkError::UnknownBrick));

    let mask = 0x0000_0000_0000_140F;
    let mut chip = vec![0u8; 512 * 1024];
    let mut sock = vec![0u8; 64 * 1024];
    let rep: ChipLinkReport = assemble_chip(
        "c3,c0,systolic,noc_ring,qpu_bridge", mask, &mut chip, &mut sock).unwrap();
    assert_eq!(rep.bios_mask, mask);
    assert_eq!(rep.flags, BRICK_SRAM | BRICK_C3 | BRICK_C0 | BRICK_SYSTOLIC | BRICK_NOC | BRICK_QPU);
    assert!(rep.chip_len <= chip.len());
    assert!(rep.chip_len > 50_000 && rep.chip_len < chip.len());
    assert!(rep.socket_len > 2_000 && rep.socket_len < sock.len());

    let chip_s = core::str::from_utf8(&chip[..rep.chip_len]).unwrap();
    // Sin `include externo: todo el contrato y las piezas van aplanadas.
    assert!(!chip_s.contains("`include"));
    assert!(chip_s.contains("module holle_assembled_chip"));
    assert!(chip_s.contains("module brick_decoder_c3"));
    assert!(chip_s.contains("module brick_cpu_core"));
    assert!(chip_s.contains("module brick_sram_unpack"));
    assert!(chip_s.contains("module brick_systolic_math"));
    assert!(chip_s.contains("module brick_noc_ring"));
    assert!(chip_s.contains("module brick_qpu_bridge"));
    assert!(chip_s.contains("EMBEDDED_BIOS_MASK = 64'h000000000000140f"));
    assert!(chip_s.contains("bios_mask_eff"));
    assert!(chip_s.contains(".cfg_bios_mask(cfg_bios_mask)"));
    assert!(chip_s.contains(".valid(1'b1)"));
    assert!(chip_s.contains("noc_bus_ring"));

    let sock_s = core::str::from_utf8(&sock[..rep.socket_len]).unwrap();
    assert!(sock_s.contains("module holle_gen9_socket"));
    assert!(sock_s.contains("holle_assembled_chip #(.EMBEDDED_BIOS_MASK(EMBEDDED_BIOS_MASK)) u_chip"));
    assert!(sock_s.contains("EMBEDDED_BIOS_MASK = 64'h000000000000140f"));
    // El zócalo es un envoltorio standalone (no duplica piezas).
    assert!(!sock_s.contains("module brick_cpu_core"));

    // Buffer insuficiente debe fallar limpiamente.
    let mut tiny = [0u8; 16];
    let mut sock_small = vec![0u8; 64 * 1024];
    assert_eq!(assemble_chip("c3", mask, &mut tiny, &mut sock_small),
               Err(LinkError::BufferTooSmall));
}

// ---------------------------------------------------------------------------
// 2. Boot: discovery único en 1 ciclo, cristalización y sellos de topología
// ---------------------------------------------------------------------------

#[test]
fn boot_crystallizes_topology_with_single_discovery_read() {
    let bytes = build(&read("tests/boot_crystallize_topology.hisa"), "silicon_gen9");
    let img = parse_image(&bytes).unwrap();
    let mask = 0x0000_0000_0000_140F;
    let mut vm = new_vm(QProfile::silicon_gen9());
    vm.set_bios_brick_mask(mask);
    vm.load_image_ref(&img, 3).unwrap();
    let res = vm.run_cluster(3, 100);
    assert_eq!(res, Err(holle_isa_core::isa::Trap::MemoryFault));
    assert_eq!(vm.trap(), Some(holle_isa_core::isa::Trap::MemoryFault));
    let c = &vm.clusters[3];
    assert!(c.halted);
    // Una única lectura de discovery de BIOS (sin reescaneo posterior).
    assert_eq!(c.bios_discovery_reads, 1);
    // La máscara descubierta se materializa en R2 y R6.
    assert_eq!(c.r[2], mask);
    assert_eq!(c.r[6], mask);
    // Topología cristalizada: RO_TOPOLOGY en página 0? El programa sella la
    // página 1 (pesos/RO_TOPOLOGY) y la ventana de runtime 24..31.
    assert_eq!(c.pages[1], PagePerm::Sealed);
    for p in 24..32 {
        assert_eq!(c.pages[p], PagePerm::Sealed, "página {} sellada", p);
    }
    // El intento de escritura sobre RO_TOPOLOGY dispara MemoryFault sin
    // sumar ciclos ni pasos de la instrucción fallida.
    assert_eq!(c.cycles, 46);
    assert_eq!(vm.total_steps, 15);
}

// ---------------------------------------------------------------------------
// 3. C0: mmu.seal en clúster no supervisor -> PrivViolation física
// ---------------------------------------------------------------------------

#[test]
fn c0_mmu_seal_priv_violation_preserves_initial_seals() {
    let bytes = build(&read("tests/c0_priv_violation.hisa"), "silicon_gen9");
    let img = parse_image(&bytes).unwrap();
    let mut vm = new_vm(QProfile::silicon_gen9());
    vm.load_image_ref(&img, 0).unwrap();
    let res = vm.run_cluster(0, 10);
    assert_eq!(res, Err(holle_isa_core::isa::Trap::PrivViolation));
    let c = &vm.clusters[0];
    assert!(c.halted);
    assert_eq!(c.cycles, 2);
    // Sellos iniciales de supervisor intactos en 24..31; página 0 libre.
    assert_eq!(c.pages[0], PagePerm::Free);
    for p in 24..32 {
        assert_eq!(c.pages[p], PagePerm::Sealed);
    }
    // El clúster supervisor C3 no se arranca.
    assert!(!vm.clusters[3].halted);
    assert_eq!(vm.clusters[3].cycles, 0);
}

// ---------------------------------------------------------------------------
// 4. Cluster 3: anomalía detectada, página 16 aislada y 9 alertas NoC
// ---------------------------------------------------------------------------

#[test]
fn cluster3_anomaly_isolates_page_and_emits_noc_alerts() {
    let bytes = build(&read("tests/cluster3_boot_propioception.hisa"), "silicon_gen9");
    let img = parse_image(&bytes).unwrap();
    let mut vm = new_vm(QProfile::silicon_gen9());
    vm.set_inject_anomaly(true);
    vm.load_image_ref(&img, 3).unwrap();
    // 125 pasos cubren la detección, el sellado de página 16 y el envío de
    // las 9 tramas de alerta (C0, C1, C2 / 3 ventanas del lazo).
    vm.run_cluster(3, 125).unwrap();
    let c = &vm.clusters[3];
    assert_eq!(c.pages[1], PagePerm::Sealed);
    assert_eq!(c.pages[16], PagePerm::Isolated);
    assert_eq!(c.t[3].re[0], 7.0, "anomalía inyectada en T3[0]");
    assert_eq!(c.noc_tx_count, 9);
    assert_eq!(c.noc_last_dest, 2);
    // Sin anomalía el mismo número de pasos no aísla ni transmite.
    let mut vm2 = new_vm(QProfile::silicon_gen9());
    vm2.load_image_ref(&img, 3).unwrap();
    vm2.run_cluster(3, 125).unwrap();
    let c2 = &vm2.clusters[3];
    assert_eq!(c2.pages[16], PagePerm::Free);
    assert_eq!(c2.noc_tx_count, 0);
}

// ---------------------------------------------------------------------------
// 5. QPU híbrido: normal completa, tight dispara CoherenceExceeded en sync
// ---------------------------------------------------------------------------

#[test]
fn hybrid_qpu_coherence_tight_traps_after_measurement() {
    let src = read("tests/hybrid_qec_circuit_flow.hisa");
    let normal = QProfile::from_str(&read("profiles/qpu_rubidium_tweezers.qprf")).unwrap();
    let tight = QProfile::from_str(&read("profiles/qpu_rubidium_tight.qprf")).unwrap();
    assert_eq!(tight.coherence_ns, 1000);
    let bytes = build(&src, normal.name());
    let img = parse_image(&bytes).unwrap();

    let mut vn = new_vm(normal);
    vn.load_image_ref(&img, 3).unwrap();
    vn.run_cluster(3, 60).unwrap();
    assert!(vn.clusters[3].halted);
    assert_eq!(vn.trap(), None);
    assert_eq!(vn.qpu.gates, 6);
    assert_eq!(vn.qpu.measurements, 1);
    assert_eq!(vn.qpu.last_syndrome, 1);
    assert_eq!(vn.qpu.elapsed_ns, 2272);
    assert_eq!(vn.clusters[3].cycles, 2277);

    let mut vt = new_vm(tight);
    vt.load_image_ref(&img, 3).unwrap();
    let res = vt.run_cluster(3, 60);
    assert_eq!(res, Err(holle_isa_core::isa::Trap::CoherenceExceeded));
    assert_eq!(vt.trap(), Some(holle_isa_core::isa::Trap::CoherenceExceeded));
    assert!(vt.clusters[3].halted);
    // El trap salta en qpu.sync, después de medir y devolver T4; no suma 1 ciclo.
    assert_eq!(vt.qpu.gates, 6);
    assert_eq!(vt.qpu.measurements, 1);
    assert_eq!(vt.qpu.elapsed_ns, 2272);
    assert_eq!(vt.clusters[3].cycles, 2275);
}

// ---------------------------------------------------------------------------
// 6. Supercálculo: checkpoints numéricos del chip (T4/T5, FFT, geo, bio)
// ---------------------------------------------------------------------------

#[test]
fn supercalc_checkpoints_and_page_seals() {
    let bytes = build(&read("tests/supercalc_bio_geo.hisa"), "silicon_gen9");
    let img = parse_image(&bytes).unwrap();
    let mut vm = new_vm(QProfile::silicon_gen9());
    vm.load_image_ref(&img, 3).unwrap();
    vm.run_cluster(3, 100).unwrap();
    assert!(vm.clusters[3].halted);
    assert_eq!(vm.trap(), None);
    let c = &vm.clusters[3];
    assert!((c.t[4].re[0] - 3.0).abs() < 1e-6 && (c.t[4].re[1] - 4.0).abs() < 1e-6);
    assert!((c.t[5].re[0] - 3.0).abs() < 1e-6 && (c.t[5].re[1] - 4.0).abs() < 1e-6);
    assert!((c.t[6].re[0] - 7.0).abs() < 1e-4);
    assert!((c.t[7].re[0] - 5.0).abs() < 1e-6);
    assert!((c.acc[0].re[0] - 25.0).abs() < 1e-6);
    assert!((c.t[1].re[63 * 64 + 63] - 125.0).abs() < 1e-6);
    // Pesos RO en página 1 marcados sellados al cargar la imagen.
    assert_eq!(c.pages[1], PagePerm::Sealed);
    assert_eq!(c.cycles, 6904);
}
