use std::env;
use std::fs;
use std::io::Write;
use std::process::ExitCode;

use holle_isa_core::assembler::assemble;
use holle_isa_core::circuit_flow;
use holle_isa_core::qprofile::QProfile;

fn die(msg: &str) -> ExitCode {
    eprintln!("error: {}", msg);
    ExitCode::from(2)
}

fn builtin_profile(name: &str) -> QProfile {
    let low = name.to_ascii_lowercase();
    if low.contains("rubidium") { QProfile::rubidium() }
    else if low.contains("photonic") { QProfile::photonic() }
    else if low.contains("cryogenic") { QProfile::cryogenic() }
    else { QProfile::silicon_gen9() }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let mut input = String::new();
    let mut output = String::new();
    let mut profile_spec: Option<String> = None;
    let mut opt_level: u8 = 0;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--profile" => {
                i += 1;
                if i >= args.len() { return die("falta valor de --profile"); }
                profile_spec = Some(args[i].clone());
            }
            "--opt-level" => {
                i += 1;
                if i >= args.len() { return die("falta valor de --opt-level"); }
                opt_level = match args[i].parse::<u8>() { Ok(v) if v <= 1 => v, _ => return die("--opt-level debe ser 0 o 1") };
            }
            "-o" => {
                i += 1;
                if i >= args.len() { return die("falta valor de -o"); }
                output = args[i].clone();
            }
            s if s.starts_with('-') => return die("opción desconocida"),
            s => {
                if input.is_empty() { input = s.to_string(); }
                else { return die("argumento extra"); }
            }
        }
        i += 1;
    }
    if input.is_empty() || output.is_empty() {
        return die("uso: hipatia-asm <archivo.hisa> [--profile <perfil.qprf>] [--opt-level 0|1] -o <salida.himg>");
    }
    let profile = match profile_spec.as_deref() {
        Some(s) if s.ends_with(".qprf") || s.ends_with(".qdrv") || s.contains('/') || s.contains(std::path::MAIN_SEPARATOR) => {
            match fs::read_to_string(s) {
                Ok(text) => match QProfile::from_str(&text) {
                    Ok(p) => p,
                    Err(e) => return die(&format!("{}:{}: {}", s, e.line, e.code)),
                },
                Err(e) => return die(&format!("no se puede leer {}: {}", s, e)),
            }
        }
        Some(s) => builtin_profile(s),
        None => QProfile::silicon_gen9(),
    };
    let src = match fs::read_to_string(&input) { Ok(s) => s, Err(e) => return die(&format!("no se puede leer {}: {}", input, e)) };
    let mut pre = vec![0u8; src.len() * 8 + 4096];
    let plen = match circuit_flow::preprocess(&src, &mut pre) {
        Ok(n) => n,
        Err(e) => return die(&format!("Circuit-Flow {}:{}: {}", e.line, e.col, e.code)),
    };
    let canonical = match std::str::from_utf8(&pre[..plen]) {
        Ok(s) => s,
        Err(_) => return die("salida Circuit-Flow no UTF-8"),
    };
    let mut image = vec![0u8; 2 * 1024 * 1024];
    let report = match assemble(canonical, profile.name(), opt_level, &mut image) {
        Ok(r) => r,
        Err(d) => return die(&format!("{}:{}: E{:04} {}", d.line, d.column, d.code, d.message())),
    };
    image.truncate(report.image_bytes as usize);
    if let Err(e) = fs::File::create(&output).and_then(|mut f| f.write_all(&image)) {
        return die(&format!("no se puede escribir {}: {}", output, e));
    }
    println!("hipatia-asm OK: {} ({} palabras, {} bytes de pesos, entry=0x{:08X})",
        output, report.code_words, report.weight_bytes, report.entry_pc);
    println!("profile={} opt_level={} fused={} reordered={} saved_cycles={}",
        profile.name(), opt_level, report.opt.fused, report.opt.reordered, report.opt.saved_cycles);
    ExitCode::SUCCESS
}
