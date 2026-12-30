//! Diagnósticos estructurados para LSP/CLI, sin `alloc`.
//!
//! Cada diagnóstico lleva un rango real `línea:columna - línea:columna`,
//! código, severidad, explicación y una sugerencia opcional (`help`).

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: u32,
    pub column: u32,
    pub end_line: u32,
    pub end_column: u32,
    pub code: u16,
    pub severity: u8,
    message: [u8; 160],
    message_len: u16,
    help: [u8; 160],
    help_len: u16,
}

pub const DIAG_ERROR: u8 = 1;
pub const DIAG_WARNING: u8 = 2;

pub const E_SYNTAX: u16 = 1001;
pub const E_MNEMONIC: u16 = 1002;
pub const E_OPERAND: u16 = 1003;
pub const E_REGISTER: u16 = 1004;
pub const E_IMMEDIATE: u16 = 1005;
pub const E_DIRECTIVE: u16 = 1006;
pub const E_LABEL_UNDEF: u16 = 1007;
pub const E_LABEL_DUP: u16 = 1008;
pub const E_ALIGNMENT: u16 = 1009;
pub const E_LIMIT: u16 = 1010;
pub const E_TRAP: u16 = 1011;

fn copy_text<const N: usize>(dst: &mut [u8; N], src: &str) -> u16 {
    let b = src.as_bytes();
    let n = if b.len() > N { N } else { b.len() };
    dst[..n].copy_from_slice(&b[..n]);
    n as u16
}

impl Diagnostic {
    pub const fn empty() -> Self {
        Self {
            line: 0, column: 0, end_line: 0, end_column: 0,
            code: 0, severity: 0,
            message: [0u8; 160], message_len: 0,
            help: [0u8; 160], help_len: 0,
        }
    }
    pub fn error(line: u32, column: u32, code: u16, msg: &str) -> Self {
        Self::error_range(line, column, line, column.saturating_add(1), code, msg)
    }
    pub fn error_range(line: u32, column: u32, end_line: u32, end_column: u32,
                       code: u16, msg: &str) -> Self {
        let mut d = Self::empty();
        d.line = line;
        d.column = column;
        d.end_line = if end_line < line { line } else { end_line };
        d.end_column = if d.end_line == line && end_column < column {
            column.saturating_add(1)
        } else { end_column };
        d.code = code;
        d.severity = DIAG_ERROR;
        d.message_len = copy_text(&mut d.message, msg);
        d
    }
    pub fn warning_range(line: u32, column: u32, end_line: u32, end_column: u32,
                         code: u16, msg: &str) -> Self {
        let mut d = Self::error_range(line, column, end_line, end_column, code, msg);
        d.severity = DIAG_WARNING;
        d
    }
    pub fn with_help(mut self, text: &str) -> Self {
        self.help_len = copy_text(&mut self.help, text);
        self
    }
    /// Ajusta el rango final si aún es el rango por defecto de un token.
    pub fn with_end(mut self, end_line: u32, end_column: u32) -> Self {
        if end_line > self.line || (end_line == self.line && end_column > self.end_column) {
            self.end_line = end_line;
            self.end_column = end_column;
        }
        self
    }
    pub fn message(&self) -> &str {
        core::str::from_utf8(&self.message[..self.message_len as usize]).unwrap_or("")
    }
    pub fn help(&self) -> &str {
        core::str::from_utf8(&self.help[..self.help_len as usize]).unwrap_or("")
    }
    pub fn is_error(&self) -> bool { self.severity == DIAG_ERROR }
    pub fn is_warning(&self) -> bool { self.severity == DIAG_WARNING }
}

#[derive(Copy, Clone)]
pub struct Diagnostics {
    pub items: [Diagnostic; 16],
    pub len: usize,
}
impl Diagnostics {
    pub const fn new() -> Self { Self { items: [Diagnostic::empty(); 16], len: 0 } }
    pub fn push(&mut self, d: Diagnostic) {
        if self.len < 16 && d.code != 0 {
            // Evita duplicar exactamente el mismo diagnóstico en recuperaciones.
            for i in 0..self.len {
                let e = self.items[i];
                if e.code == d.code && e.line == d.line && e.column == d.column
                    && e.severity == d.severity && e.message() == d.message() {
                    return;
                }
            }
            self.items[self.len] = d;
            self.len += 1;
        }
    }
    pub fn has_errors(&self) -> bool {
        for i in 0..self.len {
            if self.items[i].is_error() { return true; }
        }
        false
    }
    pub fn has_warnings(&self) -> bool {
        for i in 0..self.len {
            if self.items[i].is_warning() { return true; }
        }
        false
    }
    pub fn first_error(&self) -> Option<Diagnostic> {
        for i in 0..self.len {
            if self.items[i].is_error() { return Some(self.items[i]); }
        }
        None
    }
    pub fn error_count(&self) -> usize {
        let mut n = 0usize;
        for i in 0..self.len { if self.items[i].is_error() { n += 1; } }
        n
    }
    pub fn warning_count(&self) -> usize {
        let mut n = 0usize;
        for i in 0..self.len { if self.items[i].is_warning() { n += 1; } }
        n
    }
    pub fn clear(&mut self) { self.len = 0; }
}
impl Default for Diagnostics { fn default() -> Self { Self::new() } }
impl core::fmt::Debug for Diagnostics {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Diagnostics")
            .field("errors", &self.error_count())
            .field("warnings", &self.warning_count())
            .finish()
    }
}
impl PartialEq for Diagnostics {
    fn eq(&self, other: &Self) -> bool {
        if self.len != other.len { return false; }
        for i in 0..self.len {
            if self.items[i] != other.items[i] { return false; }
        }
        true
    }
}
impl Eq for Diagnostics {}
