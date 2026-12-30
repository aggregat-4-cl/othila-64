use std::env;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use holle_isa_core::brick_linker;

fn die(msg: &str) -> ExitCode {
    eprintln!("error: {}", msg);
    ExitCode::from(2)
}

fn parse_hex_u64(s: &str) -> Result<u64, String> {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    u64::from_str_radix(t, 16).map_err(|_| format!("máscara BIOS/hex inválida: {}", s))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let mut bricks = String::new();
    let mut bios_mask: u64 = 0x0000_0000_0000_140F;
    let mut output = String::new();
    let mut socket_path = String::new();
    let mut enable: Vec<String> = Vec::new();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--bricks" => {
                i += 1;
                if i >= args.len() { return die("falta valor de --bricks"); }
                bricks = args[i].clone();
            }
            "--bios-mask" => {
                i += 1;
                if i >= args.len() { return die("falta valor de --bios-mask"); }
                bios_mask = match parse_hex_u64(&args[i]) { Ok(v) => v, Err(e) => return die(&e) };
            }
            "-o" | "--output" => {
                i += 1;
                if i >= args.len() { return die("falta valor de -o"); }
                output = args[i].clone();
            }
            "--socket" => {
                i += 1;
                if i >= args.len() { return die("falta valor de --socket"); }
                socket_path = args[i].clone();
            }
            "--enable" => {
                // Piezas individuales habilitadas; equivale a --bricks unido.
                i += 1;
                if i >= args.len() { return die("falta valor de --enable"); }
                enable.push(args[i].clone());
            }
            "--help" | "-h" => {
                println!("uso: hipatia-brick [--bricks c3,c0,systolic,noc_ring,qpu_bridge] [--bios-mask hex] -o <chip.v> [--socket <socket.v>]");
                return ExitCode::SUCCESS;
            }
            s if s.starts_with('-') => return die("opción desconocida"),
            s => {
                if bricks.is_empty() { bricks = s.to_string(); }
                else { return die("argumento extra"); }
            }
        }
        i += 1;
    }
    if bricks.is_empty() {
        if enable.is_empty() { bricks = "c3,c0,systolic,noc_ring,qpu_bridge".to_string(); }
        else { bricks = enable.join(","); }
    }
    if output.is_empty() { output = "rtl/holle_assembled_chip.v".to_string(); }
    if socket_path.is_empty() {
        let dir = Path::new(&output).parent().unwrap_or_else(|| Path::new("."));
        socket_path = dir.join("holle_gen9_socket.v").to_string_lossy().into_owned();
    }
    let mut chip_buf = vec![0u8; 2 * 1024 * 1024];
    let mut sock_buf = vec![0u8; 2 * 1024 * 1024];
    let report = match brick_linker::assemble_chip(&bricks, bios_mask, &mut chip_buf, &mut sock_buf) {
        Ok(r) => r,
        Err(e) => return die(e.as_str()),
    };
    if let Err(e) = fs::File::create(&output).and_then(|mut f| f.write_all(&chip_buf[..report.chip_len])) {
        return die(&format!("no se puede escribir {}: {}", output, e));
    }
    if let Err(e) = fs::File::create(&socket_path).and_then(|mut f| f.write_all(&sock_buf[..report.socket_len])) {
        return die(&format!("no se puede escribir {}: {}", socket_path, e));
    }
    println!("hipatia-brick OK: {} ({} bytes) + {} ({} bytes)",
        output, report.chip_len, socket_path, report.socket_len);
    println!("bricks={} flags=0x{:X} bios_mask=0x{:016X}", bricks, report.flags, report.bios_mask);
    ExitCode::SUCCESS
}
