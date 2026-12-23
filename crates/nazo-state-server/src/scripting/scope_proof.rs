//! An optional proof for a complete, direct call. Not an admission rule:
//! anything outside this tiny syntax takes the existing scope transaction.
use crate::resp::Args;

fn eat(input: &mut &[u8], token: &[u8]) -> Option<()> {
    *input = input.trim_ascii_start().strip_prefix(token)?;
    Some(())
}

fn literal<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let source = input.trim_ascii_start();
    let quote = *source.first()?;
    if !matches!(quote, b'\'' | b'"') {
        return None;
    }
    let end = source[1..]
        .iter()
        .position(|&b| b == quote || matches!(b, b'\\' | b'\r' | b'\n' | 0))?
        + 1;
    if source[end] != quote {
        return None;
    }
    *input = &source[end + 1..];
    Some(&source[1..end])
}

fn argument<'a>(input: &mut &'a [u8], keys: &[&'a [u8]], argv: &[&'a [u8]]) -> Option<&'a [u8]> {
    if let Some(string) = literal(input) {
        return Some(string);
    }
    let source = input.trim_ascii_start();
    let (mut rest, values) = if let Some(tail) = source.strip_prefix(b"KEYS") {
        (tail, keys)
    } else {
        (source.strip_prefix(b"ARGV")?, argv)
    };
    eat(&mut rest, b"[")?;
    rest = rest.trim_ascii_start();
    let count = rest.iter().take_while(|&&b| b.is_ascii_digit()).count();
    let digits = std::str::from_utf8(&rest[..count]).ok()?;
    let index = digits.parse::<usize>().ok()?.checked_sub(1)?;
    rest = &rest[count..];
    eat(&mut rest, b"]")?;
    *input = rest;
    values.get(index).copied()
}

fn proof<'a>(mut input: &'a [u8], keys: &[&'a [u8]], argv: &[&'a [u8]]) -> Option<bool> {
    eat(&mut input, b"return")?;
    if !input.first().is_some_and(u8::is_ascii_whitespace) {
        return None;
    }
    eat(&mut input, b"redis")?;
    eat(&mut input, b".")?;
    if eat(&mut input, b"call").is_none() {
        eat(&mut input, b"pcall")?;
    }
    eat(&mut input, b"(")?;
    let mut args = smallvec::SmallVec::<[&[u8]; 8]>::new();
    args.push(literal(&mut input)?);
    while eat(&mut input, b",").is_some() {
        args.push(argument(&mut input, keys, argv)?);
        // Large and complex calls do not need this optional fast path.
        if args.len() > 8 {
            return None;
        }
    }
    eat(&mut input, b")")?;
    let _ = eat(&mut input, b";");
    if !input.trim_ascii().is_empty() {
        return None;
    }
    Some(!crate::transaction::script_requires_scope(Args::Borrowed(
        &args,
    )))
}

pub(super) fn fixed_call(source: &[u8], keys: &[&[u8]], argv: &[&[u8]]) -> bool {
    source.len() <= 256 && proof(source, keys, argv) == Some(true)
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/scope_proof.rs"]
mod tests;
