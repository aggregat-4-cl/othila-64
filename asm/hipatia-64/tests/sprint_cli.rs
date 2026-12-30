//! Pruebas CLI del Sprint P0/P1: `check`, `--diagnostics=json` y `run --trace`.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent().unwrap().parent().unwrap().to_path_buf()
}

fn tmp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("hipatia64-sprint-{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn bin() -> &'static str { env!("CARGO_BIN_EXE_hipatia-64") }

#[test]
fn check_reports_json_and_text_multi_diagnostics_and_warnings() {
    let d = tmp_dir("check");
    let bad = d.join("multi.oth");
    fs::write(&bad, "#![cluster(0)]\nfn main() {\n    let x: u8 = 300;\n    let y: i8 = 200;\n    mmu::seal(0x10000);\n    return;\n}\n").unwrap();

    // check --diagnostics=json: array JSON puro, varios diagnósticos con rango.
    let o = Command::new(bin())
        .arg("check").arg(&bad).arg("--diagnostics=json")
        .output().unwrap();
    assert!(!o.status.success(), "check debe fallar con errores");
    let out = String::from_utf8(o.stdout).unwrap();
    let trimmed = out.trim();
    assert!(trimmed.starts_with('[') && trimmed.ends_with(']'), "{}", out);
    assert!(out.matches("\"code\":2002").count() >= 2, "{}", out);
    assert!(out.contains("\"code\":2003"), "{}", out);
    assert!(out.contains("\"code_name\":\"E2002\""), "{}", out);
    assert!(out.contains("\"severity\":1"), "{}", out);
    assert!(out.contains("\"range\":{\"start\":{\"line\":2,\"character\":4}"), "{}", out);
    assert!(out.contains("\"end\":{\"line\":2,\"character\":20}"), "{}", out);
    assert!(out.contains("\"help\":\"ajusta el valor"), "{}", out);

    // check en texto: códigos, rangos, ayuda y resumen.
    let o = Command::new(bin()).arg("check").arg(&bad).output().unwrap();
    assert!(!o.status.success());
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("E2002"), "{}", out);
    assert!(out.contains("E2003"), "{}", out);
    assert!(out.contains("[rango 3:5-3:20]"), "{}", out);
    assert!(out.contains("ayuda:"), "{}", out);
    assert!(out.contains("check FAIL"), "{}", out);

    // Archivo válido: check OK sin binarios.
    let good = d.join("good.oth");
    fs::write(&good, "#![cluster(0)]\nfn main() {\n    let x: u8 = 5;\n    return;\n}\n").unwrap();
    let o = Command::new(bin()).arg("check").arg(&good).output().unwrap();
    assert!(o.status.success(), "stdout={} stderr={}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("check OK"), "{}", out);
    assert!(out.contains("errores=0"), "{}", out);

    // W2010 en check --diagnostics=json: advertencia (severity 2), exit 0.
    let neural = root().join("tests/neural_net_c0.oth");
    let o = Command::new(bin())
        .arg("check").arg(&neural).arg("--diagnostics=json")
        .output().unwrap();
    assert!(o.status.success(), "stdout={} stderr={}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("\"code\":2010"), "{}", out);
    assert!(out.contains("\"code_name\":\"W2010\""), "{}", out);
    assert!(out.contains("\"severity\":2"), "{}", out);
    assert!(out.contains("2048 B"), "{}", out);
    assert!(out.contains("0x32000"), "{}", out);

    // E2005 en peor caso de bucle QPU con perfil tight.
    let loopf = d.join("qpu_loop.oth");
    fs::write(&loopf, "#![cluster(3)]\nfn main() {\n    for i in 0..3 {\n        qpu::topo(0);\n        qpu::gate(\"rx\", 0, 1571);\n    }\n    return;\n}\n").unwrap();
    let o = Command::new(bin())
        .arg("check").arg(&loopf)
        .arg("--profile").arg(root().join("profiles/qpu_rubidium_tight.qprf"))
        .arg("--diagnostics=json")
        .output().unwrap();
    assert!(!o.status.success());
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("\"code\":2005"), "{}", out);
    assert!(out.contains("disponible 1000 ns"), "{}", out);
    assert!(out.contains("2340 ns"), "{}", out);
}

#[test]
fn compile_json_errors_and_hisa_annotations() {
    let d = tmp_dir("compile");
    let bad = d.join("bad.oth");
    fs::write(&bad, "#![cluster(0)]\nfn main() {\n    let x: u8 = 300;\n    let y: i8 = 200;\n    return;\n}\n").unwrap();
    let o = Command::new(bin())
        .arg("compile").arg(&bad)
        .arg("--diagnostics=json")
        .arg("-o").arg(d.join("bad.himg"))
        .output().unwrap();
    assert!(!o.status.success());
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.trim().starts_with('[') && out.trim().ends_with(']'), "{}", out);
    assert!(out.matches("\"code\":2002").count() >= 2, "{}", out);
    assert!(!d.join("bad.himg").exists());

    let good = d.join("good.oth");
    fs::write(&good, "#![cluster(0)]\nfn main() {\n    let a: u8 = 5;\n    for i in 0..2 {\n        let b = a + i;\n    }\n    return;\n}\n").unwrap();
    let hisa = d.join("good.hisa");
    let img = d.join("good.himg");
    let o = Command::new(bin())
        .arg("compile").arg(&good)
        .arg("--emit-hisa").arg(&hisa)
        .arg("-o").arg(&img)
        .output().unwrap();
    assert!(o.status.success(), "stderr={}", String::from_utf8_lossy(&o.stderr));
    assert!(img.exists());
    let text = fs::read_to_string(&hisa).unwrap();
    assert!(text.contains(";@oth 3:5-3:19 let a"), "{}", text);
    assert!(text.contains(";@oth 4:5-6:6 for i"), "{}", text);
    assert!(text.contains(";@oth 7:5-7:12 return"), "{}", text);
    // La anotación va antes del bloque generado (instrucciones tras ella).
    let pos = text.find(";@oth 3:5-3:19 let a").unwrap();
    let after = &text[pos..];
    let next_code = after.lines().skip(1).find(|l| {
        let t = l.trim();
        !t.is_empty() && !t.starts_with(';') && !t.starts_with('.') && !t.ends_with(':')
    }).unwrap();
    assert!(next_code.contains("mov"), "{}", next_code);
}

#[test]
fn run_trace_maps_steps_and_traps_to_othila_lines() {
    let d = tmp_dir("trace");
    let ok = d.join("ok.oth");
    fs::write(&ok, "#![cluster(0)]\nfn main() {\n    let x = 1;\n    let y = x + 2;\n    return;\n}\n").unwrap();
    let o = Command::new(bin()).arg("run").arg(&ok).arg("--trace").output().unwrap();
    assert!(o.status.success(), "stderr={}", String::from_utf8_lossy(&o.stderr));
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("trace: step=1"), "{}", out);
    assert!(out.contains("oth="), "{}", out);
    assert!(out.contains("[let x] linea=3"), "{}", out);
    assert!(out.contains("[let y] linea=4"), "{}", out);
    assert!(out.contains("run OK"), "{}", out);

    // Trap en tiempo de ejecución (política MMU dinámica inválida = 3).
    let trap = d.join("trap.oth");
    fs::write(&trap, "#![cluster(3)]\nfn main() {\n    let p = 1;\n    p = 3;\n    mmu::seal(0x10000, p);\n    return;\n}\n").unwrap();
    let o = Command::new(bin()).arg("run").arg(&trap).arg("--trace").output().unwrap();
    assert!(!o.status.success());
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("trace: TRAP TRAP_ILLEGAL_DATA"), "{}", out);
    assert!(out.contains("[mmu::seal] linea=5"), "{}", out);
    assert!(String::from_utf8_lossy(&o.stderr).contains("trap arquitectónico"), "{}", String::from_utf8_lossy(&o.stderr));

    // Sin --trace no se emiten líneas de traza.
    let o = Command::new(bin()).arg("run").arg(&ok).output().unwrap();
    assert!(o.status.success());
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(!out.contains("trace:"), "{}", out);
    assert!(out.contains("run OK"), "{}", out);
}
