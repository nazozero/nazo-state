//! The historical Redis command-line syntax. Only inline connections allocate this buffer.
use super::{ARGS, Args};

const MAX_LINE: usize = 64 * 1024;

#[derive(Default)]
pub(super) struct Inline {
    scanned: usize,
    data: Vec<u8>,
    spans: Vec<(usize, usize)>,
}

impl Inline {
    /// Scan new bytes once while a fragmented line is arriving. Always finish
    /// tokenization before exposing any arguments to the command executor.
    pub(super) fn parse(&mut self, input: &[u8]) -> Result<Option<usize>, &'static str> {
        let next = &input[self.scanned..];
        let Some(line_end) = next.iter().position(|b| *b == b'\n') else {
            if input.len() > MAX_LINE {
                return Err("inline request exceeds limit");
            }
            self.scanned = input.len();
            return Ok(None);
        };
        let end = self.scanned + line_end;
        if end > MAX_LINE {
            return Err("inline request exceeds limit");
        }
        let line = input[..end].strip_suffix(b"\r").unwrap_or(&input[..end]);
        if line.contains(&0) {
            return Err("NUL in inline request");
        }
        self.data.clear();
        self.spans.clear();
        let mut pos = 0;
        while pos < line.len() {
            if line[pos].is_ascii_whitespace() {
                pos += 1;
                continue;
            }
            if self.spans.len() == ARGS {
                return Err("too many inline arguments");
            }
            let start = self.data.len();
            let mut quote = None;
            while let Some(&c) = line.get(pos) {
                pos += 1;
                match quote {
                    None if c.is_ascii_whitespace() => break,
                    None if matches!(c, b'"' | b'\'') => quote = Some(c),
                    Some(mark) if c == mark => {
                        if line.get(pos).is_some_and(|b| !b.is_ascii_whitespace()) {
                            return Err("unbalanced quotes in request");
                        }
                        quote = None;
                        break;
                    }
                    Some(b'"') if c == b'\\' => {
                        let Some(&next) = line.get(pos) else {
                            return Err("unbalanced quotes in request");
                        };
                        pos += 1;
                        let byte = match next {
                            b'n' => b'\n',
                            b'r' => b'\r',
                            b't' => b'\t',
                            b'b' => 8,
                            b'a' => 7,
                            b'x' if let Some(hex) = line.get(pos..pos + 2)
                                && let (Some(hi), Some(lo)) = (digit(hex[0]), digit(hex[1])) =>
                            {
                                pos += 2;
                                hi * 16 + lo
                            }
                            other => other,
                        };
                        self.data.push(byte);
                    }
                    Some(b'\'') if c == b'\\' && line.get(pos) == Some(&b'\'') => {
                        self.data.push(b'\'');
                        pos += 1;
                    }
                    _ => self.data.push(c),
                }
            }
            if quote.is_some() {
                return Err("unbalanced quotes in request");
            }
            self.spans.push((start, self.data.len()));
        }
        self.scanned = 0;
        Ok(Some(end + 1))
    }

    pub(super) fn args(&self) -> Args<'_> {
        Args::from_spans(&self.data, &self.spans)
    }
}

fn digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../../tests/unit/resp/inline.rs"]
mod tests;
