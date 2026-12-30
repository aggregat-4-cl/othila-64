//! Preprocesador Circuit-Flow: cajas `[ MNEMÓNICO ... ]` unidas por rieles
//! `──►` se desazucaran a una instrucción canónica por caja, sin asignar
//! memoria dinámica. Los operandos van dentro de la caja para que la
//! expansión sea LL(1) y no ambigua.

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FlowError {
    pub line: u32,
    pub col: u32,
    pub code: &'static str,
}

fn map_base(base: &str) -> Option<&'static str> {
    let b = base.trim();
    macro_rules! m {
        ($s:literal, $v:literal) => { if b.eq_ignore_ascii_case($s) { return Some($v); } };
    }
    m!("NOP", "nop"); m!("MOV", "mov"); m!("ADD", "add"); m!("SUB", "sub");
    m!("CMP", "cmp"); m!("JMP", "jmp"); m!("BEQ", "beq"); m!("BNE", "bne");
    m!("LD64", "ld64"); m!("ST64", "st64"); m!("IRET", "iret"); m!("HALT", "halt");
    m!("LOAD", "tload"); m!("TLOAD", "tload"); m!("STORE", "tstore"); m!("TSTORE", "tstore");
    m!("DMA_PREF", "dma.pref"); m!("SYS_MMUL", "sys.mmul"); m!("MMUL", "sys.mmul");
    m!("SYS_FUSED", "sys.fused"); m!("SYS_64X64", "sys.fused"); m!("SYS_ATTN", "sys.attn");
    m!("SYNC_MEM", "sync.mem"); m!("SYNC_SYS", "sync.sys"); m!("SYNC_NOC", "sync.noc");
    m!("NOC_TX", "noc.tx"); m!("NOC_RX", "noc.rx"); m!("TELEM_RD", "telem.rd");
    m!("KRN_ACT_IF", "krn.act.if"); m!("MMU_SEAL", "mmu.seal"); m!("CLK_GATE", "clk.gate");
    m!("QPU_TOPO", "qpu.topo"); m!("QPU_GATE", "qpu.gate"); m!("QPU_MEAS", "qpu.meas");
    m!("QPU_SYNC", "qpu.sync"); m!("MATH_FFT", "math.fft"); m!("MATH_CORDIC", "math.cordic");
    m!("MATH_PDE", "math.pde"); m!("QPU_CONTRACT", "qpu.contract"); m!("BIO_ALIGN", "bio.align");
    m!("BIO_STOCH", "bio.stoch"); m!("GEO_PYTH", "geo.pyth"); m!("GEO_VEC", "geo.vec");
    m!("GEO_QUAD", "geo.quad"); m!("GEO_PROJ", "geo.proj");
    None
}

fn translate_token(tok: &str) -> Option<&'static str> {
    let (base, suffix_idx) = match tok.find('.') {
        Some(p) => (&tok[..p], Some(p)),
        None => (tok, None),
    };
    let mapped = map_base(base)?;
    // Se conserva el sufijo de modificadores tal cual (`.i4.relu.rms`, etc.).
    let _ = suffix_idx;
    Some(mapped)
}

fn push_bytes(out: &mut [u8], n: &mut usize, src: &[u8]) -> Result<(), FlowError> {
    if *n + src.len() > out.len() {
        return Err(FlowError { line: 0, col: 0, code: "CF_BUFFER_FULL" });
    }
    out[*n..*n + src.len()].copy_from_slice(src);
    *n += src.len();
    Ok(())
}

/// Convierte un fuente Circuit-Flow en texto `.hisa` canónico.
pub fn preprocess(src: &str, out: &mut [u8]) -> Result<usize, FlowError> {
    let mut n = 0usize;
    let mut line_no = 0u32;
    for raw_line in src.split('\n') {
        line_no += 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim_start();
        // Los comentarios no participan en la detección de cajas: un `[` tras
        // `;` es texto libre y nunca abre una caja Circuit-Flow.
        let code_part = match line.find(';') { Some(p) => &line[..p], None => line };
        if trimmed.starts_with(';') || !code_part.contains('[') {
            push_bytes(out, &mut n, line.as_bytes())?;
            push_bytes(out, &mut n, b"\n")?;
            continue;
        }
        // Etiqueta opcional antes de la primera caja: `label: [ ... ]`.
        if let Some(first) = code_part.find('[') {
            let prefix = code_part[..first].trim();
            if prefix.ends_with(':') {
                push_bytes(out, &mut n, prefix.as_bytes())?;
                push_bytes(out, &mut n, b"\n")?;
            }
        }
        let bytes = code_part.as_bytes();
        let mut i = 0usize;
        let mut emitted = 0usize;
        while i < bytes.len() {
            if bytes[i] != b'[' { i += 1; continue; }
            // Un operando de memoria `[SPn, #off]` no es una caja Circuit-Flow.
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') { j += 1; }
            if j + 2 < bytes.len()
                && (bytes[j] == b'S' || bytes[j] == b's')
                && (bytes[j + 1] == b'P' || bytes[j + 1] == b'p')
                && bytes[j + 2].is_ascii_digit()
            {
                i += 1;
                continue;
            }
            // Encontrar el `]` exterior respetando corchetes anidados de memoria.
            let start = i + 1;
            let mut depth = 1u32;
            i += 1;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'[' { depth += 1; }
                else if bytes[i] == b']' { depth -= 1; }
                i += 1;
            }
            if depth != 0 {
                return Err(FlowError { line: line_no, col: start as u32, code: "CF_UNCLOSED_BOX" });
            }
            let end = i - 1;
            let content = core::str::from_utf8(&bytes[start..end])
                .map_err(|_| FlowError { line: line_no, col: start as u32, code: "CF_UTF8" })?
                .trim();
            if content.is_empty() {
                return Err(FlowError { line: line_no, col: start as u32, code: "CF_EMPTY_BOX" });
            }
            // Separar mnemónico (primer token) del resto de operandos.
            let split = content.find(char::is_whitespace).unwrap_or(content.len());
            let tok = &content[..split];
            let rest = content[split..].trim_start();
            let (base, suffix) = match tok.find('.') {
                Some(p) => (&tok[..p], &tok[p..]),
                None => (tok, ""),
            };
            if tok.len() + suffix.len() > 48 {
                return Err(FlowError { line: line_no, col: start as u32, code: "CF_MNEMONIC" });
            }
            if let Some(m) = map_base(base) {
                // El sufijo pertenece al token original: se conserva completo.
                push_bytes(out, &mut n, m.as_bytes())?;
                push_bytes(out, &mut n, suffix.as_bytes())?;
            } else {
                // Caja ya escrita en forma canónica (minúsculas): se conserva.
                push_bytes(out, &mut n, tok.as_bytes())?;
            }
            if !rest.is_empty() {
                push_bytes(out, &mut n, b" ")?;
                push_bytes(out, &mut n, rest.as_bytes())?;
            }
            push_bytes(out, &mut n, b"\n")?;
            emitted += 1;
        }
        if emitted == 0 {
            // Línea sin cajas reales: se conserva.
            push_bytes(out, &mut n, line.as_bytes())?;
            push_bytes(out, &mut n, b"\n")?;
        }
    }
    Ok(n)
}
