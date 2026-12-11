//! Redis byte-aware argument quoting for cold manifest and option payloads.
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
        let mut word = Vec::new();
        let mut quote = None;
        while let Some(&byte) = line.get(index) {
            index += 1;
            match quote {
                None if byte.is_ascii_whitespace() => break,
                None if matches!(byte, b'"' | b'\'') => quote = Some(byte),
                Some(q) if byte == q => {
                    if line.get(index).is_some_and(|b| !b.is_ascii_whitespace()) {
                        return Err(invalid());
                    }
                    quote = None;
                    break;
                }
                Some(b'"') if byte == b'\\' => {
                    let &escaped = line.get(index).ok_or_else(invalid)?;
                    index += 1;
                    let hex = |b: u8| char::from(b).to_digit(16).map(|v| v as u8);
                    if escaped == b'x'
                        && let Some(pair) = line.get(index..index + 2)
                        && let (Some(a), Some(b)) = (hex(pair[0]), hex(pair[1]))
                    {
                        word.push(a * 16 + b);
                        index += 2;
                    } else {
                        word.push(match escaped {
                            b'n' => b'\n',
                            b'r' => b'\r',
                            b't' => b'\t',
                            b'b' => 8,
                            b'a' => 7,
                            b => b,
                        });
                    }
                }
                Some(b'\'') if byte == b'\\' && line.get(index) == Some(&b'\'') => {
                    word.push(b'\'');
                    index += 1;
                }
                _ => word.push(byte),
            }
        }
        if quote.is_some() {
            return Err(invalid());
        }
        fields.push(word);
    }
    Ok(fields)
}
