//! Each argument has a little-endian u32 byte length. Results carry a type tag
//! to distinguish absent values, bytes, text, booleans and signed counters.
use smallvec::SmallVec;
use std::io;

type Args<'a> = SmallVec<[&'a [u8]; 4]>;

pub(super) enum Reply {
    Null,
    Bytes(Vec<u8>),
    Text(String),
    Bool(bool),
    Int(i64),
    List(Vec<Reply>),
}

pub(super) fn parse(mut input: &[u8]) -> io::Result<(&str, Args<'_>)> {
    fn next<'a>(input: &mut &'a [u8]) -> io::Result<&'a [u8]> {
        let (len, rest) = input
            .split_first_chunk::<4>()
            .ok_or(io::ErrorKind::InvalidInput)?;
        let (value, tail) = rest
            .split_at_checked(u32::from_le_bytes(*len) as usize)
            .ok_or(io::ErrorKind::InvalidInput)?;
        *input = tail;
        Ok(value)
    }
    let method = str::from_utf8(next(&mut input)?).map_err(io::Error::other)?;
    let mut args = Args::new();
    while !input.is_empty() {
        args.push(next(&mut input)?);
    }
    Ok((method, args))
}

fn sized(out: &mut Vec<u8>, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
}

fn write(out: &mut Vec<u8>, value: Reply) {
    match value {
        Reply::Null => out.push(0),
        Reply::Bool(b) => out.push(1 + u8::from(b)),
        Reply::Int(i) => {
            out.push(3);
            out.extend(i.to_le_bytes());
        }
        Reply::Bytes(b) => {
            out.push(4);
            sized(out, &b);
        }
        Reply::Text(s) => {
            out.push(5);
            sized(out, s.as_bytes());
        }
        Reply::List(values) => {
            out.push(6);
            out.extend((values.len() as u32).to_le_bytes());
            for value in values {
                write(out, value);
            }
        }
    }
}

fn encoded_len(value: &Reply) -> usize {
    match value {
        Reply::Null | Reply::Bool(_) => 1,
        Reply::Int(_) => 9,
        Reply::Bytes(b) => 5 + b.len(),
        Reply::Text(s) => 5 + s.len(),
        Reply::List(rows) => rows
            .iter()
            .fold(5, |n, row| n.saturating_add(encoded_len(row))),
    }
}

fn begin(out: &mut Vec<u8>) {
    // Repeated keys can produce a much larger reply than the request. Keep
    // small buffers for reuse, but never pin an earlier bulk read indefinitely.
    if out.capacity() > 64 * 1024 {
        *out = Vec::new();
    }
    out.clear();
    out.extend([0; 4]);
}

pub(super) fn encode(out: &mut Vec<u8>, result: io::Result<Reply>) {
    begin(out);
    match result {
        Ok(value) => {
            let n = encoded_len(&value);
            if n > i32::MAX as usize - 4 || out.try_reserve(n).is_err() {
                out.push(7);
                sized(out, b"reply too large");
            } else {
                write(out, value);
            }
        }
        Err(e) => {
            out.push(if e.kind() == io::ErrorKind::Unsupported {
                8
            } else {
                7
            });
            sized(out, e.to_string().as_bytes());
        }
    }
    finish(out);
}

fn finish(out: &mut [u8]) {
    let n = out.len() as u32;
    out[..4].copy_from_slice(&n.to_le_bytes());
}

// Encode while the core lends the slices. This avoids allocating and copying
// an owned value for every GET or MGET result before building the FFI reply.
pub(super) fn read<B: nazo_state::native::NativeBackend>(
    store: &nazo_state::native::Native<B>,
    method: &str,
    keys: &[&[u8]],
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let db = nazo_state::Keyspace::select(store.backend(), 0);
    begin(out);
    let mut append = |values: &[Option<&[u8]>]| {
        let n = values.iter().fold(0usize, |n, v| {
            n.saturating_add(v.map_or(1, |b| b.len() + 5))
        });
        if n > i32::MAX as usize - 9 || out.try_reserve(n + 5).is_err() {
            return Err(io::Error::other("reply too large"));
        }
        if method == "mget" {
            out.push(6);
            out.extend((values.len() as u32).to_le_bytes());
        }
        for value in values {
            if let Some(b) = value {
                out.push(4);
                sized(out, b);
            } else {
                out.push(0);
            }
        }
        Ok(())
    };
    match (method, keys) {
        ("get", [key]) => db.read(key, |value| append(&[value]))??,
        ("mget", [_, ..]) => db.mread(keys, append)??,
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    }
    finish(out);
    Ok(())
}
