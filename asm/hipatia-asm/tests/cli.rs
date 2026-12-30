use std::fs;
use std::path::PathBuf;
use std::process::Command;

use holle_isa_core::assembler::{assemble, parse_image};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent().unwrap().parent().unwrap().to_path_buf()
}

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hipatias-tests-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn assembles_hisa_to_himg_and_reports_errors() {
    let bin = env!("CARGO_BIN_EXE_hipatia-asm");
    let src = ".org 0x00180000\n_start:\nmov R0, #7\nadd R0, R0, #1\nhalt\n";
    let in_path = tmp("prog.hisa");
    let out_path = tmp("prog.himg");
    fs::write(&in_path, src).unwrap();
    let mut expected = vec![0u8; 64 * 1024];
    let rep = assemble(src, "silicon_gen9", 0, &mut expected).unwrap();
    expected.truncate(rep.image_bytes as usize);

    let o = Command::new(bin).arg(&in_path).arg("-o").arg(&out_path).output().unwrap();
    assert!(o.status.success(), "stderr={}", String::from_utf8_lossy(&o.stderr));
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(stdout.contains("hipatia-asm OK"), "{}", stdout);
    assert!(stdout.contains("profile=silicon_gen9"), "{}", stdout);
    let got = fs::read(&out_path).unwrap();
    assert_eq!(got, expected);
    let img = parse_image(&got).unwrap();
    assert_eq!(img.code_words, 3);
    assert_eq!(img.entry_pc, 0x0018_0000);

    // Perfil .qprf explícito y opt-level.
    let out2 = tmp("prog_pho.himg");
    let o = Command::new(bin)
        .arg(&in_path)
        .arg("--profile").arg(root().join("profiles/qpu_photonic.qprf"))
        .arg("--opt-level").arg("1")
        .arg("-o").arg(&out2)
        .output().unwrap();
    assert!(o.status.success(), "stderr={}", String::from_utf8_lossy(&o.stderr));
    let bytes2 = fs::read(&out2).unwrap();
    let img2 = parse_image(&bytes2).unwrap();
    assert_eq!(img2.profile, "qpu_photonic");

    // Error de ensamblado con línea y código.
    let bad = tmp("bad.hisa");
    fs::write(&bad, ".org 0x00180000\n_start:\nbogus R0\nhalt\n").unwrap();
    let o = Command::new(bin).arg(&bad).arg("-o").arg(tmp("bad.himg")).output().unwrap();
    assert!(!o.status.success());
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("error: 3:1"), "{}", stderr);
    assert!(stderr.contains("E1002"), "{}", stderr);

    let o = Command::new(bin).arg(&in_path).output().unwrap();
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("uso:"));
}
