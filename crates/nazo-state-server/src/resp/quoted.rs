//! Shared byte-level quoting for inline requests, manifests and options.
use std::io;
pub(super) fn fields(line: &[u8]) -> io::Result<Vec<Vec<u8>>> {
    let invalid = || io::Error::other("invalid quoted arguments");
    let mut fields = Vec::new();
    let mut index = 0;
    while index < line.len() {
        while line.get(index).is_some_and(u8::is_ascii_whitespace) {
            index += 1;
        }
        if index == line.len() {
            break;
        }
        let mut bytes = Vec::new();
        index = word(line, index, &mut bytes).ok_or_else(invalid)?;
        fields.push(bytes);
    }
    Ok(fields)
}

/// Append one argument, leaving the caller in charge of line limits and storage.
pub(super) fn word(line: &[u8], mut pos: usize, word: &mut Vec<u8>) -> Option<usize> {
    let mut quote = None;
    while let Some(&c) = line.get(pos) {
        pos += 1;
        match quote {
            None if c.is_ascii_whitespace() => break,
            None if matches!(c, b'"' | b'\'') => quote = Some(c),
            Some(mark) if c == mark => {
                if line.get(pos).is_some_and(|b| !b.is_ascii_whitespace()) {
                    return None;
                }
                quote = None;
                break;
            }
            Some(b'"') if c == b'\\' => {
                let &next = line.get(pos)?;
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
                word.push(byte);
            }
            Some(b'\'') if c == b'\\' && line.get(pos) == Some(&b'\'') => {
                word.push(b'\'');
                pos += 1;
            }
            _ => word.push(c),
        }
    }
    if quote.is_some() {
        return None;
    }
    Some(pos)
}

fn digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
