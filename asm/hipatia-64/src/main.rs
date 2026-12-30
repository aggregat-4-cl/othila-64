use std::env;
use std::fs;
use std::io::Write;
use std::process::ExitCode;

use holle_isa_core::diag::{Diagnostic, Diagnostics};
use holle_isa_core::othila_compiler::{
    check_othila, compile_othila_to_image_diags, othila_code_name,
};
use holle_isa_core::qprofile::QProfile;
use holle_isa_core::vm::{init_in_place, PagePerm, Vm};

fn die(msg: &str) -> ExitCode {
    eprintln!("error: {}", msg);
    ExitCode::from(2)
}

fn profile_from_file(path: &str) -> Result<QProfile, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("no se puede leer {}: {}", path, e))?;
    QProfile::from_str(&text).map_err(|e| format!("{}:{}: {}", path, e.line, e.code))
}

fn builtin_profile(name: &str) -> QProfile {
    let low = name.to_ascii_lowercase();
    if low.contains("rubidium") { QProfile::rubidium() }
    else if low.contains("photonic") { QProfile::photonic() }
    else if low.contains("cryogenic") { QProfile::cryogenic() }
    else { QProfile::silicon_gen9() }
}

fn resolve_profile(spec: Option<&str>) -> Result<QProfile, String> {
    match spec {
        Some(s) => {
            if s.ends_with(".qprf") || s.ends_with(".qdrv") || s.contains('/') || s.contains(std::path::MAIN_SEPARATOR) {
                profile_from_file(s)
            } else {
                Ok(builtin_profile(s))
            }
        }
        None => Ok(QProfile::silicon_gen9()),
    }
}

fn code_name(d: &Diagnostic) -> String {
    format!("{}{:04}", if d.is_warning() { 'W' } else { 'E' }, d.code)
}

fn format_diag(file: &str, d: &Diagnostic) -> String {
    let sev = if d.is_warning() { "warning" } else { "error" };
    let mut s = format!("{}:{}:{}:{}-{}:{}: {} ({}): {}",
        file, d.line, d.column, sev, d.line, d.column, code_name(d),
        othila_code_name(d.code), d.message());
    // Formato compacto compatible con versiones previas:
    // archivo:línea:columna: E2003 (privilegio C3): mensaje
    s = format!("{}:{}:{}: {} ({}): {} [rango {}:{}-{}:{}]",
        file, d.line, d.column, code_name(d), othila_code_name(d.code), d.message(),
        d.line, d.column, d.end_line, d.end_column.saturating_sub(1));
    if !d.help().is_empty() {
        s.push_str(&format!("\n  ayuda: {}", d.help()));
    }
    s
}

fn jesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn diag_json(file: &str, d: &Diagnostic) -> String {
    let sev = if d.is_warning() { 2 } else { 1 };
    let sev_name = if d.is_warning() { "warning" } else { "error" };
    let cname = code_name(d);
    format!(
        "{{\"file\":\"{}\",\"code\":{},\"code_name\":\"{}\",\"severity\":{},\"severity_name\":\"{}\",\"line\":{},\"column\":{},\"end_line\":{},\"end_column\":{},\"range\":{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}},\"message\":\"{}\",\"help\":\"{}\"}}",
        jesc(file), d.code, cname, sev, sev_name,
        d.line, d.column, d.end_line, d.end_column,
        d.line.saturating_sub(1), d.column.saturating_sub(1),
        d.end_line.saturating_sub(1), d.end_column.saturating_sub(1),
        jesc(d.message()), jesc(d.help())
    )
}

fn diagnostics_json(file: &str, ds: &Diagnostics) -> String {
    let mut items = Vec::new();
    for i in 0..ds.len { items.push(diag_json(file, &ds.items[i])); }
    format!("[{}]", items.join(","))
}

fn compile_source(src: &str, profile: &QProfile, opt_level: u8, diags_out: &mut Diagnostics)
    -> Result<(Vec<u8>, Vec<u8>, holle_isa_core::othila_compiler::CompileReport), Diagnostic>
{
    let mut hisa = vec![0u8; 1024 * 1024];
    let mut image = vec![0u8; 2 * 1024 * 1024];
    let rep = compile_othila_to_image_diags(src, profile, opt_level, &mut hisa, &mut image, diags_out)?;
    hisa.truncate(rep.hisa.hisa_bytes as usize);
    image.truncate(rep.image_bytes as usize);
    Ok((hisa, image, rep))
}

fn parse_diag_mode(arg: &str) -> Option<bool> {
    match arg {
        "--diagnostics=json" => Some(true),
        "--diagnostics=text" => Some(false),
        _ => None,
    }
}

fn cmd_compile(args: &[String]) -> ExitCode {
    let mut input = String::new();
    let mut output = String::new();
    let mut profile_spec: Option<String> = None;
    let mut emit_hisa: Option<String> = None;
    let mut opt_level: u8 = 0;
    let mut diag_json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--profile" => {
                i += 1;
                if i >= args.len() { return die("falta valor de --profile"); }
                profile_spec = Some(args[i].clone());
            }
            "--emit-hisa" => {
                i += 1;
                if i >= args.len() { return die("falta valor de --emit-hisa"); }
                emit_hisa = Some(args[i].clone());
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
            s if parse_diag_mode(s).is_some() => { diag_json = parse_diag_mode(s).unwrap(); }
            s if s.starts_with('-') => return die("opción desconocida en compile"),
            s => {
                if input.is_empty() { input = s.to_string(); }
                else { return die("argumento extra en compile"); }
            }
        }
        i += 1;
    }
    if input.is_empty() || output.is_empty() {
        return die("uso: hipatia-64 compile <archivo.oth> [--profile <perfil.qprf>] [--emit-hisa <salida.hisa>] [--opt-level 0|1] [--diagnostics=json] -o <salida.himg>");
    }
    let profile = match resolve_profile(profile_spec.as_deref()) { Ok(p) => p, Err(e) => return die(&e) };
    let src = match fs::read_to_string(&input) { Ok(s) => s, Err(e) => return die(&format!("no se puede leer {}: {}", input, e)) };
    let mut diags = Diagnostics::new();
    let (hisa, image, rep) = match compile_source(&src, &profile, opt_level, &mut diags) {
        Ok(v) => v,
        Err(e) => {
            if diags.len == 0 { diags.push(e); }
            if diag_json {
                println!("{}", diagnostics_json(&input, &diags));
            } else {
                eprintln!("error: {}", format_diag(&input, &e));
                for i in 0..diags.len {
                    if diags.items[i] != e && !diags.items[i].is_warning() {
                        eprintln!("error: {}", format_diag(&input, &diags.items[i]));
                    }
                }
            }
            return ExitCode::from(2);
        }
    };
    if diags.len > 0 {
        if diag_json {
            println!("{}", diagnostics_json(&input, &diags));
        } else {
            for i in 0..diags.len { eprintln!("aviso: {}", format_diag(&input, &diags.items[i])); }
        }
    }
    if let Some(path) = &emit_hisa {
        if let Err(e) = fs::File::create(path).and_then(|mut f| f.write_all(&hisa)) {
            return die(&format!("no se puede escribir {}: {}", path, e));
        }
    }
    if let Err(e) = fs::File::create(&output).and_then(|mut f| f.write_all(&image)) {
        return die(&format!("no se puede escribir {}: {}", output, e));
    }
    println!("compile OK: {} ({} palabras, {} bytes de pesos, entry=0x{:08X})",
        output, rep.image_words, rep.weight_bytes, rep.entry_pc);
    println!("profile={} cluster={} instructions={} fusions={} barriers={} est_cycles={} qpu_ns={} sram_used=0x{:X}",
        profile.name(), rep.hisa.cluster, rep.hisa.instructions, rep.hisa.fusions,
        rep.hisa.barriers, rep.hisa.est_cycles, rep.hisa.qpu_ns, rep.hisa.sram_used);
    if let Some(path) = &emit_hisa {
        println!("emit-hisa OK: {} ({} bytes)", path, rep.hisa.hisa_bytes);
    }
    ExitCode::SUCCESS
}

fn cmd_check(args: &[String]) -> ExitCode {
    let mut input = String::new();
    let mut profile_spec: Option<String> = None;
    let mut diag_json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--profile" => {
                i += 1;
                if i >= args.len() { return die("falta valor de --profile"); }
                profile_spec = Some(args[i].clone());
            }
            s if parse_diag_mode(s).is_some() => { diag_json = parse_diag_mode(s).unwrap(); }
            s if s.starts_with('-') => return die("opción desconocida en check"),
            s => {
                if input.is_empty() { input = s.to_string(); }
                else { return die("argumento extra en check"); }
            }
        }
        i += 1;
    }
    if input.is_empty() {
        return die("uso: hipatia-64 check <archivo.oth> [--profile <perfil.qprf>] [--diagnostics=json]");
    }
    let profile = match resolve_profile(profile_spec.as_deref()) { Ok(p) => p, Err(e) => return die(&e) };
    let src = match fs::read_to_string(&input) { Ok(s) => s, Err(e) => return die(&format!("no se puede leer {}: {}", input, e)) };
    let ds = check_othila(&src, &profile);
    if diag_json {
        println!("{}", diagnostics_json(&input, &ds));
    } else {
        for i in 0..ds.len {
            println!("{}", format_diag(&input, &ds.items[i]));
        }
        let e = ds.error_count();
        let w = ds.warning_count();
        if e == 0 {
            println!("check OK: {} (errores=0, advertencias={})", input, w);
        } else {
            println!("check FAIL: {} (errores={}, advertencias={})", input, e, w);
        }
    }
    if ds.has_errors() { ExitCode::from(2) } else { ExitCode::SUCCESS }
}

#[derive(Clone)]
struct TraceNote {
    line: u32,
    col: u32,
    end_line: u32,
    end_col: u32,
    label: String,
}

fn parse_oth_note(trimmed: &str) -> Option<TraceNote> {
    let rest = trimmed.strip_prefix(";@oth ")?;
    let mut parts = rest.splitn(2, ' ');
    let span = parts.next()?;
    let label = parts.next().unwrap_or("").trim().to_string();
    let (sp, ep) = span.split_once('-')?;
    let (lc, lcol) = sp.split_once(':')?;
    let (elc, ecol) = ep.split_once(':')?;
    Some(TraceNote {
        line: lc.parse().ok()?,
        col: lcol.parse().ok()?,
        end_line: elc.parse().ok()?,
        end_col: ecol.parse().ok()?,
        label,
    })
}

/// Asocia cada instrucción de código del `.hisa` con su anotación `;@oth`.
fn trace_map(hisa: &str) -> Vec<Option<TraceNote>> {
    let mut out = Vec::new();
    let mut active: Option<TraceNote> = None;
    let mut in_code = false;
    for raw in hisa.lines() {
        let t = raw.trim();
        if t.is_empty() { continue; }
        if t.starts_with(';') {
            if let Some(n) = parse_oth_note(t) { active = Some(n); }
            continue;
        }
        if t.starts_with(".org") {
            let low = t.to_ascii_lowercase();
            in_code = low.contains("0x00180000") || low.contains("0x180000");
            continue;
        }
        if t.starts_with('.') { continue; }
        if t.ends_with(':') { continue; }
        // Línea con etiqueta inicial seguida de instrucción.
        if let Some((_, rest)) = t.split_once(':') {
            if !rest.trim().is_empty() && !t.starts_with("qpu::") && !t.starts_with("noc::") {
                if in_code { out.push(active.clone()); }
                continue;
            }
        }
        if in_code { out.push(active.clone()); }
    }
    out
}

fn cmd_run(args: &[String]) -> ExitCode {
    let mut input = String::new();
    let mut profile_spec: Option<String> = None;
    let mut inject_anomaly = false;
    let mut inject_noise = false;
    let mut max_steps: u64 = 4096;
    let mut trace = false;
    let mut diag_json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--profile" => {
                i += 1;
                if i >= args.len() { return die("falta valor de --profile"); }
                profile_spec = Some(args[i].clone());
            }
            "--inject-anomaly" => inject_anomaly = true,
            "--inject-qpu-noise" => inject_noise = true,
            "--trace" => trace = true,
            "--max-steps" => {
                i += 1;
                if i >= args.len() { return die("falta valor de --max-steps"); }
                max_steps = match args[i].parse::<u64>() { Ok(v) => v, Err(_) => return die("--max-steps inválido") };
            }
            s if parse_diag_mode(s).is_some() => { diag_json = parse_diag_mode(s).unwrap(); }
            s if s.starts_with('-') => return die("opción desconocida en run"),
            s => {
                if input.is_empty() { input = s.to_string(); }
                else { return die("argumento extra en run"); }
            }
        }
        i += 1;
    }
    if input.is_empty() {
        return die("uso: hipatia-64 run <archivo.oth> [--profile <perfil.qprf>] [--inject-anomaly] [--inject-qpu-noise] [--trace] [--diagnostics=json] [--max-steps N]");
    }
    let profile = match resolve_profile(profile_spec.as_deref()) { Ok(p) => p, Err(e) => return die(&e) };
    let src = match fs::read_to_string(&input) { Ok(s) => s, Err(e) => return die(&format!("no se puede leer {}: {}", input, e)) };
    let mut diags = Diagnostics::new();
    let (hisa, image, rep) = match compile_source(&src, &profile, 0, &mut diags) {
        Ok(v) => v,
        Err(e) => {
            if diags.len == 0 { diags.push(e); }
            if diag_json { println!("{}", diagnostics_json(&input, &diags)); }
            else { eprintln!("error: {}", format_diag(&input, &e)); }
            return ExitCode::from(2);
        }
    };
    if diags.len > 0 && diag_json {
        println!("{}", diagnostics_json(&input, &diags));
    }
    let trace_notes = if trace {
        let hisa_text = String::from_utf8_lossy(&hisa);
        Some(trace_map(&hisa_text))
    } else { None };
    let cluster = rep.hisa.cluster;
    let img = match holle_isa_core::assembler::parse_image(&image) {
        Ok(i) => i,
        Err(t) => return die(&format!("imagen generada inválida: {}", t.name())),
    };
    let code_base = img.code_base;
    let mut boxed = Box::<Vm>::new_uninit();
    unsafe {
        init_in_place(boxed.as_mut_ptr(), profile);
        let mut vm = boxed.assume_init();
        vm.set_inject_anomaly(inject_anomaly);
        vm.set_inject_qpu_noise(inject_noise);
        if let Err(t) = vm.load_image_ref(&img, cluster) {
            eprintln!("error de carga: {}", t.name());
            return ExitCode::from(3);
        }
        let res: Result<u64, holle_isa_core::isa::Trap> = if trace {
            (|| {
                let cl = cluster as usize;
                vm.set_current(cluster)?;
                let notes = trace_notes.as_ref().unwrap();
                let mut steps = 0u64;
                loop {
                    if vm.clusters[cl].halted { break Ok(steps); }
                    if steps >= max_steps { break Ok(steps); }
                    let pc = vm.clusters[cl].pc;
                    let idx = (pc.saturating_sub(code_base) / 8) as usize;
                    if let Some(Some(n)) = notes.get(idx) {
                        println!("trace: step={} pc=0x{:08X} oth={}:{}:{} {}-{}:{} [{}] linea={}",
                            steps + 1, pc, input, n.line, n.col, n.line, n.end_line, n.end_col,
                            n.label, n.line);
                    } else {
                        println!("trace: step={} pc=0x{:08X} oth={} [?] linea=?", steps + 1, pc, input);
                    }
                    match vm.step() {
                        Ok(()) => {
                            steps += 1;
                            if vm.last_trap != 0 { break Ok(steps); }
                        }
                        Err(t) => {
                            if let Some(Some(n)) = notes.get(idx) {
                                println!("trace: TRAP {} pc=0x{:08X} oth={}:{}:{} {}-{}:{} [{}] linea={}",
                                    t.name(), pc, input, n.line, n.col, n.line, n.end_line, n.end_col,
                                    n.label, n.line);
                            } else {
                                println!("trace: TRAP {} pc=0x{:08X} oth={} [?] linea=?", t.name(), pc, input);
                            }
                            break Err(t);
                        }
                    }
                }
            })()
        } else {
            vm.run_cluster(cluster, max_steps)
        };
        let c = &vm.clusters[cluster as usize];
        let trap = vm.trap().map(|t| t.name()).unwrap_or("none");
        println!("run {}: profile={} cluster={} steps={} cycles_cluster{}={} cycles_total={} trap={} halted={}",
            if res.is_ok() && trap == "none" { "OK" } else { "TRAP" },
            profile.name(), cluster, vm.total_steps, cluster, c.cycles, vm.total_cycles,
            trap, c.halted);
        let mut sealed = Vec::new();
        let mut isolated = Vec::new();
        for (p, perm) in c.pages.iter().enumerate() {
            if *perm == PagePerm::Sealed { sealed.push(p); }
            if *perm == PagePerm::Isolated { isolated.push(p); }
        }
        println!("pages sealed={:?} isolated={:?} noc_tx={} noc_dest={} qpu_gates={} qpu_meas={} qpu_ns={} budget_ns={}",
            sealed, isolated, c.noc_tx_count, c.noc_last_dest,
            vm.qpu.gates, vm.qpu.measurements, vm.qpu.elapsed_ns, profile.coherence_ns);
        println!("tensors: T0[0]={:.4} T1[0]={:.4} T2[0]={:.4} T3[0]={:.4} ACC0[0]={:.4}",
            c.t[0].re[0], c.t[1].re[0], c.t[2].re[0], c.t[3].re[0], c.acc[0].re[0]);
        if let Err(t) = res {
            eprintln!("trap arquitectónico: {}", t.name());
            return ExitCode::from(3);
        }
        if trap != "none" { return ExitCode::from(3); }
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        return die("uso: hipatia-64 <compile|check|run> ...");
    }
    match args[1].as_str() {
        "compile" => cmd_compile(&args[2..]),
        "check" => cmd_check(&args[2..]),
        "run" => cmd_run(&args[2..]),
        other => die(&format!("subcomando desconocido '{}' (compile|check|run)", other)),
    }
}
