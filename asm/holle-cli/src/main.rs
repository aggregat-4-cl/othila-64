use std::env;
use std::fs;
use std::io::Write;
use std::process::ExitCode;

use holle_isa_core::isa::*;
use holle_isa_core::assembler::{assemble, parse_image};
use holle_isa_core::circuit_flow;
use holle_isa_core::qprofile::QProfile;
use holle_isa_core::brick_linker;
use holle_isa_core::vm::{init_in_place, Vm};

fn die(msg: &str) -> ExitCode {
    eprintln!("error: {}", msg);
    ExitCode::from(2)
}

fn profile_from_file(path: &str) -> Result<QProfile, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("no se puede leer {}: {}", path, e))?;
    QProfile::from_str(&text).map_err(|e| format!("{}:{}: {}", path, e.line, e.code))
}

fn builtin_profile(name: &str) -> QProfile {
    if name.contains("rubidium") { QProfile::rubidium() }
    else if name.contains("photonic") { QProfile::photonic() }
    else if name.contains("cryogenic") { QProfile::cryogenic() }
    else { QProfile::silicon_gen9() }
}

fn cmd_build(args: &[String]) -> ExitCode {
    let mut input = String::new();
    let mut output = String::new();
    let mut profile_path: Option<String> = None;
    let mut opt_level: u8 = 0;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--profile" => { i += 1; if i >= args.len() { return die("falta valor de --profile"); } profile_path = Some(args[i].clone()); }
            "--opt-level" => {
                i += 1; if i >= args.len() { return die("falta valor de --opt-level"); }
                opt_level = args[i].parse::<u8>().map_err(|_| "opt-level inválido").unwrap_or(9);
                if opt_level > 1 { return die("--opt-level debe ser 0 o 1"); }
            }
            "-o" => { i += 1; if i >= args.len() { return die("falta valor de -o"); } output = args[i].clone(); }
            s if s.starts_with('-') => return die("opción desconocida en build"),
            s => { if input.is_empty() { input = s.to_string(); } else { return die("argumento extra en build"); } }
        }
        i += 1;
    }
    if input.is_empty() || output.is_empty() { return die("uso: holle-cli build <archivo.hisa> [--profile <archivo.qprf>] [--opt-level 0|1] -o <salida.himg>"); }
    let profile = match &profile_path {
        Some(p) => match profile_from_file(p) { Ok(q) => q, Err(e) => return die(&e) },
        None => QProfile::silicon_gen9(),
    };
    let src = match fs::read_to_string(&input) { Ok(s) => s, Err(e) => return die(&format!("no se puede leer {}: {}", input, e)) };
    let mut pre = vec![0u8; src.len() * 8 + 4096];
    let plen = match circuit_flow::preprocess(&src, &mut pre) {
        Ok(n) => n,
        Err(e) => return die(&format!("Circuit-Flow {}:{}: {}", e.line, e.col, e.code)),
    };
    let canonical = match std::str::from_utf8(&pre[..plen]) { Ok(s) => s, Err(_) => return die("salida Circuit-Flow no UTF-8") };
    let mut image = vec![0u8; 8 * 1024 * 1024];
    let report = match assemble(canonical, profile.name(), opt_level, &mut image) {
        Ok(r) => r,
        Err(d) => return die(&format!("{}:{}: E{:04} {}", d.line, d.column, d.code, d.message())),
    };
    image.truncate(report.image_bytes as usize);
    if let Err(e) = fs::File::create(&output).and_then(|mut f| f.write_all(&image)) {
        return die(&format!("no se puede escribir {}: {}", output, e));
    }
    println!("build OK: {} ({} palabras, {} bytes de pesos, entry=0x{:08X})",
        output, report.code_words, report.weight_bytes, report.entry_pc);
    println!("profile={} opt_level={} fused={} reordered={} tiles={} saved_cycles={}",
        profile.name(), opt_level, report.opt.fused, report.opt.reordered,
        report.opt.tiles_expanded, report.opt.saved_cycles);
    ExitCode::SUCCESS
}

fn regname(c: u8) -> String {
    if c <= 0x0F { return format!("R{}", c); }
    if (0x10..=0x17).contains(&c) { return format!("SP{}", c - 0x10); }
    if (0x18..=0x1F).contains(&c) { return format!("T{}", c - 0x18); }
    if (0x20..=0x23).contains(&c) { return format!("ACC{}", c - 0x20); }
    if (0x30..=0x33).contains(&c) { return format!("C{}", c - 0x30); }
    if c == 0x3F { return "IMM".to_string(); }
    format!("?0x{:02X}", c)
}

fn fmt_ins(word: u64) -> String {
    let ins = match decode(word) { Ok(i) => i, Err(t) => return format!(".word 0x{:016X} ; {}", word, t.name()) };
    let op = match ins.opcode { Some(o) => o, None => return format!(".word 0x{:016X} ; reservado", word) };
    let dt = ins.dtype.suffix();
    let s = match op {
        Opcode::Nop | Opcode::Iret | Opcode::Halt | Opcode::SyncMem | Opcode::SyncSys
        | Opcode::SyncNoc | Opcode::QpuSync => op.name().to_string(),
        Opcode::Mov => format!("mov {}, {}", regname(ins.dst),
            if ins.src2 == 0x3F { format!("#{}", ins.imm) } else { regname(ins.src1) }),
        Opcode::Add | Opcode::Sub => format!("{} {}, {}, {}", op.name(), regname(ins.dst), regname(ins.src1),
            if ins.src2 == 0x3F { format!("#{}", ins.imm) } else { regname(ins.src2) }),
        Opcode::Cmp => format!("cmp {}, {}", regname(ins.src1),
            if ins.src2 == 0x3F { format!("#{}", ins.imm) } else { regname(ins.src2) }),
        Opcode::Jmp | Opcode::Beq | Opcode::Bne => {
            let off = ((ins.imm & 0x1FFFFFFF) as i32) << 3 >> 3;
            format!("{} {}", op.name(), off)
        }
        Opcode::Ld64 => format!("ld64 {}, [{}]", regname(ins.dst), regname(ins.src1)),
        Opcode::St64 => format!("st64 [{}], {}", regname(ins.dst), regname(ins.src1)),
        Opcode::Tload => format!("tload{} {}, [{}]", dt, regname(ins.src1), regname(ins.dst)),
        Opcode::Tstore => format!("tstore{} [{}], {}", dt, regname(ins.dst), regname(ins.src1)),
        Opcode::SysMmul => format!("sys.mmul{} {}, {}, {}", dt, regname(ins.dst), regname(ins.src1), regname(ins.src2)),
        Opcode::SysFused => {
            let mut m = String::from("sys.fused");
            m.push_str(dt);
            match ins.act.code() { 1 => m.push_str(".relu"), 2 => m.push_str(".silu"), 3 => m.push_str(".gelu"), _ => {} }
            match ins.norm.code() { 1 => m.push_str(".rms"), 2 => m.push_str(".ln"), _ => {} }
            format!("{} {}, {}, {}", m, regname(ins.dst), regname(ins.src1), regname(ins.src2))
        }
        Opcode::SysAttn => format!("sys.attn{} {}, {}, {}", dt, regname(ins.dst), regname(ins.src1), regname(ins.src2)),
        Opcode::NocTx => format!("noc.tx {}, [{}]", regname(ins.dst), regname(ins.src1)),
        Opcode::NocRx => format!("noc.rx [{}], {}", regname(ins.dst), regname(ins.src1)),
        Opcode::TelemRd => format!("telem.rd [{}], {}", regname(ins.dst), regname(ins.src1)),
        Opcode::KrnActIf => format!("krn.act.if {}, {}, {}", regname(ins.dst), regname(ins.src1), ins.imm),
        Opcode::MmuSeal => format!("mmu.seal [{}], {}", regname(ins.dst), regname(ins.src1)),
        Opcode::ClkGate => format!("clk.gate {}, {}", regname(ins.dst), regname(ins.src1)),
        Opcode::DmaPref => format!("dma.pref [{}], {}, {}", regname(ins.dst), regname(ins.src1), regname(ins.src2)),
        Opcode::QpuTopo => format!("qpu.topo [{}], {}", regname(ins.dst), regname(ins.src1)),
        Opcode::QpuGate => {
            let g = match ins.act.code() { 4 => "rx", 5 => "ry", 6 => "rz", 7 => "h", 8 => "cnot", 9 => "cz", 10 => "phase", _ => "?" };
            format!("qpu.gate.{} Q{}, Q{}, #{}", g, ins.dst & 7, ins.src1 & 7, ins.imm)
        }
        Opcode::QpuMeas => format!("qpu.meas {}, {}", regname(ins.dst), regname(ins.src1)),
        _ => format!("{} dtype={} act={} norm={} dst={} src1={} src2={} imm=0x{:X}",
            op.name(), ins.dtype.code(), ins.act.code(), ins.norm.code(), ins.dst, ins.src1, ins.src2, ins.imm),
    };
    format!("{:<48} ; 0x{:016X}", s, word)
}

fn cmd_disasm(args: &[String]) -> ExitCode {
    if args.len() != 1 { return die("uso: holle-cli disasm <archivo.himg>"); }
    let bytes = match fs::read(&args[0]) { Ok(b) => b, Err(e) => return die(&format!("no se puede leer {}: {}", args[0], e)) };
    let img = match parse_image(&bytes) { Ok(i) => i, Err(t) => return die(&format!("imagen inválida: {}", t.name())) };
    println!("; Hölle-ISA .himg v{} profile={} entry=0x{:08X} code_base=0x{:08X}",
        holle_isa_core::assembler::HIMG_VERSION, img.profile, img.entry_pc, img.code_base);
    for i in 0..img.code_words as usize {
        let addr = img.code_base + (i as u64) * 8;
        let w = img.word(i).unwrap_or(0);
        println!("{:08X}: {}", addr, fmt_ins(w));
    }
    println!("; RO_WEIGHTS addr=0x{:08X} len={}", img.weight_addr, img.weight_len);
    ExitCode::SUCCESS
}

fn parse_hex_u64(s: &str) -> Result<u64, String> {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    u64::from_str_radix(t, 16).map_err(|_| format!("máscara/hex inválido: {}", s))
}

fn parse_u64_dec(s: &str) -> Result<u64, String> {
    s.trim().parse::<u64>().map_err(|_| format!("entero inválido: {}", s))
}

fn cmd_run(args: &[String]) -> ExitCode {
    let mut img_path = String::new();
    let mut profile_path: Option<String> = None;
    let mut inject_anomaly = false;
    let mut inject_noise = false;
    let mut max_steps: u64 = 600;
    let mut cluster: u8 = 3;
    let mut bios_mask: Option<u64> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--profile" => { i += 1; if i >= args.len() { return die("falta valor de --profile"); } profile_path = Some(args[i].clone()); }
            "--cluster" => {
                i += 1; if i >= args.len() { return die("falta valor de --cluster"); }
                cluster = match args[i].parse::<u8>() { Ok(c) if c < 4 => c, _ => return die("--cluster debe ser 0..3") };
            }
            "--bios-mask" => {
                i += 1; if i >= args.len() { return die("falta valor de --bios-mask"); }
                bios_mask = match parse_hex_u64(&args[i]) { Ok(v) => Some(v), Err(e) => return die(&e) };
            }
            "--inject-anomaly" => inject_anomaly = true,
            "--inject-qpu-noise" => inject_noise = true,
            "--max-steps" => { i += 1; if i >= args.len() { return die("falta valor de --max-steps"); } max_steps = args[i].parse().unwrap_or(600); }
            s if s.starts_with('-') => return die("opción desconocida en run"),
            s => { if img_path.is_empty() { img_path = s.to_string(); } else { return die("argumento extra en run"); } }
        }
        i += 1;
    }
    if img_path.is_empty() { return die("uso: holle-cli run <archivo.himg> [--profile <archivo.qprf>] [--cluster 0..3] [--inject-anomaly] [--inject-qpu-noise]"); }
    let bytes = match fs::read(&img_path) { Ok(b) => b, Err(e) => return die(&format!("no se puede leer {}: {}", img_path, e)) };
    let img = match parse_image(&bytes) { Ok(i) => i, Err(t) => return die(&format!("imagen inválida: {}", t.name())) };
    let profile = match &profile_path {
        Some(p) => match profile_from_file(p) { Ok(q) => q, Err(e) => return die(&e) },
        None => builtin_profile(img.profile),
    };
    let mut boxed = Box::<Vm>::new_uninit();
    unsafe {
        init_in_place(boxed.as_mut_ptr(), profile);
        let mut vm = boxed.assume_init();
        vm.set_inject_anomaly(inject_anomaly);
        vm.set_inject_qpu_noise(inject_noise);
        if let Some(m) = bios_mask { vm.set_bios_brick_mask(m); }
        if let Err(t) = vm.load_image_ref(&img, cluster) { eprintln!("error de carga: {}", t.name()); return ExitCode::from(3); }
        let res = vm.run_cluster(cluster, max_steps);
        println!("run profile={} cluster={} steps={} cycles_cluster{}={} cycles_total={}",
            vm.profile.name(), cluster, vm.total_steps, cluster, vm.clusters[cluster as usize].cycles, vm.total_cycles);
        println!("trap={} halted={} saved_cycles_opt={}",
            vm.trap().map(|t| t.name()).unwrap_or("none"),
            vm.clusters[cluster as usize].halted, img.flags >> 8);
        let mut sealed = Vec::new();
        let mut isolated = Vec::new();
        for (p, perm) in vm.clusters[cluster as usize].pages.iter().enumerate() {
            if *perm == holle_isa_core::vm::PagePerm::Sealed { sealed.push(p); }
            if *perm == holle_isa_core::vm::PagePerm::Isolated { isolated.push(p); }
        }
        println!("pages_sealed={:?} pages_isolated={:?}", sealed, isolated);
        println!("qpu: gates={} meas={} elapsed_ns={} total_ns={} budget_ns={} last_syndrome=0x{:02X}",
            vm.qpu.gates, vm.qpu.measurements, vm.qpu.elapsed_ns, vm.qpu.total_ns,
            vm.profile.coherence_ns, vm.qpu.last_syndrome);
        for r in 0..4 {
            let c = &vm.clusters[cluster as usize];
            println!("C{} regs R{}..R{}: {:016X} {:016X} {:016X} {:016X}",
                cluster, r * 4, r * 4 + 3, c.r[r * 4], c.r[r * 4 + 1], c.r[r * 4 + 2], c.r[r * 4 + 3]);
        }
        println!("C{} tensor lanes:", cluster);
        for t in 0..8 {
            let tr = &vm.clusters[cluster as usize].t[t].re;
            let ti = &vm.clusters[cluster as usize].t[t].im;
            println!("  T{}: [{:.4}, {:.4}, {:.4}, {:.4}] im=[{:.4}, {:.4}]",
                t, tr[0], tr[1], tr[2], tr[3], ti[0], ti[1]);
        }
        println!("  ACC0: [{:.4}, {:.4}] ACC1: [{:.4}]", vm.clusters[cluster as usize].acc[0].re[0],
            vm.clusters[cluster as usize].acc[0].re[1], vm.clusters[cluster as usize].acc[1].re[0]);
        if let Err(t) = res { eprintln!("trap arquitectónico: {}", t.name()); }
    }
    ExitCode::SUCCESS
}

fn cmd_assemble_chip(args: &[String]) -> ExitCode {
    let mut bricks = String::new();
    let mut bios_mask: u64 = 0x0000_0000_0000_140F;
    let mut output = String::new();
    let mut socket_path = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--bricks" => { i += 1; if i >= args.len() { return die("falta valor de --bricks"); } bricks = args[i].clone(); }
            "--bios-mask" => {
                i += 1; if i >= args.len() { return die("falta valor de --bios-mask"); }
                bios_mask = match parse_hex_u64(&args[i]) { Ok(v) => v, Err(e) => return die(&e) };
            }
            "-o" => { i += 1; if i >= args.len() { return die("falta valor de -o"); } output = args[i].clone(); }
            "--socket" => { i += 1; if i >= args.len() { return die("falta valor de --socket"); } socket_path = args[i].clone(); }
            s if s.starts_with('-') => return die("opción desconocida en assemble-chip"),
            _ => return die("argumento extra en assemble-chip"),
        }
        i += 1;
    }
    if bricks.is_empty() || output.is_empty() {
        return die("uso: holle-cli assemble-chip --bricks c3,c0,systolic,noc_ring,qpu_bridge --bios-mask <hex> -o <rtl/holle_assembled_chip.v> [--socket <rtl/holle_gen9_socket.v>]");
    }
    if socket_path.is_empty() {
        let dir = std::path::Path::new(&output).parent().unwrap_or_else(|| std::path::Path::new("."));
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
    println!("assemble-chip OK: {} ({} bytes) + {} ({} bytes)",
        output, report.chip_len, socket_path, report.socket_len);
    println!("flags=0x{:X} bios_mask=0x{:016X}", report.flags, report.bios_mask);
    ExitCode::SUCCESS
}

fn cmd_export_hex(args: &[String]) -> ExitCode {
    let mut input = String::new();
    let mut outdir = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--outdir" => { i += 1; if i >= args.len() { return die("falta valor de --outdir"); } outdir = args[i].clone(); }
            s if s.starts_with('-') => return die("opción desconocida en export-hex"),
            s => { if input.is_empty() { input = s.to_string(); } else { return die("argumento extra en export-hex"); } }
        }
        i += 1;
    }
    if input.is_empty() || outdir.is_empty() {
        return die("uso: holle-cli export-hex <archivo.himg> --outdir <dir>");
    }
    let bytes = match fs::read(&input) { Ok(b) => b, Err(e) => return die(&format!("no se puede leer {}: {}", input, e)) };
    let img = match parse_image(&bytes) { Ok(i) => i, Err(t) => return die(&format!("imagen inválida: {}", t.name())) };
    if let Err(e) = fs::create_dir_all(&outdir) { return die(&format!("no se puede crear {}: {}", outdir, e)); }
    let mut code_hex = String::new();
    for i in 0..img.code_words as usize {
        let w = match img.word(i) { Some(v) => v, None => 0 };
        code_hex.push_str(&format!("{:016X}\n", w));
    }
    let mut weight_hex = String::new();
    let mut wwords = 0usize;
    if img.weight_len > 0 {
        let wb = img.weight_bytes;
        let mut off = 0usize;
        while off < wb.len() {
            let mut b = [0u8; 8];
            let n = if wb.len() - off < 8 { wb.len() - off } else { 8 };
            b[..n].copy_from_slice(&wb[off..off + n]);
            weight_hex.push_str(&format!("{:016X}\n", u64::from_le_bytes(b)));
            off += 8;
            wwords += 1;
        }
    }
    let code_path = std::path::Path::new(&outdir).join("code.hex");
    let weight_path = std::path::Path::new(&outdir).join("weights.hex");
    if let Err(e) = fs::write(&code_path, code_hex) { return die(&format!("no se puede escribir {}: {}", code_path.display(), e)); }
    if let Err(e) = fs::write(&weight_path, weight_hex) { return die(&format!("no se puede escribir {}: {}", weight_path.display(), e)); }
    println!("export-hex OK: {} palabras -> {} ; {} bytes pesos ({} palabras) -> {}",
        img.code_words, code_path.display(), img.weight_len, wwords, weight_path.display());
    ExitCode::SUCCESS
}

fn write_trace_line(out: &mut String, kind: char, c: &holle_isa_core::vm::Cluster,
                    pc: u64, word: u64, cyc: u64, total: u64, trap: u8) {
    out.push_str(&format!("{} {:016X} {:016X} {} {} {:02X}",
        kind, pc, word, cyc, total, trap));
    for r in 0..16 { out.push_str(&format!(" {:016X}", c.r[r])); }
    for s in 0..8 { out.push_str(&format!(" {:08X}", c.sp[s])); }
    out.push('\n');
}

fn cmd_trace_ref(args: &[String]) -> ExitCode {
    let mut img_path = String::new();
    let mut profile_path: Option<String> = None;
    let mut output = String::new();
    let mut cluster: u8 = 3;
    let mut inject_anomaly = false;
    let mut inject_noise = false;
    let mut max_steps: u64 = 600;
    let mut bios_mask: Option<u64> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--profile" => { i += 1; if i >= args.len() { return die("falta valor de --profile"); } profile_path = Some(args[i].clone()); }
            "--cluster" => {
                i += 1; if i >= args.len() { return die("falta valor de --cluster"); }
                cluster = match args[i].parse::<u8>() { Ok(c) if c < 4 => c, _ => return die("--cluster debe ser 0..3") };
            }
            "--bios-mask" => {
                i += 1; if i >= args.len() { return die("falta valor de --bios-mask"); }
                bios_mask = match parse_hex_u64(&args[i]) { Ok(v) => Some(v), Err(e) => return die(&e) };
            }
            "--inject-anomaly" => inject_anomaly = true,
            "--inject-qpu-noise" => inject_noise = true,
            "--max-steps" => {
                i += 1; if i >= args.len() { return die("falta valor de --max-steps"); }
                max_steps = match parse_u64_dec(&args[i]) { Ok(v) => v, Err(e) => return die(&e) };
            }
            "-o" => { i += 1; if i >= args.len() { return die("falta valor de -o"); } output = args[i].clone(); }
            s if s.starts_with('-') => return die("opción desconocida en trace-ref"),
            s => { if img_path.is_empty() { img_path = s.to_string(); } else { return die("argumento extra en trace-ref"); } }
        }
        i += 1;
    }
    if img_path.is_empty() || output.is_empty() {
        return die("uso: holle-cli trace-ref <archivo.himg> [--profile <archivo.qprf>] [--cluster 0..3] [--bios-mask <hex>] [--inject-anomaly] [--inject-qpu-noise] [--max-steps N] -o <ref_trace.txt>");
    }
    let bytes = match fs::read(&img_path) { Ok(b) => b, Err(e) => return die(&format!("no se puede leer {}: {}", img_path, e)) };
    let img = match parse_image(&bytes) { Ok(i) => i, Err(t) => return die(&format!("imagen inválida: {}", t.name())) };
    let profile = match &profile_path {
        Some(p) => match profile_from_file(p) { Ok(q) => q, Err(e) => return die(&e) },
        None => builtin_profile(img.profile),
    };
    let mut out = String::new();
    let mut retired = 0u64;
    let mut trapped = false;
    let mut boxed = Box::<Vm>::new_uninit();
    unsafe {
        init_in_place(boxed.as_mut_ptr(), profile);
        let mut vm = boxed.assume_init();
        vm.set_inject_anomaly(inject_anomaly);
        vm.set_inject_qpu_noise(inject_noise);
        if let Some(m) = bios_mask { vm.set_bios_brick_mask(m); }
        if let Err(t) = vm.load_image_ref(&img, cluster) { eprintln!("error de carga: {}", t.name()); return ExitCode::from(3); }
        if let Err(t) = vm.set_current(cluster) { eprintln!("cluster inválido: {}", t.name()); return ExitCode::from(3); }
        let mut steps = 0u64;
        while steps < max_steps && !vm.clusters[cluster as usize].halted && vm.last_trap == 0 {
            let c = &vm.clusters[cluster as usize];
            let pc = c.pc;
            let word = if pc % 8 == 0 && (pc as usize) + 8 <= holle_isa_core::vm::SRAM_SIZE {
                let mut b = [0u8; 8];
                b.copy_from_slice(&c.mem[pc as usize..pc as usize + 8]);
                u64::from_le_bytes(b)
            } else { 0 };
            let prev_cycles = c.cycles;
            let res = vm.step();
            match res {
                Ok(()) => {
                    let c2 = &vm.clusters[cluster as usize];
                    let delta = c2.cycles - prev_cycles;
                    write_trace_line(&mut out, 'R', c2, pc, word, delta, vm.total_cycles, 0);
                    retired += 1;
                    steps += 1;
                }
                Err(t) => {
                    let c2 = &vm.clusters[cluster as usize];
                    write_trace_line(&mut out, 'T', c2, pc, word, 0, vm.total_cycles, t as u8);
                    trapped = true;
                    break;
                }
            }
        }
    }
    if let Err(e) = fs::write(&output, out) {
        return die(&format!("no se puede escribir {}: {}", output, e));
    }
    println!("trace-ref OK: {} (retiradas={}, trap={})", output, retired, trapped);
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 { return die("uso: holle-cli <build|run|disasm|assemble-chip|export-hex|trace-ref> ..."); }
    match args[1].as_str() {
        "build" => cmd_build(&args[2..]),
        "run" => cmd_run(&args[2..]),
        "disasm" => cmd_disasm(&args[2..]),
        "assemble-chip" => cmd_assemble_chip(&args[2..]),
        "export-hex" => cmd_export_hex(&args[2..]),
        "trace-ref" => cmd_trace_ref(&args[2..]),
        _ => die("subcomando desconocido (build|run|disasm|assemble-chip|export-hex|trace-ref)"),
    }
}
