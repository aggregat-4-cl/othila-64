//! Pruebas de integración del Hito 4: compilador Othila 64 (Hipatia 64),
//! plantillas prelude, asignación SRAM, privilegios C3, coherencia QPU,
//! generación `.hisa`/`.himg` y ejecución en la VM Hölle.

use std::fs;
use std::path::PathBuf;

use holle_isa_core::assembler::parse_image;
use holle_isa_core::isa::{decode, DType, Opcode};
use holle_isa_core::othila_compiler::{
    compile_othila_to_hisa, compile_othila_to_image, othila_code_name, verify_othila,
    E_OTH_COHERENCE, E_OTH_PRIVILEGE, E_OTH_SRAM_OVERFLOW, OTH_DATA_BASE,
};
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

fn new_vm(profile: QProfile) -> Box<Vm> {
    let mut b = Box::<Vm>::new_uninit();
    unsafe {
        init_in_place(b.as_mut_ptr(), profile);
        b.assume_init()
    }
}

fn compile(src: &str, profile: &QProfile, opt: u8)
    -> (String, Vec<u8>, holle_isa_core::othila_compiler::CompileReport)
{
    let mut hisa = vec![0u8; 512 * 1024];
    let mut image = vec![0u8; 2 * 1024 * 1024];
    let rep = compile_othila_to_image(src, profile, opt, &mut hisa, &mut image)
        .unwrap_or_else(|d| panic!("diagnóstico {}:{}: E{:04} ({}): {}",
            d.line, d.column, d.code, othila_code_name(d.code), d.message()));
    hisa.truncate(rep.hisa.hisa_bytes as usize);
    image.truncate(rep.image_bytes as usize);
    let text = String::from_utf8(hisa).expect(".hisa debe ser UTF-8");
    (text, image, rep)
}

fn diag_code(src: &str, profile: &QProfile) -> u16 {
    verify_othila(src, profile).err()
        .unwrap_or_else(|| panic!("se esperaba error de compilación")).code
}

fn run_image(image: &[u8], profile: QProfile, cluster: u8, inject_anomaly: bool) -> Box<Vm> {
    let img = parse_image(image).expect("imagen .himg válida");
    let mut vm = new_vm(profile);
    vm.set_inject_anomaly(inject_anomaly);
    vm.load_image_ref(&img, cluster).expect("carga de imagen");
    let res = vm.run_cluster(cluster, 4096);
    assert!(res.is_ok(), "trap inesperado: {:?}", vm.trap());
    assert!(vm.clusters[cluster as usize].halted, "el clúster debe detenerse");
    assert_eq!(vm.trap(), None);
    vm
}

// ---------------------------------------------------------------------------
// 1. Red neuronal C0: MLP .i4 fusionado, .hisa/.himg y ejecución VM
// ---------------------------------------------------------------------------

#[test]
fn neural_net_c0_compiles_to_hisa_himg_and_runs() {
    let src = read("tests/neural_net_c0.oth");
    let profile = QProfile::silicon_gen9();

    let mut hisa_buf = vec![0u8; 512 * 1024];
    let hr = compile_othila_to_hisa(&src, &profile, &mut hisa_buf).expect("compila .hisa");
    let hisa_text = core::str::from_utf8(&hisa_buf[..hr.hisa_bytes as usize]).unwrap();
    assert_eq!(hr.cluster, 0);
    assert_eq!(hr.fusions, 2, "dos capas fusionadas en sys.fused");
    assert_eq!(hr.weight_bytes, 4096, "dos pesos .i4 de 2048 B");
    assert_eq!(hr.barriers, 2, "barrera de memoria NoC + sync.noc final");
    assert_eq!(hr.sram_used, 0x0018_0080);
    assert_eq!(hr.est_cycles, 236);
    assert_eq!(hr.qpu_ns, 0);
    assert!(hisa_text.contains(".org 0x00010000"));
    assert!(hisa_text.contains(".org 0x00180000"));
    assert!(hisa_text.contains("sys.fused.i4.relu.rms T4, T2, T0"));
    assert!(hisa_text.contains("sys.fused.i4.relu T1, T3, T4"));
    assert!(hisa_text.contains("mmu") == false);
    assert!(hisa_text.contains("noc.tx C1, [SP7, #0x30000]"));
    assert!(hisa_text.contains("sync.mem"));
    assert!(hisa_text.contains("sync.noc"));
    assert_eq!(hisa_text.lines().filter(|l| l.starts_with(".i4row ")).count(), 128);
    // Las plantillas prelude no añaden código que no se invoque.
    assert!(hisa_text.contains("tload.i4 T0, [SP7, #0x28000]"));

    let (_, image, rep) = compile(&src, &profile, 0);
    assert_eq!(rep.hisa.instructions, 16);
    assert_eq!(rep.image_words, 16);
    assert_eq!(rep.entry_pc, 0x0018_0000);
    assert_eq!(rep.weight_bytes, 4096);
    let img = parse_image(&image).unwrap();
    assert_eq!(img.weight_addr, OTH_DATA_BASE as u64);
    assert_eq!(img.weight_len, 4096);
    let mut fused = 0;
    let mut tload = 0;
    let mut noc = 0;
    for i in 0..img.code_words as usize {
        let w = decode(img.word(i).unwrap()).unwrap();
        match w.opcode.unwrap() {
            Opcode::SysFused => {
                fused += 1;
                assert_eq!(w.dtype, DType::I4);
            }
            Opcode::SysMmul => panic!("no debe emitirse sys.mmul sin epílogo"),
            Opcode::Tload => tload += 1,
            Opcode::NocTx => {
                noc += 1;
                assert_eq!(w.dst, 0x31, "destino C1");
            }
            _ => {}
        }
    }
    assert_eq!(fused, 2);
    assert_eq!(tload, 3);
    assert_eq!(noc, 1);

    let vm = run_image(&image, profile, 0, false);
    let c = &vm.clusters[0];
    assert_eq!(c.noc_tx_count, 1);
    assert_eq!(c.noc_last_dest, 1);
    // La trama de 128 B viajó desde el buffer NoC; sync.noc cierra la espera.
    assert_eq!(&c.noc_last_frame[..], &c.mem[0x30000..0x30080]);
    assert_eq!(c.noc_last_len, 0);
    // El tag de la primitiva noc::send reside en el metadato adyacente de la trama.
    let tag = u64::from_le_bytes(c.mem[0x32000..0x32008].try_into().unwrap());
    assert_eq!(tag, 0x21);
    assert_eq!(c.cycles, hr.est_cycles);
}

// ---------------------------------------------------------------------------
// 2. Propiocepción C3: sellos MMU, privilegio, anomalía y aislamiento
// ---------------------------------------------------------------------------

#[test]
fn propioception_c3_seals_privileges_and_anomaly() {
    let src = read("tests/propioception_c3.oth");
    let profile = QProfile::silicon_gen9();
    let (hisa, image, rep) = compile(&src, &profile, 0);
    assert_eq!(rep.hisa.cluster, 3);
    assert_eq!(rep.hisa.fusions, 1);
    assert!(hisa.contains("mmu.seal [SP7, #0x10000], R0"));
    assert!(hisa.contains("mmu.seal [SP7, #0x100000], R0"));
    assert!(hisa.contains("krn.act.if T1, R0, L4"));
    assert!(hisa.contains("noc.tx C0, [SP7, #0x30000]"));

    // Sin anomalía: sella pesos, no aísla ni transmite.
    let vm = run_image(&image, profile, 3, false);
    let c = &vm.clusters[3];
    assert_eq!(c.pages[1], PagePerm::Sealed);
    assert_eq!(c.pages[16], PagePerm::Free);
    assert_eq!(c.noc_tx_count, 0);
    assert_eq!(c.pages[24], PagePerm::Sealed);

    // Con --inject-anomaly: el kernel supera el umbral y aísla la página 16.
    let vm = run_image(&image, profile, 3, true);
    let c = &vm.clusters[3];
    assert_eq!(c.pages[16], PagePerm::Isolated);
    assert_eq!(c.noc_tx_count, 1);
    assert_eq!(c.noc_last_dest, 0);
    let tag = u64::from_le_bytes(c.mem[0x32000..0x32008].try_into().unwrap());
    assert_eq!(tag, 0x33);

    // Privilegio: mmu::seal/clk::gate fuera de C3 son error de compilación E2003.
    let bad_seal = "#![cluster(0)]\nfn main() { mmu::seal(0x10000); return; }\n";
    assert_eq!(diag_code(bad_seal, &profile), E_OTH_PRIVILEGE);
    let bad_clk = "#![cluster(2)]\nfn main() { clk::gate(C0, 3); return; }\n";
    assert_eq!(diag_code(bad_clk, &profile), E_OTH_PRIVILEGE);
    let ok_clk = "#![cluster(3)]\nfn main() { clk::gate(C0, 3); return; }\n";
    assert_eq!(verify_othila(ok_clk, &profile).err(), None);

    // Página no constante: se carga en SP6 y se valida en runtime.
    let dyn_page = "#![cluster(3)]\nfn main() { let p = 0x10000; mmu::seal(p, 2); return; }\n";
    let (hisa, image, _) = compile(dyn_page, &profile, 0);
    assert!(hisa.contains("mov SP6, R0"));
    assert!(hisa.contains("mmu.seal [SP6, #0], R1"));
    let vm = run_image(&image, profile, 3, false);
    assert_eq!(vm.clusters[3].pages[1], PagePerm::Isolated);
}

// ---------------------------------------------------------------------------
// 3. Híbrido bio/geo/cuántico y preludes sin overhead
// ---------------------------------------------------------------------------

#[test]
fn hybrid_bio_quantum_and_lazy_preludes() {
    let src = read("tests/hybrid_bio_quantum.oth");
    let profile = QProfile::silicon_gen9();
    let (hisa, image, rep) = compile(&src, &profile, 0);
    assert_eq!(rep.hisa.cluster, 0);
    assert_eq!(rep.hisa.fusions, 0);
    assert_eq!(rep.hisa.qpu_ns, 0);
    for needle in [
        "math.fft.cfp16", "math.cordic.cfp16", "geo.pyth.norm", "geo.pyth.dist",
        "geo.vec.cross", "geo.quad ACC0", "bio.align.i8", "noc.tx C1",
    ] {
        assert!(hisa.contains(needle), "falta {} en .hisa", needle);
    }
    assert!(hisa.contains("tload.i4 T0, [SP7, #0x28000]"));
    assert!(hisa.contains("tload.i4 T2, [SP7, #0x10000]"));
    assert!(hisa.contains("tload.i4 T3, [SP7, #0x10800]"));

    let vm = run_image(&image, profile, 0, false);
    let c = &vm.clusters[0];
    assert_eq!(c.noc_tx_count, 1);
    assert_eq!(c.noc_last_dest, 1);
    assert!(c.acc[0].re[0] > 0.0);
    assert_eq!(c.cycles, rep.hisa.est_cycles);
    let tag = u64::from_le_bytes(c.mem[0x32000..0x32008].try_into().unwrap());
    assert_eq!(tag, 0x44);

    // Plantilla importada y no usada: cero bytes de pesos y mismo código que
    // un main vacío; las funciones prelude sólo se inlinean al invocarlas.
    let plain = "#![cluster(0)]\nfn main() { return; }\n";
    let unused = "#![cluster(0)]\nuse prelude::neural_blocks;\nuse prelude::geo_quantum;\nfn main() { return; }\n";
    let r0 = compile_othila_to_hisa(plain, &profile, &mut vec![0u8; 64 * 1024]).unwrap();
    let mut b = vec![0u8; 64 * 1024];
    let r1 = compile_othila_to_hisa(unused, &profile, &mut b).unwrap();
    assert_eq!(r0, r1);
    assert_eq!(r1.weight_bytes, 0);
    assert_eq!(r1.fusions, 0);

    // `use prelude::*` importa ambas plantillas y permite invocarlas.
    let star = "#![cluster(0)]\nuse prelude::*;\nstatic W: Tensor<i4, 64, 64> = fill(1);\nfn main() { let x = hw::telem_read(); let y = dense_i4(W, x); let z = bloch_norm(y); return; }\n";
    // dense_i4 devuelve Tensor<i4>; bloch_norm exige Tensor<cfp16>, por lo que
    // esta llamada debe detectarse como error de tipo.
    assert_eq!(diag_code(star, &profile), 2002);
    let star_ok = "#![cluster(0)]\nuse prelude::*;\nstatic W: Tensor<i4, 64, 64> = fill(1);\nfn main() { let x = hw::telem_read(); let y = dense_i4(W, x); return; }\n";
    let mut b = vec![0u8; 64 * 1024];
    let r = compile_othila_to_hisa(star_ok, &profile, &mut b).unwrap();
    assert_eq!(r.fusions, 1);
    assert_eq!(r.weight_bytes, 2048);
}

// ---------------------------------------------------------------------------
// 4. Diagnósticos: overflow SRAM 2 MiB y presupuesto COHERENCE_NS
// ---------------------------------------------------------------------------

#[test]
fn diagnostics_sram_overflow_and_coherence() {
    let profile = QProfile::silicon_gen9();
    // 33 pesos .i4 de 2048 B exceden la sección máxima de 64 KiB.
    let mut wsrc = String::from("#![cluster(0)]\n");
    for i in 0..33 {
        wsrc.push_str(&format!("#[sram(RO_WEIGHTS)] static W{}: Tensor<i4, 64, 64>;\n", i));
    }
    wsrc.push_str("fn main() { return; }\n");
    assert_eq!(diag_code(&wsrc, &profile), E_OTH_SRAM_OVERFLOW);

    // 161 tensores .cfp16 de 8192 B en SCRATCH exceden la SRAM de 2 MiB
    // antes de la ventana de código.
    let mut ssrc = String::from("#![cluster(0)]\n");
    for i in 0..161 {
        ssrc.push_str(&format!("#[sram(SCRATCH)] static S{}: Tensor<cfp16, 64, 64>;\n", i));
    }
    ssrc.push_str("fn main() { return; }\n");
    assert_eq!(diag_code(&ssrc, &profile), E_OTH_SRAM_OVERFLOW);

    // QPU: ventana válida con perfil normal y exceso con perfil tight.
    let qpu_src = "#![cluster(3)]\nfn main() {\n qpu::topo(0);\n qpu::gate(\"rx\", 0, 1571);\n qpu::gate(\"rx\", 0, 1571);\n return;\n}\n";
    let tight = QProfile::from_str(&read("profiles/qpu_rubidium_tight.qprf")).unwrap();
    let normal = QProfile::from_str(&read("profiles/qpu_rubidium_tweezers.qprf")).unwrap();
    assert_eq!(diag_code(qpu_src, &tight), E_OTH_COHERENCE);
    let mut b = vec![0u8; 128 * 1024];
    let r = compile_othila_to_hisa(qpu_src, &normal, &mut b).unwrap();
    assert_eq!(r.qpu_ns, 420 + 360 + 360);
    assert_eq!(r.cluster, 3);

    // qpu::gate con parámetros no constantes se rechaza en compilación.
    let dyn_gate = "#![cluster(3)]\nfn main() { let q = 0; qpu::topo(0); qpu::gate(\"h\", q); return; }\n";
    assert_eq!(diag_code(dyn_gate, &normal), 2002);

    // Programa QPU válido: se ejecuta en la VM y cierra la ventana con qpu.sync.
    let full = "#![cluster(3)]\nfn main() {\n qpu::topo(0);\n qpu::gate(\"h\", 0);\n qpu::gate(\"cnot\", 0, 1);\n let m = qpu::meas(1);\n return;\n}\n";
    let (hisa, image, rep) = compile(full, &normal, 0);
    assert!(hisa.contains("qpu.topo"));
    assert!(hisa.contains("qpu.gate.h Q0"));
    assert!(hisa.contains("qpu.gate.cnot Q0, Q1"));
    assert!(hisa.contains("qpu.meas T0, R0"));
    assert!(hisa.contains("qpu.sync"));
    assert!(rep.hisa.qpu_ns > 0 && rep.hisa.qpu_ns <= normal.coherence_ns);
    let vm = run_image(&image, normal, 3, false);
    assert_eq!(vm.qpu.measurements, 1);
    assert!(vm.qpu.gates >= 2);
    assert!(vm.qpu.elapsed_ns <= normal.coherence_ns);

    // Perfil sin QPU: las primitivas qpu:: no están soportadas.
    assert_eq!(diag_code(full, &profile), 2007);
}

// ---------------------------------------------------------------------------
// 5. Lenguaje: const, for, if/else, aritmética escalar y hw::bios_mask
// ---------------------------------------------------------------------------

#[test]
fn language_control_flow_const_and_bios_mask() {
    let src = "#![cluster(0)]\nconst N = 3;\nfn main() {\n    let acc = 0;\n    for i in 0..N {\n        acc = acc + i;\n    }\n    if acc == 3 {\n        noc::send(C1, hw::telem_read(), 0x55);\n    } else {\n        return;\n    }\n    noc::wait();\n    let bios = hw::bios_mask();\n    return;\n}\n";
    let profile = QProfile::silicon_gen9();
    let (hisa, image, rep) = compile(src, &profile, 0);
    assert!(hisa.contains("L1:"));
    assert!(hisa.contains("cmp R1, #3"));
    assert!(hisa.contains("beq L2"));
    assert!(hisa.contains("jmp L1"));
    assert!(hisa.contains("telem.rd [SP7, #0x28000], R0"));
    assert!(hisa.contains("ld64 R1, [SP7, #0x28000]"));
    assert!(hisa.contains("noc.tx C1, [SP7, #0x30000]"));
    assert_eq!(rep.hisa.barriers, 2);
    let vm = run_image(&image, profile, 0, false);
    let c = &vm.clusters[0];
    assert_eq!(c.noc_tx_count, 1);
    assert_eq!(c.noc_last_dest, 1);
    let tag = u64::from_le_bytes(c.mem[0x32000..0x32008].try_into().unwrap());
    assert_eq!(tag, 0x55);
    assert!(c.halted);
}
