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

enum Argument<'a> {
    Literal(&'a [u8]),
    Key(usize),
    Arg(usize),
}

fn argument<'a>(input: &mut &'a [u8]) -> Option<Argument<'a>> {
    if let Some(string) = literal(input) {
        return Some(Argument::Literal(string));
    }
    let source = input.trim_ascii_start();
    let (mut rest, key) = if let Some(tail) = source.strip_prefix(b"KEYS") {
        (tail, true)
    } else {
        (source.strip_prefix(b"ARGV")?, false)
    };
    eat(&mut rest, b"[")?;
    rest = rest.trim_ascii_start();
    let count = rest.iter().take_while(|&&b| b.is_ascii_digit()).count();
    let digits = std::str::from_utf8(&rest[..count]).ok()?;
    let index = digits.parse::<usize>().ok()?.checked_sub(1)?;
    rest = &rest[count..];
    eat(&mut rest, b"]")?;
    *input = rest;
    Some(if key {
        Argument::Key(index)
    } else {
        Argument::Arg(index)
    })
}

fn call_args<'a>(
    mut input: &'a [u8],
    mut resolve: impl FnMut(Argument<'a>) -> Option<&'a [u8]>,
) -> Option<smallvec::SmallVec<[&'a [u8]; 8]>> {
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
        args.push(resolve(argument(&mut input)?)?);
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
    Some(args)
}

pub(super) fn fixed_call(source: &[u8], keys: &[&[u8]], argv: &[&[u8]]) -> bool {
    source.len() <= 256
        && call_args(source, |arg| match arg {
            Argument::Literal(value) => Some(value),
            Argument::Key(index) => keys.get(index).copied(),
            Argument::Arg(index) => argv.get(index).copied(),
        })
        .is_some_and(|args| !crate::transaction::script_requires_scope(Args::Borrowed(&args)))
}

/// A single point-read using the existing native fast command class has no
/// user loop, dynamic command name, or unbounded number of input arguments.
/// Cache the immutable source proof, not the result of any invocation.
#[derive(Clone, Copy, Default)]
pub(super) struct ReadProof {
    keys: u8,
    argv: u8,
}

impl ReadProof {
    pub(super) fn parse(source: &[u8]) -> Option<Self> {
        if source.len() > 256 {
            return None;
        }
        let mut proof = Self::default();
        let args = call_args(source, |arg| {
            // Only the required indexes matter for these read commands;
            // their existing native plan depends on arity, not key contents.
            let (required, index) = match arg {
                Argument::Literal(value) => return Some(value),
                Argument::Key(index) => (&mut proof.keys, index),
                Argument::Arg(index) => (&mut proof.argv, index),
            };
            if index >= 8 {
                return None;
            }
            *required = (*required).max(index as u8 + 1);
            Some(b"")
        })?;
        (crate::engine::fast_cmd(args[0]).is_some_and(|cmd| !cmd.is_write())
            && !crate::transaction::script_requires_scope(Args::Borrowed(&args))
            && proof.keys + proof.argv <= 8)
            .then_some(proof)
    }

    pub(super) fn permits(self, keys: usize, argv: usize) -> bool {
        keys >= usize::from(self.keys) && argv >= usize::from(self.argv)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/scope_proof.rs"]
mod tests;
