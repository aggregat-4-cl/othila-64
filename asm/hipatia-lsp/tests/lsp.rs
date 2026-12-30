use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent().unwrap().parent().unwrap().to_path_buf()
}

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
    fn change(&mut self, uri: &str, version: i64, text: &str) -> String {
        let body = format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didChange\",\"params\":{{\"textDocument\":{{\"uri\":\"{}\",\"version\":{}}},\"contentChanges\":[{{\"text\":\"{}\"}}]}}}}",
            uri, version, jesc(text));
        self.send(&body);
        self.recv()
    }
}

#[test]
fn lsp_diagnostics_completion_hover_and_profile_budget() {
    let root = root();
    let neural = std::fs::read_to_string(root.join("tests/neural_net_c0.oth")).unwrap();
    let normal = std::fs::read_to_string(root.join("profiles/qpu_rubidium_tweezers.qprf")).unwrap();
    let tight = std::fs::read_to_string(root.join("profiles/qpu_rubidium_tight.qprf")).unwrap();
    let mut lsp = Lsp::start();

    lsp.send("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"capabilities\":{}}}");
    let r = lsp.recv();
    assert!(r.contains("\"id\":1"), "{}", r);
    assert!(r.contains("\"completionProvider\""), "{}", r);
    assert!(r.contains("\"hoverProvider\":true"), "{}", r);
    lsp.send("{\"jsonrpc\":\"2.0\",\"method\":\"initialized\",\"params\":{}}");

    // .oth válido: sin diagnósticos.
    let r = lsp.open("file:///neural.oth", "othila", 1, &neural);
    assert!(r.contains("textDocument/publishDiagnostics"), "{}", r);
    assert!(r.contains("\"diagnostics\":[]"), "{}", r);

    // completion: keywords, registros, primitivas y plantillas.
    lsp.send("{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"textDocument/completion\",\"params\":{\"textDocument\":{\"uri\":\"file:///neural.oth\"},\"position\":{\"line\":0,\"character\":0}}}");
    let r = lsp.recv();
    for needle in [
        "\"id\":2", "geo::quad", "qpu::meas", "math::fft", "R15", "T7", "ACC3",
        "when decision.exceeds(", "use prelude::", "dense_i4", "mlp_i4_2layer",
        "bloch_rotate", "sys.fused",
    ] {
        assert!(r.contains(needle), "completion sin {}: {}", needle, r);
    }

    // hover sobre mlp_i4_2layer: nombre, fusión y ciclos.
    let line = neural.lines().position(|l| l.contains("mlp_i4_2layer")).unwrap();
    let col = neural.lines().nth(line).unwrap().find("mlp_i4_2layer").unwrap() + 4;
    lsp.send(&format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"textDocument/hover\",\"params\":{{\"textDocument\":{{\"uri\":\"file:///neural.oth\"}},\"position\":{{\"line\":{},\"character\":{}}}}}}}", line, col));
    let r = lsp.recv();
    assert!(r.contains("\"id\":3"), "{}", r);
    assert!(r.contains("mlp_i4_2layer"), "{}", r);
    assert!(r.contains("sys.fused"), "{}", r);
    assert!(r.contains("136"), "{}", r);

    // .oth con privilegio C3 violado -> diagnóstico E2003.
    let bad_priv = "#![cluster(0)]\nuse prelude::neural_blocks;\nfn main() { mmu::seal(0x10000); return; }\n";
    let r = lsp.change("file:///neural.oth", 2, bad_priv);
    assert!(r.contains("\"code\":2003"), "{}", r);
    assert!(r.contains("privilegio C3"), "{}", r);
    // overflow SRAM 2 MiB -> E2004.
    let mut over = String::from("#![cluster(0)]\n");
    for i in 0..33 {
        over.push_str(&format!("#[sram(RO_WEIGHTS)] static W{}: Tensor<i4, 64, 64>;\n", i));
    }
    over.push_str("fn main() { return; }\n");
    let r = lsp.change("file:///neural.oth", 3, &over);
    assert!(r.contains("\"code\":2004"), "{}", r);
    // Cerrar el documento problemático antes de cambiar de perfil.
    lsp.send("{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didClose\",\"params\":{\"textDocument\":{\"uri\":\"file:///neural.oth\"}}}");
    let r = lsp.recv();
    assert!(r.contains("\"diagnostics\":[]"), "{}", r);

    // .qprf: primero inválido, luego perfil normal, luego tight.
    let r = lsp.open("file:///p.qprf", "qprf", 1, "name=bad\nsubstrate=rubidium\n");
    assert!(r.contains("\"diagnostics\":[{"), "{}", r);
    let r = lsp.change("file:///p.qprf", 2, &normal);
    assert!(r.contains("\"diagnostics\":[]"), "{}", r);

    // .oth con QPU: cabe en tweezers (6400 ns) pero no en tight (1000 ns).
    let qpu_src = "#![cluster(3)]\nfn main() {\n qpu::topo(0);\n qpu::gate(\"rx\", 0, 1571);\n qpu::gate(\"rx\", 0, 1571);\n return;\n}\n";
    let r = lsp.open("file:///qpu.oth", "othila", 1, qpu_src);
    assert!(r.contains("\"diagnostics\":[]"), "{}", r);
    // Al cambiar el perfil a tight se re-publican los diagnósticos del .oth abierto.
    let r = lsp.change("file:///p.qprf", 3, &tight);
    assert!(r.contains("file:///p.qprf") && r.contains("\"diagnostics\":[]"), "{}", r);
    let r = lsp.recv();
    assert!(r.contains("file:///qpu.oth"), "{}", r);
    assert!(r.contains("\"code\":2005"), "{}", r);
    assert!(r.contains("COHERENCE_NS"), "{}", r);

    // .hisa: error de ensamblado y luego correcto.
    let r = lsp.open("file:///bad.hisa", "hisa", 1, ".org 0x00180000\n_start:\nbogus R0\nhalt\n");
    assert!(r.contains("\"diagnostics\":[{"), "{}", r);
    let good_hisa = ".org 0x00180000\n_start:\nmov R0, #0\nhalt\n";
    let r = lsp.change("file:///bad.hisa", 2, good_hisa);
    assert!(r.contains("\"diagnostics\":[]"), "{}", r);
    // hover sobre sys.fused en .hisa? probamos un mnemónico presente.
    let r = lsp.open("file:///s.hisa", "hisa", 1, ".org 0x00180000\n_start:\nsys.fused.i4.relu T0, T1, T2\nhalt\n");
    assert!(r.contains("\"diagnostics\":[]"), "{}", r);
    lsp.send("{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"textDocument/hover\",\"params\":{\"textDocument\":{\"uri\":\"file:///s.hisa\"},\"position\":{\"line\":2,\"character\":4}}}");
    let r = lsp.recv();
    assert!(r.contains("sys.fused"), "{}", r);
    assert!(r.contains("0x14"), "{}", r);
    assert!(r.contains("68"), "{}", r);

    lsp.send("{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"shutdown\",\"params\":null}");
    let r = lsp.recv();
    assert!(r.contains("\"id\":9") && r.contains("null"), "{}", r);
    lsp.send("{\"jsonrpc\":\"2.0\",\"method\":\"exit\",\"params\":null}");
    let status = lsp.child.wait().unwrap();
    assert!(status.success());
}
