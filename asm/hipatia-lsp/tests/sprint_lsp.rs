//! Pruebas LSP del Sprint P0/P1: publicación de múltiples diagnósticos con
//! rangos reales y hover con mapa de fuentes (origen, tipo inferido, ciclos).

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

fn jesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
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

struct Lsp {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Lsp {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_hipatia-lsp"))
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
            .spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self { child, stdin, stdout }
    }
    fn send(&mut self, body: &str) {
        write!(self.stdin, "Content-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
        self.stdin.flush().unwrap();
    }
    fn recv(&mut self) -> String {
        let mut len = 0usize;
        loop {
            let mut line = String::new();
            let n = self.stdout.read_line(&mut line).unwrap();
            assert!(n > 0, "EOF inesperado del LSP");
            let t = line.trim_end_matches(['\r', '\n']);
            if t.is_empty() { break; }
            if let Some(rest) = t.strip_prefix("Content-Length:") {
                len = rest.trim().parse().unwrap();
            }
        }
        let mut buf = vec![0u8; len];
        self.stdout.read_exact(&mut buf).unwrap();
        String::from_utf8(buf).unwrap()
    }
    fn open(&mut self, uri: &str, lang: &str, version: i64, text: &str) -> String {
        let body = format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"{}\",\"languageId\":\"{}\",\"version\":{},\"text\":\"{}\"}}}}}}",
            uri, lang, version, jesc(text));
        self.send(&body);
        self.recv()
    }
    fn hover(&mut self, id: i64, uri: &str, line: usize, character: usize) -> String {
        let body = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"textDocument/hover\",\"params\":{{\"textDocument\":{{\"uri\":\"{}\"}},\"position\":{{\"line\":{},\"character\":{}}}}}}}",
            id, uri, line, character);
        self.send(&body);
        self.recv()
    }
}

#[test]
fn lsp_multiple_diagnostics_real_ranges_and_source_map_hover() {
    let mut lsp = Lsp::start();
    lsp.send("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"capabilities\":{}}}");
    let r = lsp.recv();
    assert!(r.contains("\"hoverProvider\":true"), "{}", r);
    lsp.send("{\"jsonrpc\":\"2.0\",\"method\":\"initialized\",\"params\":{}}");

    // Varios errores en sentencias distintas: se publican todos con rango real.
    let bad = "#![cluster(0)]\nfn main() {\n    let x: u8 = 300;\n    let y: i8 = 200;\n    mmu::seal(0x10000);\n    return;\n}\n";
    let r = lsp.open("file:///multi.oth", "othila", 1, bad);
    assert!(r.contains("\"diagnostics\":[{"), "{}", r);
    assert!(r.matches("\"code\":2002").count() >= 2, "{}", r);
    assert!(r.contains("\"code\":2003"), "{}", r);
    assert!(r.contains("\"range\":{\"start\":{\"line\":2,\"character\":4},\"end\":{\"line\":2,\"character\":20}}"), "{}", r);
    assert!(r.contains("\"range\":{\"start\":{\"line\":3,\"character\":4},\"end\":{\"line\":3,\"character\":20}}"), "{}", r);
    assert!(r.contains("\"help\":\"ajusta el valor"), "{}", r);
    assert!(r.contains("\"severity\":1"), "{}", r);

    // Hover sobre .oth: línea origen, tipo inferido y ciclos estimados.
    let good = "#![cluster(0)]\nfn main() {\n    let a: u8 = 5;\n    let b = a + 2;\n    return;\n}\n";
    let r = lsp.open("file:///map.oth", "othila", 1, good);
    assert!(r.contains("\"diagnostics\":[]"), "{}", r);
    let r = lsp.hover(2, "file:///map.oth", 2, 8);
    assert!(r.contains("\"id\":2"), "{}", r);
    assert!(r.contains("origen"), "{}", r);
    assert!(r.contains("línea 3:5"), "{}", r);
    assert!(r.contains("tipo inferido"), "{}", r);
    assert!(r.contains("`u8`"), "{}", r);
    assert!(r.contains("ciclos estimados"), "{}", r);
    assert!(r.contains("let a"), "{}", r);

    // Hover sobre .hisa: usa la anotación ;@oth como mapa de fuentes.
    let hisa = ".org 0x00180000\n;@oth 3:5-3:19 let a\n_start:\nmov R0, #5\nhalt\n";
    let r = lsp.open("file:///map.hisa", "hisa", 1, hisa);
    assert!(r.contains("\"diagnostics\":[]"), "{}", r);
    let r = lsp.hover(3, "file:///map.hisa", 3, 4);
    assert!(r.contains("\"id\":3"), "{}", r);
    assert!(r.contains("Mapa de fuentes"), "{}", r);
    assert!(r.contains("3:5-3:19"), "{}", r);
    assert!(r.contains("let a"), "{}", r);

    lsp.send("{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"shutdown\",\"params\":null}");
    let r = lsp.recv();
    assert!(r.contains("\"id\":9") && r.contains("null"), "{}", r);
    lsp.send("{\"jsonrpc\":\"2.0\",\"method\":\"exit\",\"params\":null}");
    let status = lsp.child.wait().unwrap();
    assert!(status.success());
}
