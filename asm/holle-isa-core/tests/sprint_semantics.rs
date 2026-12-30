//! Sprint P0/P1 — endurecimiento semántico de Othila 64:
//! contrato NoC (W2010), peor caso QPU en bucles (E2005), multi-diagnóstico
//! con rangos reales, ScalarTy/casts/formas de tensor y mapa de fuentes.

use std::fs;
use std::path::PathBuf;

use holle_isa_core::assembler::parse_image;
use holle_isa_core::diag::Diagnostics;
use holle_isa_core::othila_compiler::{
    check_othila, compile_othila_to_hisa, compile_othila_to_hisa_diags,
    compile_othila_to_image_diags, inspect_othila, verify_othila, E_OTH_COHERENCE,
    E_OTH_PRIVILEGE, E_OTH_SRAM_OVERFLOW, E_OTH_SYNTAX, E_OTH_TYPE, EMPTY_HOVER_INFO,
    OTH_NOC_FRAME_BYTES, OTH_NOC_TAG_ADDR, W_OTH_NOC_CONTRACT,
};
use holle_isa_core::qprofile::QProfile;
use holle_isa_core::vm::{init_in_place, Vm};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent().unwrap().parent().unwrap().to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel))
        .unwrap_or_else(|e| panic!("no se pudo leer {}: {}", rel, e))
}

fn profile(rel: &str) -> QProfile {
    QProfile::from_str(&read(rel)).unwrap()
}

fn new_vm(p: QProfile) -> Box<Vm> {
    let mut b = Box::<Vm>::new_uninit();
    unsafe {
        init_in_place(b.as_mut_ptr(), p);
        b.assume_init()
    }
}

// ---------------------------------------------------------------------------
// 1. Contrato NoC: trama de 128 B, W2010 estructurado y tag en SRAM
// ---------------------------------------------------------------------------

#[test]
fn noc_contract_w2010_range_help_and_tag_preserved() {
    let src = read("tests/neural_net_c0.oth");
    let p = QProfile::silicon_gen9();
    assert_eq!(OTH_NOC_FRAME_BYTES, 128);

    let mut hisa = vec![0u8; 512 * 1024];
    let mut ds = Diagnostics::new();
    let rep = compile_othila_to_hisa_diags(&src, &p, &mut hisa, &mut ds)
        .expect("W2010 es advertencia, no debe impedir compilar");
    assert_eq!(rep.instructions, 16);
    assert!(ds.has_warnings(), "debe emitirse W2010 para tensor .i4 de 2048 B");
    assert_eq!(ds.error_count(), 0);
    let w = (0..ds.len)
        .map(|i| ds.items[i])
        .find(|d| d.code == W_OTH_NOC_CONTRACT)
        .expect("diagnóstico W2010 presente");
    assert!(w.is_warning());
    assert_eq!(w.code, 2010);
    assert_eq!(w.line, 24, "rango sobre la sentencia noc::send");
    assert_eq!(w.end_line, w.line);
    assert!(w.end_column > w.column, "rango real, no una sola columna");
    assert!(w.message().contains("2048 B"), "{}", w.message());
    assert!(w.message().contains("128 B"), "{}", w.message());
    assert!(w.help().contains("0x32000"), "{}", w.help());
    assert!(w.help().contains("tag"), "{}", w.help());

    // La API previa ignora advertencias y sigue compilando sin cambios.
    let mut hisa2 = vec![0u8; 512 * 1024];
    assert!(compile_othila_to_hisa(&src, &p, &mut hisa2).is_ok());

    // `check_othila` expone la advertencia sin errores.
    let cs = check_othila(&src, &p);
    assert_eq!(cs.error_count(), 0);
    assert!(cs.warning_count() >= 1);
    assert!((0..cs.len).any(|i| cs.items[i].code == W_OTH_NOC_CONTRACT));

    // El tag viaja como metadato SRAM en 0x32000..0x32008; la trama NoC
    // copia exactamente la ventana de 128 B y no incrusta el tag.
    let mut hisa3 = vec![0u8; 512 * 1024];
    let mut image = vec![0u8; 2 * 1024 * 1024];
    let mut ds2 = Diagnostics::new();
    let crep = compile_othila_to_image_diags(&src, &p, 0, &mut hisa3, &mut image, &mut ds2)
        .expect("compila imagen con advertencia NoC");
    assert!(ds2.has_warnings());
    image.truncate(crep.image_bytes as usize);
    let img = parse_image(&image).expect("imagen válida");
    let mut vm = new_vm(p);
    vm.load_image_ref(&img, 0).expect("carga");
    vm.run_cluster(0, 4096).expect("sin trap");
    let c = &vm.clusters[0];
    assert_eq!(c.noc_last_frame[..], c.mem[0x30000..0x30080]);
    assert_eq!(c.noc_last_len, 0);
    let tag = u64::from_le_bytes(
        c.mem[OTH_NOC_TAG_ADDR as usize..OTH_NOC_TAG_ADDR as usize + 8]
            .try_into().unwrap(),
    );
    assert_eq!(tag, 0x21);
}

// ---------------------------------------------------------------------------
// 2. Peor caso de bucles QPU: ciclos y qpu_ns multiplicados por iteraciones
// ---------------------------------------------------------------------------

#[test]
fn e2005_loop_qpu_worst_case_and_budget_multiplier() {
    let tight = profile("profiles/qpu_rubidium_tight.qprf");
    let normal = profile("profiles/qpu_rubidium_tweezers.qprf");

    let make = |n: u32| format!(
        "#![cluster(3)]\nfn main() {{\n    for i in 0..{} {{\n        qpu::topo(0);\n        qpu::gate(\"rx\", 0, 1571);\n    }}\n    return;\n}}\n",
        n);
    // Cuerpo = topo 420 ns + rx (3 nativas × 120 ns = 360 ns) = 780 ns.
    let src3 = make(3);
    let ds = check_othila(&src3, &tight);
    let e = (0..ds.len).map(|i| ds.items[i])
        .find(|d| d.code == E_OTH_COHERENCE)
        .expect("E2005 por peor caso 3×780 = 2340 ns > 1000 ns");
    assert!(e.is_error());
    assert!(e.message().contains("1000"), "{}", e.message());
    assert!(e.message().contains("2340"), "{}", e.message());
    assert!(e.message().contains("disponible"), "{}", e.message());
    assert!(e.message().contains("peor caso"), "{}", e.message());
    assert!(!e.help().is_empty());
    assert!(e.end_line >= e.line);
    let err = verify_othila(&src3, &tight).expect_err("verify rechaza el bucle");
    assert_eq!(err.code, E_OTH_COHERENCE);

    // 2 iteraciones: 1560 ns > 1000 ns.
    let ds2 = check_othila(&make(2), &tight);
    assert!((0..ds2.len).any(|i| ds2.items[i].code == E_OTH_COHERENCE));

    // 1 iteración cabe: qpu_ns = 780 exactamente.
    let mut b1 = vec![0u8; 128 * 1024];
    let r1 = compile_othila_to_hisa(&make(1), &tight, &mut b1).expect("1 iteración cabe");
    assert_eq!(r1.qpu_ns, 780);

    // Perfil normal (6400 ns): 3 iteraciones caben y multiplican el presupuesto.
    let mut b3 = vec![0u8; 128 * 1024];
    let r3 = compile_othila_to_hisa(&make(3), &normal, &mut b3).expect("3 iteraciones caben");
    assert_eq!(r3.qpu_ns, 3 * 780);
    assert!(r3.qpu_ns <= normal.coherence_ns);

    // Peor caso de ciclos exacto en un bucle sin QPU: se compara con la VM.
    let loop_src = "#![cluster(0)]\nfn main() {\n    for i in 0..4 {\n        let x = hw::telem_read();\n    }\n    return;\n}\n";
    let p = QProfile::silicon_gen9();
    let mut hisa = vec![0u8; 256 * 1024];
    let mut image = vec![0u8; 2 * 1024 * 1024];
    let mut ds = Diagnostics::new();
    let rep = compile_othila_to_image_diags(loop_src, &p, 0, &mut hisa, &mut image, &mut ds)
        .expect("bucle válido");
    // 4 iteraciones deben superar holgadamente el coste de una sola pasada.
    assert!(rep.hisa.est_cycles > 4 * 8, "ciclos acumulados={}", rep.hisa.est_cycles);
    image.truncate(rep.image_bytes as usize);
    let img = parse_image(&image).unwrap();
    let mut vm = new_vm(p);
    vm.load_image_ref(&img, 0).unwrap();
    vm.run_cluster(0, 4096).unwrap();
    assert_eq!(vm.clusters[0].cycles, rep.hisa.est_cycles,
        "el peor caso del bucle debe coincidir con los ciclos ejecutados");
}

// ---------------------------------------------------------------------------
// 3. Multi-diagnóstico con rangos reales y recuperación por sentencia
// ---------------------------------------------------------------------------

#[test]
fn multiple_diagnostics_real_ranges_and_syntax_recovery() {
    let p = QProfile::silicon_gen9();
    let src = "#![cluster(0)]\nfn main() {\n    let x: u8 = 300;\n    let y: i8 = 200;\n    mmu::seal(0x10000);\n    return;\n}\n";
    let ds = check_othila(src, &p);
    assert!(ds.error_count() >= 3, "errores={}", ds.error_count());
    let mut lines = Vec::new();
    for i in 0..ds.len {
        let d = ds.items[i];
        if !d.is_error() { continue; }
        assert!((2001..=2007).contains(&d.code), "código {}", d.code);
        assert!(d.line >= 1 && d.column >= 1);
        assert!(d.end_line >= d.line);
        if d.end_line == d.line { assert!(d.end_column > d.column, "rango {:?}", d); }
        assert!(!d.message().is_empty());
        assert!(!d.help().is_empty(), "falta help en {:?}", d);
        lines.push(d.line);
    }
    lines.sort();
    lines.dedup();
    assert!(lines.len() >= 3, "diagnósticos en sentencias distintas: {:?}", lines);
    assert!((0..ds.len).any(|i| ds.items[i].code == E_OTH_TYPE));
    assert!((0..ds.len).any(|i| ds.items[i].code == E_OTH_PRIVILEGE));

    // Recuperación sintáctica a nivel de sentencia (`;`) y luego semántica.
    let syn = "#![cluster(0)]\nfn main() {\n    let x = ;\n    let y: u8 = 300;\n    basura aqui;\n    mmu::seal(0x10000);\n    return;\n}\n";
    let ds = check_othila(syn, &p);
    assert!((0..ds.len).any(|i| ds.items[i].code == E_OTH_SYNTAX), "falta E2001");
    assert!((0..ds.len).any(|i| ds.items[i].code == E_OTH_TYPE), "falta E2002 tras recuperar");
    assert!((0..ds.len).any(|i| ds.items[i].code == E_OTH_PRIVILEGE), "falta E2003 tras recuperar");
    assert!(ds.error_count() >= 3, "errores sintácticos/semánticos={}", ds.error_count());
}

// ---------------------------------------------------------------------------
// 4. ScalarTy, rangos, casts `as`, inferencia y formas Tensor 64x64
// ---------------------------------------------------------------------------

#[test]
fn scalar_types_casts_inference_and_tensor_shape() {
    let p = QProfile::silicon_gen9();

    // Casts constantes plegados, includo entre variables inmutables, e inferencia.
    let good = "\
#![cluster(0)]
const LIM: u8 = 200;
static W: Tensor<i8, 64, 64>;
fn main() {
    let a = 300 as u8;
    let b: i8 = 200 as i8;
    let c = a as u16;
    let d: u16 = -1 as i16 as u16;
    let e = 5;
    let f = e + 2;
    let g: i64 = LIM as i64;
    return;
}
";
    let ds = check_othila(good, &p);
    assert_eq!(ds.error_count(), 0, "errores inesperados: {:?}",
        (0..ds.len).map(|i| (ds.items[i].code, ds.items[i].message())).collect::<Vec<_>>());
    let mut hisa = vec![0u8; 256 * 1024];
    let text = String::from_utf8({
        let r = compile_othila_to_hisa(good, &p, &mut hisa).expect("compila casts");
        hisa.truncate(r.hisa_bytes as usize);
        hisa
    }).unwrap();
    // 300 as u8 = 44; 200 as i8 = -56 (se emite 0 - 56).
    assert!(text.contains("#44"), "{}", text);
    assert!(text.contains("#56"), "{}", text);

    // Rango en let: E2002 con tipo esperado y recibido.
    let bad = "#![cluster(0)]\nfn main() {\n    let x: u8 = 300;\n    return;\n}\n";
    let ds = check_othila(bad, &p);
    let e = (0..ds.len).map(|i| ds.items[i])
        .find(|d| d.code == E_OTH_TYPE).expect("E2002");
    assert!(e.message().contains("esperado"), "{}", e.message());
    assert!(e.message().contains("recibido"), "{}", e.message());
    assert!(e.message().contains("u8"), "{}", e.message());
    assert!(e.message().contains("0..255"), "{}", e.message());
    assert!(e.message().contains("300"), "{}", e.message());
    assert!(e.help().contains("cast"), "{}", e.help());

    // Rango en const tipada y en asignación.
    let bad_const = "#![cluster(0)]\nconst C: i8 = -200;\nfn main() { return; }\n";
    let ds = check_othila(bad_const, &p);
    assert!((0..ds.len).any(|i| ds.items[i].code == E_OTH_TYPE));

    let bad_assign = "#![cluster(0)]\nfn main() {\n    let x: u8 = 5;\n    x = 300;\n    return;\n}\n";
    let ds = check_othila(bad_assign, &p);
    assert!((0..ds.len).any(|i| ds.items[i].code == E_OTH_TYPE));

    // Forma física estricta Tensor<dtype, 64, 64>.
    let bad_shape = "#![cluster(0)]\nstatic W: Tensor<i8, 32, 32> = fill(1);\nfn main() { return; }\n";
    let ds = check_othila(bad_shape, &p);
    let e = (0..ds.len).map(|i| ds.items[i])
        .find(|d| d.code == E_OTH_SRAM_OVERFLOW).expect("E2004 de forma");
    assert!(e.message().contains("64x64"), "{}", e.message());
    assert!(e.help().contains("64x64"), "{}", e.help());
    assert_eq!(verify_othila(bad_shape, &p).unwrap_err().code, E_OTH_SRAM_OVERFLOW);

    let bad_shape2 = "#![cluster(0)]\nstatic W: Tensor<i4, 64, 32>;\nfn main() { return; }\n";
    assert!(check_othila(bad_shape2, &p).error_count() >= 1);

    // Inferencia sin tipo sigue funcionando.
    let inferred = "#![cluster(0)]\nfn main() {\n    let x = 5;\n    let y = x + 2;\n    if y == 7 { let z = y; }\n    return;\n}\n";
    assert_eq!(check_othila(inferred, &p).error_count(), 0);
}

// ---------------------------------------------------------------------------
// 5. Anotaciones ;@oth en .hisa y mapa de fuentes para hover/CLI
// ---------------------------------------------------------------------------

#[test]
fn hisa_source_annotations_and_inspect_map() {
    let p = QProfile::silicon_gen9();
    let src = "#![cluster(0)]\nfn main() {\n    let a: u8 = 5;\n    for i in 0..2 {\n        let b = a + i;\n    }\n    return;\n}\n";
    let mut hisa = vec![0u8; 256 * 1024];
    let r = compile_othila_to_hisa(src, &p, &mut hisa).expect("compila");
    let text = std::str::from_utf8(&hisa[..r.hisa_bytes as usize]).unwrap();
    let ann: Vec<&str> = text.lines().filter(|l| l.starts_with(";@oth ")).collect();
    assert!(ann.len() >= 4, "anotaciones: {:?}", ann);
    assert!(ann.iter().any(|l| l.starts_with(";@oth 3:5-3:19 let a")), "{:?}", ann);
    assert!(ann.iter().any(|l| l.starts_with(";@oth 4:5-") && l.ends_with("for i")), "{:?}", ann);
    assert!(ann.iter().any(|l| l.contains("return")), "{:?}", ann);
    // La anotación precede a las instrucciones generadas del bloque.
    let first_ann = text.find(";@oth 3:5-").unwrap();
    let first_code = text.find(".org 0x00180000").unwrap();
    assert!(first_ann > first_code);
    let after = &text[first_ann..];
    let instr_after = after.lines().skip(1).find(|l| !l.trim().is_empty() && !l.trim().starts_with(';')).unwrap();
    assert!(instr_after.contains("mov"), "instrucción tras anotación: {}", instr_after);

    // Mapa de fuentes: línea origen, tipo inferido y ciclos estimados.
    let mut notes = [EMPTY_HOVER_INFO; 256];
    let n = inspect_othila(src, &p, &mut notes).expect("mapa de fuentes");
    assert!(n >= 4);
    let a_note = (0..n).map(|i| notes[i]).find(|x| x.line == 3).expect("nota de let a");
    assert_eq!(a_note.ty(), "u8");
    assert_eq!(a_note.kind(), "let a");
    assert!(a_note.col == 5 && a_note.end_line == 3 && a_note.end_col == 19);
    assert!(a_note.cycles >= 1);
    let for_note = (0..n).map(|i| notes[i]).find(|x| x.kind() == "for i").expect("nota de for");
    assert!(for_note.cycles > 0);
    assert_eq!(for_note.end_line, 6);
}
