//! Pruebas de integración del Hito 2: bit-exactitud, optimización real,
//! híbrido QPU (Rubidio vs Fotónica y COHERENCE_NS), supercálculo y MMU.

use std::fs;
use std::path::PathBuf;

use holle_isa_core::algebraic_opt::*;
use holle_isa_core::assembler::{assemble, parse_image};
use holle_isa_core::circuit_flow;
use holle_isa_core::isa::*;
use holle_isa_core::qprofile::{Mobility, QProfile, Substrate};
use holle_isa_core::vm::{init_in_place, Vm};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("no se pudo leer {}: {}", rel, e))
}

fn preprocess(src: &str) -> String {
    let mut buf = vec![0u8; src.len() * 8 + 4096];
    let n = circuit_flow::preprocess(src, &mut buf).expect("Circuit-Flow debe preprocesar");
    String::from_utf8(buf[..n].to_vec()).unwrap()
}

fn build(src: &str, profile: &str, opt_level: u8) -> (Vec<u8>, holle_isa_core::assembler::AssembleReport) {
    let canonical = preprocess(src);
    let mut out = vec![0u8; 8 * 1024 * 1024];
    let rep = assemble(&canonical, profile, opt_level, &mut out)
        .unwrap_or_else(|d| panic!("error de ensamblado {}:{}: E{:04} {}", d.line, d.column, d.code, d.message()));
    out.truncate(rep.image_bytes as usize);
    (out, rep)
}

fn new_vm(profile: QProfile) -> Box<Vm> {
    let mut b = Box::<Vm>::new_uninit();
    unsafe {
        init_in_place(b.as_mut_ptr(), profile);
        b.assume_init()
    }
}

fn run_source(src: &str, profile: QProfile, cluster: u8, max_steps: u64)
    -> (Box<Vm>, Result<u64, Trap>, Vec<u8>)
{
    let (bytes, _rep) = build(src, profile.name(), 0);
    let img = parse_image(&bytes).expect("imagen .himg válida");
    let mut vm = new_vm(profile);
    vm.load_image_ref(&img, cluster).expect("carga en SRAM");
    let res = vm.run_cluster(cluster, max_steps);
    (vm, res, bytes)
}

// ---------------------------------------------------------------------------
// 1. Bit-exactitud: 0x50C4_B6CB_0000_0000 y cluster3 completo
// ---------------------------------------------------------------------------

#[test]
fn bit_exact_fused_and_cluster3() {
    assert_eq!(FUSED_I4_RELU_RMS_T3_T1_T0, 0x50C4_B6CB_0000_0000);
    assert_eq!(fused_i4_relu_rms(3, 1, 0), 0x50C4_B6CB_0000_0000);

    let ins = decode(0x50C4_B6CB_0000_0000).unwrap();
    assert_eq!(ins.opcode, Some(Opcode::SysFused));
    assert_eq!(ins.dtype, DType::I4);
    assert_eq!(ins.act, Act::RELU);
    assert_eq!(ins.norm, Norm::RMS);
    assert_eq!(ins.dst, 0x1B);
    assert_eq!(ins.src1, 0x19);
    assert_eq!(ins.src2, 0x18);

    let (bytes, rep) = build(&read("tests/cluster3_boot_propioception.hisa"), "silicon_gen9", 0);
    assert_eq!(rep.code_words, 48);
    assert_eq!(rep.weight_bytes, 2048);
    assert_eq!(rep.entry_pc, 0x0018_0000);
    assert_eq!(rep.code_base, 0x0018_0000);
    assert_eq!(rep.weight_addr, 0x0001_0000);
    assert_eq!(rep.opt.saved_cycles, 0);

    // Palabras esperadas calculadas de forma independiente según
    // docs/02_opcodes_y_bits.md (verificación independiente del Hito 1).
    let expected: [u64; 48] = [
        0x04002007E0000000, 0x04002207E0010000, 0x04002407E0100000, 0x04000207E0000000,
        0x04001007E0000001, 0x9400224000000000, 0x04001207E0000002, 0x04000807E0000005,
        0x04000007E0000000, 0x04001407E0000041, 0x04001607E0000001, 0x04001807E0000003,
        0x04001A07E0100000, 0x04001C07E0000002, 0x8C00200800000000, 0x44C0328000000000,
        0x44C0308800000000, 0x50C4B6CB00000000, 0x9000362000000001, 0x140000001FFFFFFA,
        0x9400244800000000, 0x2400200000000800, 0x2400200000000808, 0x2400200000000810,
        0x2400200000000818, 0x2400200000000820, 0x2400200000000828, 0x2400200000000830,
        0x2400200000000838, 0x2400200000000840, 0x2400200000000848, 0x2400200000000850,
        0x2400200000000858, 0x2400200000000860, 0x2400200000000868, 0x2400200000000870,
        0x2400200000000878, 0x2400205000000800, 0x2400205800000808, 0x2400206000000810,
        0x2400206800000818, 0x2400207000000820, 0x5800000000000000, 0x8000608000000800,
        0x8000628000000800, 0x8000648000000800, 0x8800000000000000, 0x140000001FFFFFDE,
    ];
    let img = parse_image(&bytes).unwrap();
    assert_eq!(img.code_words as usize, expected.len());
    for (i, want) in expected.iter().enumerate() {
        let got = img.word(i).unwrap();
        assert_eq!(got, *want, "palabra {} en PC 0x{:08X}", i, img.code_base + (i as u64) * 8);
    }
    assert_eq!(img.word(17).unwrap(), FUSED_I4_RELU_RMS_T3_T1_T0);
    assert_eq!(img.weight_len, 2048);

    // El programa arranca en C3, sella la página 1 y corre el bucle.
    let mut vm = new_vm(QProfile::silicon_gen9());
    vm.load_image_ref(&img, 3).unwrap();
    vm.run_cluster(3, 30).unwrap();
    assert_eq!(vm.clusters[3].pages[1], holle_isa_core::vm::PagePerm::Sealed);
    assert_eq!(vm.clusters[3].tag[0], DType::I4); // T0 ya cargado por el bucle
    let _ = img;
}

// ---------------------------------------------------------------------------
// 2. Ahorro real de ciclos por fusión y por reordenamiento
// ---------------------------------------------------------------------------

#[test]
fn optimizer_saves_real_cycles_fusion_and_reorder() {
    // --- Fusión IR: sys.mmul + epílogo -> sys.fused (68 vs 64+24 = 88) ---
    let items = [
        OptOp::Mmul { dtype: DType::I4, dst: 2, a: 0, b: 1 },
        OptOp::Epilogue { dtype: DType::I4, dst: 3, src: 2, act: Act::RELU, norm: Norm::RMS },
    ];
    let mut out = [0u64; 8];
    let (n, stats) = optimize(&items, &mut out).unwrap();
    assert_eq!(n, 1);
    assert_eq!(stats.fused, 1);
    assert_eq!(stats.saved_cycles, 20);
    let w = decode(out[0]).unwrap();
    assert_eq!(w.opcode, Some(Opcode::SysFused));
    assert_eq!((w.dtype, w.act, w.norm), (DType::I4, Act::RELU, Norm::RMS));
    assert_eq!(model_cycles(&out[..1]), 68);
    let unfused_cycles = 64 + 24;
    assert_eq!(unfused_cycles - model_cycles(&out[..1]), 20);

    // --- Expansión de mosaico: dos tload + fused adyacentes ---
    let tile = TileSpec {
        dtype: DType::I4, rows: 64, cols: 64, src_base: 0x800, weight_base: 0x10000,
        dst_t: 3, weight_t: 0, src_t: 1, act: Act::RELU, norm: Norm::RMS,
    };
    let mut tiled = [0u64; 8];
    let (nt, st) = optimize(&[OptOp::Tile(tile)], &mut tiled).unwrap();
    assert_eq!(nt, 3);
    assert_eq!(st.tiles_expanded, 1);
    assert_eq!(st.fused, 1);
    assert_eq!(model_cycles(&tiled[..nt]), 16 + 1 + 68);
    assert_eq!(decode(tiled[0]).unwrap().opcode, Some(Opcode::Tload));
    assert_eq!(decode(tiled[1]).unwrap().opcode, Some(Opcode::Tload));
    assert_eq!(decode(tiled[2]).unwrap().opcode, Some(Opcode::SysFused));

    // --- Reordenamiento real medido por la VM: opt0 vs opt1 ---
    let src = concat!(
        "telem.rd [SP0, #0], R0\n",
        "tload.i4 T0, [SP0, #0]\n",
        "mov R2, #1\n",
        "mov R3, #2\n",
        "tload.i4 T1, [SP0, #0]\n",
        "halt\n"
    );
    let (b0, r0) = build(src, "silicon_gen9", 0);
    let (b1, r1) = build(src, "silicon_gen9", 1);
    assert_eq!(r0.opt.reordered, 0);
    assert_eq!(r1.opt.reordered, 1);
    assert_eq!(r1.opt.saved_cycles, 15);

    let run_img = |bytes: &[u8]| -> u64 {
        let img = parse_image(bytes).unwrap();
        let mut vm = new_vm(QProfile::silicon_gen9());
        vm.load_image_ref(&img, 3).unwrap();
        vm.run_cluster(3, 100).unwrap();
        assert!(vm.clusters[3].halted);
        vm.clusters[3].cycles
    };
    let c0 = run_img(&b0);
    let c1 = run_img(&b1);
    assert_eq!(c0, 8 + 16 + 1 + 1 + 16 + 1);
    assert_eq!(c1, 8 + 16 + 1 + 1 + 1 + 1);
    assert_eq!(c0 - c1, 15); // ahorro real en la VM, no solo en el modelo

    // --- sys.fused (68) vs sys.mmul (64) ejecutados en la VM ---
    let src_mmul = "sys.mmul.i4 T3, T0, T1\nhalt\n";
    let src_fused = "sys.fused.i4.relu.rms T3, T0, T1\nhalt\n";
    let (vm_m, res_m, _) = run_source(src_mmul, QProfile::silicon_gen9(), 3, 10);
    assert!(res_m.is_ok());
    assert_eq!(vm_m.clusters[3].cycles, 64 + 1);
    let (vm_f, res_f, _) = run_source(src_fused, QProfile::silicon_gen9(), 3, 10);
    assert!(res_f.is_ok());
    assert_eq!(vm_f.clusters[3].cycles, 68 + 1);
}

// ---------------------------------------------------------------------------
// 3. Híbrido Circuit-Flow + QPU: Rubidio vs Fotónica y COHERENCE_NS
// ---------------------------------------------------------------------------

#[test]
fn hybrid_rubidium_vs_photonic_and_coherence_failure() {
    let hybrid_src = read("tests/hybrid_qec_circuit_flow.hisa");
    assert!(hybrid_src.contains('[') && hybrid_src.contains("──►"));

    let canonical = preprocess(&hybrid_src);
    for line in canonical.lines() {
        if !line.trim_start().starts_with(';') {
            assert!(!line.contains('─'), "el preprocesador debe retirar los rieles: {}", line);
        }
    }
    assert!(canonical.contains("qpu.topo") && canonical.contains("sys.fused.i4.relu.rms"));
    let (bytes, rep) = build(&hybrid_src, "qpu_rubidium_tweezers", 0);
    assert_eq!(rep.code_words, 21);
    let img = parse_image(&bytes).unwrap();

    // Verifica orden: corrección QPU (rx/rz) antes de qpu.sync.
    let mut seen_sync = false;
    let mut gate_ops = 0usize;
    let mut fused_idx = None;
    let mut sync_idx = None;
    for i in 0..img.code_words as usize {
        let w = decode(img.word(i).unwrap()).unwrap();
        if w.opcode == Some(Opcode::QpuGate) { gate_ops += 1; }
        if w.opcode == Some(Opcode::SysFused) { fused_idx = Some(i); }
        if w.opcode == Some(Opcode::QpuSync) { sync_idx = Some(i); seen_sync = true; }
        if seen_sync { assert_ne!(w.opcode, Some(Opcode::QpuGate), "no hay gates tras qpu.sync"); }
    }
    assert_eq!(gate_ops, 6, "H, RY, CNOT, RZ + RX y RZ de corrección");
    assert!(fused_idx.unwrap() < sync_idx.unwrap());

    let rub_profile = QProfile::from_str(&read("profiles/qpu_rubidium_tweezers.qprf")).unwrap();
    let pho_profile = QProfile::from_str(&read("profiles/qpu_photonic.qprf")).unwrap();
    assert_eq!(rub_profile.substrate, Substrate::Rubidium);
    assert_eq!(rub_profile.mobility, Mobility::DynamicTweezers);
    assert_eq!(pho_profile.substrate, Substrate::Photonic);
    assert_eq!(pho_profile.mobility, Mobility::StreamPipeline);

    // Rubidio: completa dentro de 6400 ns.
    let mut vm_r = new_vm(rub_profile);
    vm_r.load_image_ref(&img, 3).unwrap();
    vm_r.run_cluster(3, 200).unwrap();
    assert!(vm_r.clusters[3].halted);
    assert_eq!(vm_r.trap(), None);
    assert_eq!(vm_r.qpu.gates, 6);
    assert_eq!(vm_r.qpu.measurements, 1);
    assert!(vm_r.qpu.elapsed_ns <= rub_profile.coherence_ns);
    assert!(vm_r.total_cycles > 2000);

    // Fotónica: misma semántica, menos latencia nativa (H/CNOT/RY más baratos).
    let mut vm_p = new_vm(pho_profile);
    vm_p.load_image_ref(&img, 3).unwrap();
    vm_p.run_cluster(3, 200).unwrap();
    assert!(vm_p.clusters[3].halted);
    assert_eq!(vm_p.trap(), None);
    assert_eq!(vm_p.qpu.gates, 6);
    assert_eq!(vm_p.qpu.last_syndrome, vm_r.qpu.last_syndrome);
    assert!(vm_p.qpu.elapsed_ns <= pho_profile.coherence_ns);
    assert!(vm_p.total_cycles < vm_r.total_cycles / 2);
    assert!(vm_p.qpu.total_ns < vm_r.qpu.total_ns);

    // Fallo explícito por COHERENCE_NS: presupuesto reducido bajo el consumo real.
    let mut tight = rub_profile;
    tight.coherence_ns = 500;
    let mut vm_t = new_vm(tight);
    vm_t.load_image_ref(&img, 3).unwrap();
    let res = vm_t.run_cluster(3, 200);
    assert_eq!(res, Err(Trap::CoherenceExceeded));
    assert_eq!(vm_t.trap(), Some(Trap::CoherenceExceeded));
    // El trap ocurre en qpu.sync, tras ejecutar y corregir las puertas.
    assert_eq!(vm_t.qpu.gates, 6);
    assert!(vm_t.qpu.elapsed_ns > tight.coherence_ns);
}

// ---------------------------------------------------------------------------
// 4. Supercálculo + biología + geometría: exactitud numérica y ciclos
// ---------------------------------------------------------------------------

#[test]
fn supercalc_bio_geo_numeric_and_cycles() {
    let src = read("tests/supercalc_bio_geo.hisa");
    assert!(src.contains(".cfp16"));
    assert!(src.contains("geo.pyth.norm") && src.contains("geo.quad"));
    assert!(src.contains("math.fft.cfp16") && src.contains("bio.align.i8"));

    let (vm, res, bytes) = run_source(&src, QProfile::silicon_gen9(), 3, 200);
    assert!(res.is_ok(), "trap inesperado: {:?}", vm.trap());
    assert!(vm.clusters[3].halted);
    let img = parse_image(&bytes).unwrap();
    assert_eq!(img.weight_addr, 0x0001_0000);
    assert_eq!(img.weight_len, 8192);

    // .cfp16 ida y vuelta (cordic identidad -> tstore/tload .cfp16)
    let c3 = &vm.clusters[3];
    assert_eq!(c3.tag[4], DType::Cfp16);
    assert_eq!(c3.tag[5], DType::Cfp16);
    assert!((c3.t[4].re[0] - 3.0).abs() < 1e-6 && (c3.t[4].re[1] - 4.0).abs() < 1e-6);
    assert!((c3.t[5].re[0] - 3.0).abs() < 1e-6 && (c3.t[5].re[1] - 4.0).abs() < 1e-6);

    // math.fft: DC de la matriz [3,4,0,...] = 7; componente (0,1) = 3+4*w.
    assert_eq!(c3.tag[6], DType::Cfp16);
    assert!((c3.t[6].re[0] - 7.0).abs() < 1e-4, "DC FFT = {}", c3.t[6].re[0]);
    assert!(c3.t[6].im[0].abs() < 1e-4);
    let th: f32 = std::f32::consts::PI / 32.0;
    assert!((c3.t[6].re[1] - (3.0 + 4.0 * th.cos())).abs() < 2e-3);
    assert!((c3.t[6].im[1] - (-4.0 * th.sin())).abs() < 2e-3);

    // geo.pyth.norm = 5; geo.quad A^T I A = 25.
    assert!((c3.t[7].re[0] - 5.0).abs() < 1e-6, "norma = {}", c3.t[7].re[0]);
    assert!((c3.acc[0].re[0] - 25.0).abs() < 1e-6, "forma cuadrática = {}", c3.acc[0].re[0]);

    // bio.align: máximo del DP local = 125 en (63,63).
    assert!((c3.t[1].re[63 * 64 + 63] - 125.0).abs() < 1e-6,
        "score bio = {}", c3.t[1].re[63 * 64 + 63]);
    assert_eq!(c3.t[1].re[0], 2.0);

    // Ciclos exactos del modelo: 4 mov + (16+1+1+1) tloads + 64 cordic
    // + 16 tstore + 16 tload + 4096 fft + 128 pyth + 512 quad + 2048 align
    // + 1 halt = 6904.
    assert_eq!(c3.cycles, 6904);
    assert_eq!(vm.total_cycles, 6904);
}

// ---------------------------------------------------------------------------
// 5. MMU: C0 no puede ejecutar mmu.seal (PrivViolation) y C3 sí
// ---------------------------------------------------------------------------

#[test]
fn c0_mmu_seal_is_priv_violation() {
    let src = concat!(
        "mov R8, #1\n",
        "mmu.seal [SP0, #0], R8\n",
        "halt\n"
    );
    let (bytes, _) = build(src, "silicon_gen9", 0);
    let img = parse_image(&bytes).unwrap();

    // C0 -> TRAP_PRIV_VIOLATION al intentar sellar.
    let mut vm0 = new_vm(QProfile::silicon_gen9());
    vm0.load_image_ref(&img, 0).unwrap();
    let res = vm0.run_cluster(0, 10);
    assert_eq!(res, Err(Trap::PrivViolation));
    assert_eq!(vm0.trap(), Some(Trap::PrivViolation));
    assert!(vm0.clusters[0].halted);
    assert_eq!(vm0.clusters[0].pages[0], holle_isa_core::vm::PagePerm::Free);

    // C3 (supervisor) sí puede sellar la misma página.
    let mut vm3 = new_vm(QProfile::silicon_gen9());
    vm3.load_image_ref(&img, 3).unwrap();
    vm3.run_cluster(3, 10).unwrap();
    assert!(vm3.clusters[3].halted);
    assert_eq!(vm3.trap(), None);
    assert_eq!(vm3.clusters[3].pages[0], holle_isa_core::vm::PagePerm::Sealed);
}

// ---------------------------------------------------------------------------
// 6. Perfiles .qprf: los cuatro descriptores son válidos y distinguibles
// ---------------------------------------------------------------------------

#[test]
fn qdrv_profiles_parse_and_classify() {
    let sil = QProfile::from_str(&read("profiles/silicon_gen9.qprf")).unwrap();
    assert_eq!(sil.substrate, Substrate::Silicon);
    assert!(!sil.is_qpu());
    let rub = QProfile::from_str(&read("profiles/qpu_rubidium_tweezers.qprf")).unwrap();
    assert_eq!((rub.substrate, rub.coherence_ns), (Substrate::Rubidium, 6400));
    let pho = QProfile::from_str(&read("profiles/qpu_photonic.qprf")).unwrap();
    assert_eq!((pho.substrate, pho.coherence_ns), (Substrate::Photonic, 2200));
    let cry = QProfile::from_str(&read("profiles/qpu_cryogenic.qprf")).unwrap();
    assert_eq!(cry.substrate, Substrate::Cryogenic);
    assert_eq!(cry.mobility, Mobility::FixedLattice);
    assert!(cry.coherence_ns >= 50000);
    assert_eq!(DType::Ci8.tile_bytes(), 8192);
    assert_eq!(DType::Cfp16.tile_bytes(), 8192);
    assert_eq!(DType::from_code(5), Some(DType::Ci8));
    assert_eq!(DType::from_code(6), Some(DType::Cfp16));
}
