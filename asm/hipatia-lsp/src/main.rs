//! Hipatia LSP — servidor JSON-RPC por stdio para Othila 64.
//!
//! Reutiliza el parser/verificador `#![no_std]` de `holle-isa-core`
//! (`verify_othila`, `PRIMITIVES`, `parse_profile_text`) y el ensamblador
//! determinista para `.hisa`. Sin dependencias externas: parser y emisor JSON
//! mínimos sobre `std`. Soporta `.oth`, `.hisa` y `.qprf`.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::ExitCode;

use holle_isa_core::assembler::assemble;
use holle_isa_core::diag::Diagnostic;
use holle_isa_core::othila_compiler::{
    check_othila, inspect_othila, othila_code_name, parse_profile_text, EMPTY_HOVER_INFO,
    PRIMITIVES,
};
use holle_isa_core::qprofile::QProfile;

// -------------------------------------------------------------------------
// JSON mínimo (parseo y emisión)
// -------------------------------------------------------------------------

#[allow(dead_code)]
#[derive(Clone, Debug)]
enum Json {
    Null,
    Bool(bool),
    Num(i64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        if let Json::Obj(items) = self {
            for (k, v) in items {
                if k == key { return Some(v); }
            }
        }
        None
    }
    fn as_str(&self) -> Option<&str> {
        if let Json::Str(s) = self { Some(s) } else { None }
    }
    fn as_i64(&self) -> Option<i64> {
        if let Json::Num(n) = self { Some(*n) } else { None }
    }
    fn as_arr(&self) -> Option<&[Json]> {
        if let Json::Arr(a) = self { Some(a) } else { None }
    }
}

struct JParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> JParser<'a> {
    fn new(s: &'a str) -> Self { Self { b: s.as_bytes(), i: 0 } }
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }
    fn parse(&mut self) -> Result<Json, String> {
        self.ws();
        if self.i >= self.b.len() { return Err("JSON vacío".into()); }
        let v = self.value()?;
        Ok(v)
    }
    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        if self.i >= self.b.len() { return Err("fin inesperado".into()); }
        match self.b[self.i] {
            b'n' => { self.lit("null")?; Ok(Json::Null) }
            b't' => { self.lit("true")?; Ok(Json::Bool(true)) }
            b'f' => { self.lit("false")?; Ok(Json::Bool(false)) }
            b'"' => Ok(Json::Str(self.string()?)),
            b'[' => {
                self.i += 1;
                let mut out = Vec::new();
                self.ws();
                if self.i < self.b.len() && self.b[self.i] == b']' { self.i += 1; return Ok(Json::Arr(out)); }
                loop {
                    out.push(self.value()?);
                    self.ws();
                    if self.i >= self.b.len() { return Err("array sin cerrar".into()); }
                    if self.b[self.i] == b',' { self.i += 1; continue; }
                    if self.b[self.i] == b']' { self.i += 1; break; }
                    return Err("separador de array inválido".into());
                }
                Ok(Json::Arr(out))
            }
            b'{' => {
                self.i += 1;
                let mut out = Vec::new();
                self.ws();
                if self.i < self.b.len() && self.b[self.i] == b'}' { self.i += 1; return Ok(Json::Obj(out)); }
                loop {
                    self.ws();
                    if self.i >= self.b.len() || self.b[self.i] != b'"' { return Err("clave JSON inválida".into()); }
                    let k = self.string()?;
                    self.ws();
                    if self.i >= self.b.len() || self.b[self.i] != b':' { return Err("falta ':' en objeto".into()); }
                    self.i += 1;
                    let v = self.value()?;
                    out.push((k, v));
                    self.ws();
                    if self.i >= self.b.len() { return Err("objeto sin cerrar".into()); }
                    if self.b[self.i] == b',' { self.i += 1; continue; }
                    if self.b[self.i] == b'}' { self.i += 1; break; }
                    return Err("separador de objeto inválido".into());
                }
                Ok(Json::Obj(out))
            }
            b'-' | b'0'..=b'9' => {
                let start = self.i;
                if self.b[self.i] == b'-' { self.i += 1; }
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() { self.i += 1; }
                // Ignora parte fraccionaria/exponente si algún cliente la envía.
                if self.i < self.b.len() && self.b[self.i] == b'.' {
                    self.i += 1;
                    while self.i < self.b.len() && self.b[self.i].is_ascii_digit() { self.i += 1; }
                }
                if self.i < self.b.len() && (self.b[self.i] == b'e' || self.b[self.i] == b'E') {
                    self.i += 1;
                    if self.i < self.b.len() && (self.b[self.i] == b'+' || self.b[self.i] == b'-') { self.i += 1; }
                    while self.i < self.b.len() && self.b[self.i].is_ascii_digit() { self.i += 1; }
                }
                let txt = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| "número UTF-8 inválido")?;
                let n: i64 = txt.parse().unwrap_or(0);
                Ok(Json::Num(n))
            }
            _ => Err("token JSON inválido".into()),
        }
    }
    fn lit(&mut self, w: &str) -> Result<(), String> {
        if self.b[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Ok(())
        } else { Err("literal JSON inválido".into()) }
    }
    fn string(&mut self) -> Result<String, String> {
        self.i += 1; // "
        let mut out = String::new();
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            if c == b'"' { return Ok(out); }
            if c == b'\\' {
                if self.i >= self.b.len() { return Err("escape sin terminar".into()); }
                let e = self.b[self.i]; self.i += 1;
                match e {
                    b'"' => out.push('"'), b'\\' => out.push('\\'), b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'), b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'), b'r' => out.push('\r'), b't' => out.push('\t'),
                    b'u' => {
                        if self.i + 4 > self.b.len() { return Err("\\u incompleto".into()); }
                        let hex = std::str::from_utf8(&self.b[self.i..self.i + 4]).map_err(|_| "\\u inválido")?;
                        self.i += 4;
                        let cp = u32::from_str_radix(hex, 16).unwrap_or(0xFFFD);
                        out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                    }
                    _ => out.push('?'),
                }
            } else if c < 0x80 {
                out.push(c as char);
            } else {
                // Reensambla UTF-8 multibyte.
                let start = self.i - 1;
                let need = if c & 0xE0 == 0xC0 { 1 } else if c & 0xF0 == 0xE0 { 2 } else { 3 };
                if start + 1 + need > self.b.len() { return Err("UTF-8 truncado".into()); }
                let s = std::str::from_utf8(&self.b[start..start + 1 + need]).map_err(|_| "UTF-8 inválido")?;
                out.push_str(s);
                self.i = start + 1 + need;
            }
        }
        Err("cadena JSON sin cerrar".into())
    }
}

fn jesc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}
fn jstr(s: &str) -> String { format!("\"{}\"", jesc(s)) }
fn jid(id: &Option<Json>) -> String {
    match id {
        Some(Json::Num(n)) => n.to_string(),
        Some(Json::Str(s)) => jstr(s),
        Some(Json::Null) | None => "null".to_string(),
        Some(_) => "null".to_string(),
    }
}

// -------------------------------------------------------------------------
// Documentos y diagnósticos
// -------------------------------------------------------------------------

#[derive(Clone)]
struct Doc {
    uri: String,
    language: String,
    text: String,
    version: i64,
}

struct Server {
    docs: HashMap<String, Doc>,
    order: Vec<String>,
    active_profile: QProfile,
    shutdown: bool,
}

impl Server {
    fn new() -> Self {
        Self {
            docs: HashMap::new(),
            order: Vec::new(),
            active_profile: QProfile::silicon_gen9(),
            shutdown: false,
        }
    }

    fn lang_from(uri: &str, hint: &str) -> String {
        if hint == "othila" || hint == "othila64" { return "othila".into(); }
        if hint == "hisa" || hint == "holle-isa" { return "hisa".into(); }
        if hint == "qprf" { return "qprf".into(); }
        let low = uri.to_ascii_lowercase();
        if low.ends_with(".oth") { "othila".into() }
        else if low.ends_with(".hisa") { "hisa".into() }
        else if low.ends_with(".qprf") || low.ends_with(".qdrv") { "qprf".into() }
        else { "othila".into() }
    }

    fn diag_json(d: &Diagnostic) -> String {
        let line = if d.line > 0 { d.line - 1 } else { 0 };
        let col = if d.column > 0 { d.column - 1 } else { 0 };
        let end_line = if d.end_line > 0 { d.end_line - 1 } else { line };
        let end_col = if d.end_column > 0 { d.end_column - 1 } else { col.saturating_add(1) };
        let sev = if d.is_warning() { 2 } else { 1 };
        let cname = format!("{}{:04}", if d.is_warning() { 'W' } else { 'E' }, d.code);
        let mut msg = format!("{} ({}): {}", cname, othila_code_name(d.code), d.message());
        if !d.help().is_empty() {
            msg.push_str(&format!(" — ayuda: {}", d.help()));
        }
        let range = format!(
            "{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}}",
            line, col, end_line, end_col);
        format!(
            "{{\"range\":{},\"severity\":{},\"code\":{},\"code_name\":{},\"source\":\"hipatia-lsp\",\"message\":{},\"help\":{}}}",
            range, sev, d.code, jstr(&cname), jstr(&msg), jstr(d.help())
        )
    }

    fn diagnostics_for(&self, doc: &Doc) -> Vec<String> {
        let mut out = Vec::new();
        match doc.language.as_str() {
            "qprf" => {
                if let Err(e) = parse_profile_text(&doc.text) {
                    out.push(Self::diag_json(&e));
                }
            }
            "hisa" => {
                let mut image = vec![0u8; 2 * 1024 * 1024];
                if let Err(d) = assemble(&doc.text, self.active_profile.name(), 0, &mut image) {
                    out.push(Self::diag_json(&d));
                }
            }
            _ => {
                // Publica todos los diagnósticos (múltiples) con rangos reales.
                // Las advertencias (p. ej. W2010) se muestran en `hipatia-64 check`.
                let ds = check_othila(&doc.text, &self.active_profile);
                for i in 0..ds.len {
                    if ds.items[i].is_error() {
                        out.push(Self::diag_json(&ds.items[i]));
                    }
                }
            }
        }
        out
    }

    fn collect_profile(&mut self, doc: &Doc) {
        if doc.language != "qprf" { return; }
        if let Ok(p) = parse_profile_text(&doc.text) {
            self.active_profile = p;
        }
    }

    fn publish(&self, doc: &Doc) -> String {
        let ds = self.diagnostics_for(doc);
        format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":{},\"version\":{},\"diagnostics\":[{}]}}}}",
            jstr(&doc.uri), doc.version, ds.join(",")
        )
    }

    fn handle(&mut self, msg: &Json) -> Vec<String> {
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let id = msg.get("id").cloned();
        let params = msg.get("params");
        match method {
            "initialize" => {
                let result = "{\"capabilities\":{\"textDocumentSync\":1,\"completionProvider\":{\"triggerCharacters\":[\":\",\".\",\"_\"]},\"hoverProvider\":true},\"serverInfo\":{\"name\":\"hipatia-lsp\",\"version\":\"1.0.0\"}}";
                vec![format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}", jid(&id), result)]
            }
            "initialized" => Vec::new(),
            "shutdown" => {
                self.shutdown = true;
                vec![format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":null}}", jid(&id))]
            }
            "exit" => Vec::new(),
            "textDocument/didOpen" | "textDocument/didChange" | "textDocument/didClose" => {
                let td = params.and_then(|p| p.get("textDocument"));
                let uri = td.and_then(|t| t.get("uri")).and_then(|u| u.as_str()).unwrap_or("").to_string();
                if uri.is_empty() { return Vec::new(); }
                if method == "textDocument/didClose" {
                    self.docs.remove(&uri);
                    self.order.retain(|u| u != &uri);
                    // didClose: diagnostics vacíos.
                    let txt = format!(
                        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":{},\"diagnostics\":[]}}}}",
                        jstr(&uri));
                    return vec![txt];
                }
                let version = td.and_then(|t| t.get("version")).and_then(|v| v.as_i64()).unwrap_or(0);
                let mut text = String::new();
                if method == "textDocument/didOpen" {
                    let hint = td.and_then(|t| t.get("languageId")).and_then(|v| v.as_str()).unwrap_or("");
                    text = td.and_then(|t| t.get("text")).and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let lang = Self::lang_from(&uri, hint);
                    self.docs.insert(uri.clone(), Doc { uri: uri.clone(), language: lang, text, version });
                    if !self.order.contains(&uri) { self.order.push(uri.clone()); }
                } else {
                    let changes = params.and_then(|p| p.get("contentChanges")).and_then(|c| c.as_arr());
                    if let Some(changes) = changes {
                        if let Some(last) = changes.last() {
                            if let Some(t) = last.get("text").and_then(|v| v.as_str()) {
                                text = t.to_string();
                            }
                        }
                    }
                    if let Some(d) = self.docs.get_mut(&uri) {
                        if !text.is_empty() || changes.map_or(false, |c| !c.is_empty()) {
                            d.text = text;
                        }
                        d.version = version;
                    }
                }
                let doc = match self.docs.get(&uri) { Some(d) => d.clone(), None => return Vec::new() };
                self.collect_profile(&doc);
                let mut out = vec![self.publish(&doc)];
                // Si cambia un perfil activo, re-publicar diagnósticos de los .oth abiertos.
                if doc.language == "qprf" {
                    let uris: Vec<String> = self.order.iter().filter(|u| *u != &uri).cloned().collect();
                    for u in uris {
                        if let Some(d) = self.docs.get(&u) {
                            if d.language == "othila" { out.push(self.publish(d)); }
                        }
                    }
                }
                out
            }
            "textDocument/completion" => {
                let result = self.completion_json();
                vec![format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}", jid(&id), result)]
            }
            "textDocument/hover" => {
                let uri = params.and_then(|p| p.get("textDocument")).and_then(|t| t.get("uri")).and_then(|u| u.as_str()).unwrap_or("");
                let pos = params.and_then(|p| p.get("position"));
                let line = pos.and_then(|p| p.get("line")).and_then(|v| v.as_i64()).unwrap_or(0);
                let ch = pos.and_then(|p| p.get("character")).and_then(|v| v.as_i64()).unwrap_or(0);
                let result = self.hover_json(uri, line as usize, ch as usize);
                vec![format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}", jid(&id), result)]
            }
            "$/cancelRequest" | "workspace/didChangeConfiguration" => Vec::new(),
            _ => {
                if let Some(id) = id {
                    vec![format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":-32601,\"message\":{}}}}}",
                        jid(&Some(id)), jstr(&format!("método no soportado: {}", method)))]
                } else { Vec::new() }
            }
        }
    }

    fn completion_json(&self) -> String {
        let mut items: Vec<String> = Vec::new();
        let kw = [
            ("#![cluster(", 14, "atributo de clúster Othila (0..3)"),
            ("use prelude::", 14, "importar plantilla estática sin overhead"),
            ("const", 14, "constante de compilación"), ("static", 14, "tensor estático en SRAM"),
            ("fn", 14, "función Othila"), ("let", 14, "variable local"),
            ("if", 14, "condicional"), ("else", 14, "rama alternativa"),
            ("when decision.exceeds(", 14, "kernel de decisión sobre máximo absoluto"),
            ("for", 14, "bucle con rango constante"), ("in", 14, "rango a..b"),
            ("return", 14, "retorno de función"), ("true", 14, "booleano"), ("false", 14, "booleano"),
        ];
        for (l, k, d) in kw {
            items.push(format!("{{\"label\":{},\"kind\":{},\"detail\":\"keyword Othila 64\",\"documentation\":{}}}", jstr(l), k, jstr(d)));
        }
        for r in 0..16u8 {
            let l = format!("R{}", r);
            items.push(format!("{{\"label\":{},\"kind\":6,\"detail\":\"registro escalar R0..R15\"}}", jstr(&l)));
        }
        for t in 0..8u8 {
            let l = format!("T{}", t);
            items.push(format!("{{\"label\":{},\"kind\":6,\"detail\":\"registro tensorial 64x64 T0..T7\"}}", jstr(&l)));
        }
        for a in 0..4u8 {
            let l = format!("ACC{}", a);
            items.push(format!("{{\"label\":{},\"kind\":6,\"detail\":\"acumulador tensorial ACC0..ACC3\"}}", jstr(&l)));
        }
        for s in 0..8u8 {
            let l = format!("SP{}", s);
            items.push(format!("{{\"label\":{},\"kind\":6,\"detail\":\"puntero SRAM SP0..SP7\"}}", jstr(&l)));
        }
        for c in ["C0", "C1", "C2", "C3", "C_QPU"] {
            items.push(format!("{{\"label\":{},\"kind\":21,\"detail\":\"selector de clúster\"}}", jstr(c)));
        }
        for (name, opcode, desc, cycles) in PRIMITIVES {
            items.push(format!(
                "{{\"label\":{},\"kind\":3,\"detail\":{},\"documentation\":{}}}",
                jstr(name),
                jstr(&format!("{} — ~{} ciclos", opcode, cycles)),
                jstr(desc)
            ));
        }
        for (name, detail) in [
            ("dense_i4", "prelude neural_blocks: rms_norm(relu(w @ x)) — 68 ciclos"),
            ("dense_relu_i4", "prelude neural_blocks: relu(w @ x) — 68 ciclos"),
            ("mlp_i4_2layer", "prelude neural_blocks: MLP .i4 de 2 capas fusión 68x2"),
            ("bloch_rotate", "prelude geo_quantum: math.cordic — 64 ciclos"),
            ("potential_quadratic", "prelude geo_quantum: geo.quad — 512 ciclos"),
            ("qec_syndrome_decode", "prelude geo_quantum: math.fft — 4096 ciclos"),
            ("bloch_norm", "prelude geo_quantum: geo.pyth.norm — 128 ciclos"),
            ("bloch_distance", "prelude geo_quantum: geo.pyth.dist — 128 ciclos"),
            ("vector_cross", "prelude geo_quantum: geo.vec.cross — 128 ciclos"),
            ("sys.fused", "fusión GEMM+epílogo (68 ciclos)"),
            ("relu", "epílogo fusionable de @"), ("silu", "epílogo fusionable de @"),
            ("gelu", "epílogo fusionable de @"), ("rms_norm", "epílogo de normalización RMS"),
        ] {
            items.push(format!("{{\"label\":{},\"kind\":3,\"detail\":{}}}", jstr(name), jstr(detail)));
        }
        format!("[{}]", items.join(","))
    }

    fn word_at(&self, uri: &str, line: usize, ch: usize) -> Option<(String, String, String)> {
        let doc = self.docs.get(uri)?;
        let src_line = doc.text.lines().nth(line)?;
        let chars: Vec<char> = src_line.chars().collect();
        if chars.is_empty() { return None; }
        let mut p = ch.min(chars.len().saturating_sub(1));
        let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == ':' || c == '.';
        if !is_word(chars[p]) {
            if p == 0 || !is_word(chars[p - 1]) { return None; }
            p -= 1;
        }
        let mut a = p;
        while a > 0 && is_word(chars[a - 1]) { a -= 1; }
        let mut b = p + 1;
        while b < chars.len() && is_word(chars[b]) { b += 1; }
        let mut w: String = chars[a..b].iter().collect();
        while w.ends_with(':') || w.ends_with('.') { w.pop(); }
        while w.starts_with(':') || w.starts_with('.') { w.remove(0); }
        // Si la posición cae tras "geo::" o "math::", el token es el prefijo.
        let wl = w.to_ascii_lowercase();
        Some((doc.language.clone(), w.clone(), wl))
    }

    fn oth_note_markdown(&self, uri: &str, line: usize) -> Option<String> {
        let doc = self.docs.get(uri)?;
        if doc.language == "othila" {
            let mut buf = [EMPTY_HOVER_INFO; 256];
            let n = inspect_othila(&doc.text, &self.active_profile, &mut buf).ok()?;
            let want_line = (line + 1) as u32;
            let mut hit: Option<usize> = None;
            for i in 0..n {
                let it = buf[i];
                if want_line >= it.line && want_line <= it.end_line { hit = Some(i); break; }
                if it.line <= want_line { hit = Some(i); }
            }
            let it = buf[hit?];
            let mut md = format!(
                "**Othila 64** — origen `línea {}:{}`–`{}:{}` (`{}`)\n\n- tipo inferido: `{}`\n- ciclos estimados: `{}`\n",
                it.line, it.col, it.end_line, it.end_col, it.kind(), it.ty(), it.cycles);
            let _ = &mut md;
            return Some(md);
        }
        if doc.language == "hisa" {
            let mut active: Option<(usize, String)> = None;
            for (idx, raw) in doc.text.lines().enumerate() {
                if idx > line + 1 { break; }
                let t = raw.trim();
                if let Some(rest) = t.strip_prefix(";@oth ") {
                    if let Some((span, label)) = rest.split_once(' ') {
                        active = Some((idx, format!("{} [{}]", span, label.trim())));
                    } else {
                        active = Some((idx, rest.to_string()));
                    }
                }
            }
            if let Some((hisa_line, span)) = active {
                return Some(format!(
                    "**Mapa de fuentes** — origen Othila `{}` (anotación `;@oth` en línea `.hisa` {})\n",
                    span, hisa_line + 1));
            }
        }
        None
    }

    fn hover_json(&self, uri: &str, line: usize, ch: usize) -> String {
        let map_md = self.oth_note_markdown(uri, line);
        let (lang, word, low) = match self.word_at(uri, line, ch) {
            Some(v) => v,
            None => {
                return match map_md {
                    Some(md) => format!("{{\"contents\":{{\"kind\":\"markdown\",\"value\":{}}},\"range\":{{\"start\":{{\"line\":{},\"character\":0}},\"end\":{{\"line\":{},\"character\":0}}}}}}",
                        jstr(&md), line, line),
                    None => "null".into(),
                };
            }
        };
        let markdown: Option<String> = if lang == "hisa" {
            let table: [(&str, &str); 18] = [
                ("sys.fused", "`sys.fused` — 68 ciclos, opcode 0x14 (fusión GEMM+epílogo)."),
                ("sys.mmul", "`sys.mmul` — 64 ciclos, opcode 0x13."),
                ("tload", "`tload` — 16 ciclos (1 en ráfaga), opcode 0x11."),
                ("tstore", "`tstore` — 16 ciclos, opcode 0x12."),
                ("geo.pyth.norm", "`geo.pyth.norm` — 128 ciclos, opcode 0x3A."),
                ("geo.pyth.dist", "`geo.pyth.dist` — 128 ciclos, opcode 0x3A."),
                ("geo.pyth.hyp", "`geo.pyth.hyp` — 128 ciclos, opcode 0x3A."),
                ("geo.pyth", "`geo.pyth` — 128 ciclos, opcode 0x3A."),
                ("geo.vec.cross", "`geo.vec.cross` — 128 ciclos, opcode 0x3B."),
                ("geo.quad", "`geo.quad` — 512 ciclos, opcode 0x3C."),
                ("math.fft", "`math.fft` — 4096 ciclos, opcode 0x40."),
                ("math.cordic", "`math.cordic` — 64 ciclos, opcode 0x41."),
                ("bio.align", "`bio.align` — 2048 ciclos, opcode 0x38."),
                ("noc.tx", "`noc.tx` — 32 ciclos, opcode 0x20; trama de 128 B."),
                ("mmu.seal", "`mmu.seal` — 32 ciclos, opcode 0x25; sólo Clúster C3."),
                ("clk.gate", "`clk.gate` — 8 ciclos, opcode 0x26; privilegio C3."),
                ("qpu.topo", "`qpu.topo` — abre ventana coherente, opcode 0x30."),
                ("qpu.meas", "`qpu.meas` — medición, opcode 0x32; consume READOUT_NS."),
            ];
            let mut hit = None;
            for (prefix, text) in table {
                if low == prefix || (low.starts_with(prefix) && matches!(low.as_bytes().get(prefix.len()), Some(b'.'))) {
                    hit = Some(text.to_string());
                    break;
                }
            }
            hit.or_else(|| {
                if low.starts_with("qpu.gate") {
                    Some("`qpu.gate` — puerta lógica, opcode 0x31; latencia = nativas × GATE_NS.".into())
                } else if low.starts_with("qpu.sync") {
                    Some("`qpu.sync` — cierra ventana, opcode 0x33; 1 ciclo.".into())
                } else if low.starts_with("telem.rd") {
                    Some("`telem.rd` — 8 ciclos (1 con sel=1), opcode 0x23.".into())
                } else if low.starts_with("krn.act.if") {
                    Some("`krn.act.if` — salto condicional por max|T| > umbral, opcode 0x24.".into())
                } else if low.starts_with("sync.") {
                    Some("`sync.*` — barrera de memoria/sistema/NoC, 1..4 ciclos.".into())
                } else { None }
            })
        } else {
            PRIMITIVES.iter().find(|(n, _, _, _)| n.eq_ignore_ascii_case(&word)).map(|(n, op, desc, cyc)| {
                format!("`{}` — {} — opcode `{}` — ~{} ciclos estimados.", n, desc, op, cyc)
            }).or_else(|| match low.as_str() {
                "dense_i4" => Some("`dense_i4` — prelude `neural_blocks`: `rms_norm(relu(w @ x))` → `sys.fused.i4.relu.rms`, 68 ciclos.".into()),
                "dense_relu_i4" => Some("`dense_relu_i4` — prelude `neural_blocks`: `relu(w @ x)` → `sys.fused.i4.relu`, 68 ciclos.".into()),
                "mlp_i4_2layer" => Some("`mlp_i4_2layer` — prelude `neural_blocks`: MLP `.i4` de 2 capas, 2 × `sys.fused.i4` = 136 ciclos.".into()),
                "bloch_rotate" => Some("`bloch_rotate` — prelude `geo_quantum`: `math.cordic.cfp16`, 64 ciclos.".into()),
                "potential_quadratic" => Some("`potential_quadratic` — prelude `geo_quantum`: `geo.quad`, 512 ciclos.".into()),
                "qec_syndrome_decode" => Some("`qec_syndrome_decode` — prelude `geo_quantum`: `math.fft.cfp16`, 4096 ciclos.".into()),
                "bloch_norm" => Some("`bloch_norm` — prelude `geo_quantum`: `geo.pyth.norm`, 128 ciclos.".into()),
                "bloch_distance" => Some("`bloch_distance` — prelude `geo_quantum`: `geo.pyth.dist`, 128 ciclos.".into()),
                "vector_cross" => Some("`vector_cross` — prelude `geo_quantum`: `geo.vec.cross`, 128 ciclos.".into()),
                "relu" | "silu" | "gelu" | "rms_norm" => Some(format!("`{}` — epílogo fusionable con `a @ b` → `sys.fused` de 68 ciclos.", word)),
                "for" => Some("`for i in 0..N` — bucle con límites constantes; el compilador asigna Ri y emite `cmp/beq`.".into()),
                "when" => Some("`when decision.exceeds(umbral)` — dispara con `krn.act.if T, Rthr, L`.".into()),
                "mmu::seal" => Some("`mmu::seal(page[, policy])` — política 1 sella, 2 aísla; exige `#![cluster(3)]`.".into()),
                "clk::gate" => Some("`clk::gate(Cdest, mask)` — exige `#![cluster(3)]`.".into()),
                "noc::send" => Some("`noc::send(Cdest, tensor, tag)` — empaqueta tensor y emite `noc.tx` + `sync.noc`.".into()),
                "qpu::meas" => Some("`qpu::meas(mask)` — devuelve `Tensor<i4>` y consume `READOUT_NS`.".into()),
                _ => None,
            })
        };
        let combined = match (map_md, markdown) {
            (Some(a), Some(b)) => Some(format!("{}\n{}", a, b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        match combined {
            Some(md) => format!("{{\"contents\":{{\"kind\":\"markdown\",\"value\":{}}},\"range\":{{\"start\":{{\"line\":{},\"character\":0}},\"end\":{{\"line\":{},\"character\":0}}}}}}",
                jstr(&md), line, line),
            None => "null".into(),
        }
    }
}

// -------------------------------------------------------------------------
// Transporte LSP stdio
// -------------------------------------------------------------------------

fn send(out: &mut impl Write, payload: &str) -> io::Result<()> {
    write!(out, "Content-Length: {}\r\n\r\n{}", payload.len(), payload)?;
    out.flush()
}

fn main() -> ExitCode {
    let stdin = io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let stdout = io::stdout();
    let mut writer = stdout.lock();
    let mut server = Server::new();
    loop {
        let mut content_len: Option<usize> = None;
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) => return ExitCode::SUCCESS,
                Ok(_) => {}
                Err(_) => return ExitCode::from(1),
            }
            let t = line.trim_end_matches(['\r', '\n']);
            if t.is_empty() { break; }
            if let Some(rest) = t.strip_prefix("Content-Length:") {
                content_len = rest.trim().parse::<usize>().ok();
            }
        }
        let n = match content_len { Some(n) => n, None => continue };
        let mut buf = vec![0u8; n];
        if reader.read_exact(&mut buf).is_err() { return ExitCode::SUCCESS; }
        let body = match std::str::from_utf8(&buf) { Ok(s) => s, Err(_) => continue };
        let msg = match JParser::new(body).parse() { Ok(m) => m, Err(_) => continue };
        let is_exit = msg.get("method").and_then(|m| m.as_str()) == Some("exit");
        let replies = server.handle(&msg);
        for r in replies {
            if send(&mut writer, &r).is_err() { return ExitCode::from(1); }
        }
        if is_exit {
            return if server.shutdown { ExitCode::SUCCESS } else { ExitCode::from(1) };
        }
    }
}
