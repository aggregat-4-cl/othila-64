use std::fs;
use std::path::PathBuf;
use std::process::Command;

use holle_isa_core::assembler::parse_image;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent().unwrap().parent().unwrap().to_path_buf()
}

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hipatia64-test-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn compile_and_run_official_cli() {
    let bin = env!("CARGO_BIN_EXE_hipatia-64");
    let r = root();
    let out_img = tmp("neural.himg");
    let out_hisa = tmp("neural.hisa");

    // compile con --emit-hisa y perfil por defecto.
    let o = Command::new(bin)
        .arg("compile").arg(r.join("tests/neural_net_c0.oth"))
        .arg("--emit-hisa").arg(&out_hisa)
        .arg("-o").arg(&out_img)
        .output().unwrap();
    assert!(o.status.success(), "stderr={}", String::from_utf8_lossy(&o.stderr));
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(stdout.contains("compile OK"));
    assert!(stdout.contains("profile=silicon_gen9 cluster=0"));
    assert!(stdout.contains("fusions=2"));
    let hisa = fs::read_to_string(&out_hisa).unwrap();
    assert!(hisa.contains("sys.fused.i4.relu.rms"));
    assert!(hisa.contains("sys.fused.i4.relu T1, T3, T4"));
    assert!(hisa.contains("noc.tx C1"));
    let img_bytes = fs::read(&out_img).unwrap();
    let img = parse_image(&img_bytes).unwrap();
    assert_eq!(img.entry_pc, 0x0018_0000);
    assert_eq!(img.weight_len, 4096);
    assert_eq!(img.profile, "silicon_gen9");

    // compile con perfil .qprf explícito y nivel de optimización 1.
    let o = Command::new(bin)
        .arg("compile").arg(r.join("tests/neural_net_c0.oth"))
        .arg("--profile").arg(r.join("profiles/qpu_photonic.qprf"))
        .arg("--opt-level").arg("1")
        .arg("-o").arg(&out_img)
        .output().unwrap();
    assert!(o.status.success(), "stderr={}", String::from_utf8_lossy(&o.stderr));
    let bytes = fs::read(&out_img).unwrap();
    let img = parse_image(&bytes).unwrap();
    assert_eq!(img.profile, "qpu_photonic");

    // run: neural C0.
    let o = Command::new(bin)
        .arg("run").arg(r.join("tests/neural_net_c0.oth"))
        .output().unwrap();
    assert!(o.status.success(), "stderr={}", String::from_utf8_lossy(&o.stderr));
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(stdout.contains("run OK"), "{}", stdout);
    assert!(stdout.contains("cluster=0"), "{}", stdout);
    assert!(stdout.contains("noc_tx=1 noc_dest=1"), "{}", stdout);
    assert!(stdout.contains("trap=none"), "{}", stdout);

    // run: propiocepción C3 sin anomalía y con --inject-anomaly.
    let o = Command::new(bin)
        .arg("run").arg(r.join("tests/propioception_c3.oth"))
        .output().unwrap();
    assert!(o.status.success(), "stderr={}", String::from_utf8_lossy(&o.stderr));
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(stdout.contains("pages sealed=[1,"), "{}", stdout);
    assert!(stdout.contains("isolated=[] noc_tx=0"), "{}", stdout);

    let o = Command::new(bin)
        .arg("run").arg(r.join("tests/propioception_c3.oth"))
        .arg("--inject-anomaly")
        .output().unwrap();
    assert!(o.status.success(), "stderr={}", String::from_utf8_lossy(&o.stderr));
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(stdout.contains("isolated=[16] noc_tx=1 noc_dest=0"), "{}", stdout);

    // run: híbrido bio/geo/cuántico.
    let o = Command::new(bin)
        .arg("run").arg(r.join("tests/hybrid_bio_quantum.oth"))
        .output().unwrap();
    assert!(o.status.success(), "stderr={}", String::from_utf8_lossy(&o.stderr));
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(stdout.contains("run OK"), "{}", stdout);
    assert!(stdout.contains("noc_tx=1 noc_dest=1"), "{}", stdout);

    let o = Command::new(bin)
        .arg("run").arg(r.join("tests/hybrid_bio_quantum.oth"))
        .arg("--profile").arg(r.join("profiles/silicon_gen9.qprf"))
        .output().unwrap();
    assert!(o.status.success());
}

#[test]
fn cli_reports_compile_errors() {
    let bin = env!("CARGO_BIN_EXE_hipatia-64");
    let bad = tmp("bad_priv.oth");
    fs::write(&bad, "#![cluster(0)]\nfn main() { mmu::seal(0x10000); return; }\n").unwrap();
    let o = Command::new(bin)
        .arg("compile").arg(&bad).arg("-o").arg(tmp("bad.himg"))
        .output().unwrap();
    assert!(!o.status.success());
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("E2003"), "{}", stderr);
    assert!(stderr.contains("privilegio C3"), "{}", stderr);

    let o = Command::new(bin)
        .arg("run").arg(&bad)
        .output().unwrap();
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("E2003"));

    let o = Command::new(bin).arg("compile").output().unwrap();
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("uso:"));
}
