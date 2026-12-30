use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent().unwrap().parent().unwrap().to_path_buf()
}

fn tmp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hipatiabrick-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn links_bricks_to_verilog_chip_and_socket() {
    let bin = env!("CARGO_BIN_EXE_hipatia-brick");
    let dir = tmp_dir();
    let chip = dir.join("chip.v");
    let sock = dir.join("socket.v");
    let o = Command::new(bin)
        .arg("--bricks").arg("c3,c0,systolic,noc_ring,qpu_bridge")
        .arg("--bios-mask").arg("0x140F")
        .arg("-o").arg(&chip)
        .arg("--socket").arg(&sock)
        .output().unwrap();
    assert!(o.status.success(), "stderr={}", String::from_utf8_lossy(&o.stderr));
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(stdout.contains("hipatia-brick OK"), "{}", stdout);
    assert!(stdout.contains("flags=0x3F"), "{}", stdout);
    let chip_s = fs::read_to_string(&chip).unwrap();
    for needle in [
        "module holle_assembled_chip", "module brick_decoder_c3",
        "module brick_cpu_core", "module brick_sram_unpack",
        "module brick_systolic_math", "module brick_noc_ring",
        "module brick_qpu_bridge", "EMBEDDED_BIOS_MASK = 64'h000000000000140f",
    ] {
        assert!(chip_s.contains(needle), "falta {}", needle);
    }
    assert!(!chip_s.contains("`include"));
    let sock_s = fs::read_to_string(&sock).unwrap();
    assert!(sock_s.contains("module holle_gen9_socket"));
    // El RTL ensamblado del repositorio se regenera con la misma suite.
    let repo_chip = fs::read_to_string(root().join("rtl/holle_assembled_chip.v")).unwrap();
    assert_eq!(chip_s, repo_chip);

    // Sin --bricks usa el conjunto completo y socket junto a la salida.
    let auto_chip = dir.join("auto.v");
    let o = Command::new(bin).arg("-o").arg(&auto_chip).output().unwrap();
    assert!(o.status.success(), "stderr={}", String::from_utf8_lossy(&o.stderr));
    assert!(dir.join("holle_gen9_socket.v").exists());
    assert_eq!(fs::read_to_string(&auto_chip).unwrap(), chip_s);

    // Pieza desconocida y ayuda.
    let o = Command::new(bin).arg("--bricks").arg("c3,bogus")
        .arg("-o").arg(dir.join("bad.v")).output().unwrap();
    assert!(!o.status.success());
    let o = Command::new(bin).arg("--help").output().unwrap();
    assert!(o.status.success());
    assert!(String::from_utf8_lossy(&o.stdout).contains("uso: hipatia-brick"));

    let _ = fs::remove_dir_all(&dir);
}
