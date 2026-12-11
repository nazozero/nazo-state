mod inline;
mod quoted;
pub(crate) fn quoted_args(line: &[u8]) -> std::io::Result<Vec<Vec<u8>>> {
    quoted::fields(line)
}
use crate::limits::MAX_COMMAND_ARGS as ARGS;
pub use crate::limits::{MAX_BULK, MAX_FRAME};

pub enum Frame {
    Command(usize),
    Inline(usize),
    EmptyLine(usize),
}

#[derive(Default)]
pub struct Decoder {
    pub start: usize,
    cursor: usize,
    argc: usize,
    filled: usize,
    bulk: Option<usize>,
    spans: Vec<(usize, usize)>,
    inline: Option<Box<inline::Inline>>,
}

impl Decoder {
    pub fn parse(&mut self, bytes: &[u8]) -> Result<Option<Frame>, &'static str> {
        if self.argc == 0 {
            if bytes.get(self.cursor) == Some(&b'\r') {
                return match bytes.get(self.cursor + 1) {
                    None => Ok(None),
                    Some(b'\n') => Ok(Some(Frame::EmptyLine(self.cursor + 2))),
                    _ => Err("expected multibulk command"),
                };
            }
            if let Some(&first) = bytes.get(self.cursor)
                && first != b'*'
            {
                // A RESP marker always stays on the framed path. A malformed
                // array or attribute must never become an inline command.
                if !(first.is_ascii_alphanumeric()
                    || first.is_ascii_whitespace()
                    || matches!(first, b'\'' | b'"'))
                {
                    return Err("expected multibulk command");
                }
                let inline = self.inline.get_or_insert_with(Default::default);
                return inline.parse(&bytes[self.start..]).map(|n| {
                    n.map(|n| {
                        if inline.args().len() == 0 {
                            Frame::EmptyLine(self.start + n)
                        } else {
                            Frame::Inline(self.start + n)
                        }
                    })
                });
            }
            let Some((n, end)) = header(bytes, self.cursor, b'*')? else {
                return Ok(None);
            };
            if !(1..=ARGS).contains(&n) {
                return Err("invalid or oversized multibulk count");
            }
            self.argc = n;
            self.cursor = end;
        }
        while self.filled < self.argc {
            let n = if let Some(n) = self.bulk {
                n
            } else {
                let Some((n, end)) = header(bytes, self.cursor, b'$')? else {
                    return Ok(None);
                };
                if n > MAX_BULK {
                    return Err("bulk size exceeds limit");
                }
                self.bulk = Some(n);
                self.cursor = end;
                n
            };
            let end = self.cursor + n;
            if end + 2 - self.start > MAX_FRAME {
                return Err("frame size exceeds limit");
            }
            let Some(suffix) = bytes.get(end..end + 2) else {
                return Ok(None);
            };
            if suffix != b"\r\n" {
                return Err("bad bulk terminator");
            }
            self.spans.push((self.cursor, end));
            self.filled += 1;
            self.cursor = end + 2;
            self.bulk = None;
        }
        Ok(Some(Frame::Command(self.cursor)))
    }

    // Grow the read quantum only as real bytes arrive. A declared length alone
    // must not reserve the maximum input buffer for a stalled connection.
    pub fn receive_quantum(&self, buffered: usize, base: usize) -> usize {
        self.bulk.map_or(base, |bulk| {
            buffered
                .saturating_sub(self.cursor)
                .min(bulk)
                .clamp(base, 16 * base)
        })
    }

    pub fn command<'a>(&'a self, bytes: &'a [u8]) -> Args<'a> {
        self.arguments(bytes, self.spans.len() - self.filled..self.spans.len())
    }

    pub fn inline_command(&self) -> Args<'_> {
        self.inline.as_ref().expect("parsed inline command").args()
    }

    pub fn arguments<'a>(&'a self, bytes: &'a [u8], range: std::ops::Range<usize>) -> Args<'a> {
        Args {
            bytes,
            spans: &self.spans[range],
        }
    }

    // A buffered group keeps the spans of complete commands until execution.
    pub fn advance(&mut self, end: usize) {
        self.start = end;
        self.cursor = end;
        self.argc = 0;
        self.filled = 0;
        self.bulk = None;
    }

    pub fn consumed(&mut self, end: usize) {
        self.advance(end);
        self.spans.clear();
        // A single wide request must not pin its offset directory on an idle socket.
        if self.spans.capacity() * size_of::<(usize, usize)>() > crate::RETAIN_BUFFER {
            self.spans = Vec::new();
        }
    }

    pub fn compact(&mut self, bytes: &mut Vec<u8>) {
        let shift = self.start;
        if shift > 0 {
            bytes.copy_within(shift.., 0);
            bytes.truncate(bytes.len() - shift);
            self.start = 0;
            self.cursor -= shift;
            for (start, end) in &mut self.spans {
                *start -= shift;
                *end -= shift;
            }
        }
    }
}

fn header(buf: &[u8], cursor: usize, marker: u8) -> Result<Option<(usize, usize)>, &'static str> {
    let Some(prefix) = buf.get(cursor) else {
        return Ok(None);
    };
    if *prefix != marker {
        return Err("expected multibulk command");
    }
    let after = &buf[cursor + 1..];
    // Eighteen scanned digits, each capped at nine, accumulate at most 10^18 - 1
    // in u64. Accepted headers contain at most seventeen digits. The service's
    // persistence dependency requires 64-bit targets; convert once at CRLF so
    // this decoder would also reject out-of-range lengths on a narrower target.
    // Defer malformed-digit diagnostics until CRLF.
    let mut n = 0_u64;
    let mut valid = true;
    for (i, &b) in after[..after.len().min(18)].iter().enumerate() {
        if b == b'\r' {
            return match after.get(i + 1) {
                None => Ok(None),
                Some(b'\n') if i > 0 && valid => usize::try_from(n)
                    .map(|n| Some((n, cursor + i + 3)))
                    .map_err(|_| "invalid frame length"),
                Some(b'\n') => Err("invalid frame length"),
                _ => Err("bad header terminator"),
            };
        }
        let digit = b.wrapping_sub(b'0');
        valid &= digit < 10;
        n = n * 10 + u64::from(digit.min(9));
    }
    if after.len() >= 18 {
        Err("invalid frame length")
    } else {
        Ok(None)
    }
}

#[derive(Clone, Copy)]
pub struct Args<'a> {
    bytes: &'a [u8],
    spans: &'a [(usize, usize)],
}

impl<'a> Args<'a> {
    #[inline]
    pub(super) fn from_spans(bytes: &'a [u8], spans: &'a [(usize, usize)]) -> Self {
        Self { bytes, spans }
    }
    #[inline]
    pub fn get(self, index: usize) -> Option<&'a [u8]> {
        let &(a, b) = self.spans.get(index)?;
        Some(&self.bytes[a..b])
    }
    #[inline]
    pub fn at(self, index: usize) -> &'a [u8] {
        self.get(index).expect("command arity checked")
    }
    #[inline]
    pub fn len(self) -> usize {
        self.spans.len()
    }
    #[inline]
    pub(crate) fn skip(self, count: usize) -> Self {
        Self {
            bytes: self.bytes,
            spans: &self.spans[count..],
        }
    }
    #[inline]
    pub fn tail(self, start: usize) -> impl ExactSizeIterator<Item = &'a [u8]> + Clone {
        self.spans[start..]
            .iter()
            .map(move |&(a, b)| &self.bytes[a..b])
    }
}

pub const NIL: &[u8] = b"$-1\r\n";
pub const OK: &[u8] = b"+OK\r\n";

// Reserve a byte before the longest signed integer for the RESP marker.
pub fn numeric_line(buf: &mut [u8; 24], marker: u8, value: i64) -> &[u8] {
    let digits = nazo_state::DecimalI64(value).write_suffix((&mut buf[2..22]).try_into().unwrap());
    let start = 22 - digits.len() - 1;
    buf[start] = marker;
    buf[22..].copy_from_slice(b"\r\n");
    &buf[start..]
}

/// Check lengths inside the same borrowed snapshot before emitting any prefix.
#[cfg(test)]
pub fn array_size<V: AsRef<[u8]> + ?Sized>(values: &[Option<&V>]) -> Result<usize, &'static str> {
    array_size_version(values, crate::resp_codec::RespVersion::Resp2)
}
pub fn nil(version: crate::resp_codec::RespVersion) -> &'static [u8] {
    if version == crate::resp_codec::RespVersion::Resp3 {
        b"_\r\n"
    } else {
        NIL
    }
}
pub fn array_size_version<V: AsRef<[u8]> + ?Sized>(
    values: &[Option<&V>],
    version: crate::resp_codec::RespVersion,
) -> Result<usize, &'static str> {
    let digits = |n: usize| n.checked_ilog10().unwrap_or(0) as usize + 1;
    let mut size = 3 + digits(values.len());
    for value in values {
        size += match value {
            Some(v) if v.as_ref().len() > MAX_BULK => {
                return Err("-ERR value exceeds service limit");
            }
            Some(v) => v.as_ref().len() + digits(v.as_ref().len()) + 5,
            None => nil(version).len(),
        };
        if size > MAX_FRAME {
            return Err("-ERR array reply exceeds service limit");
        }
    }
    Ok(size)
}

#[cfg(test)]
pub fn bulk_array<V: AsRef<[u8]> + ?Sized>(out: &mut Vec<u8>, values: &[Option<&V>]) {
    bulk_array_version(out, values, crate::resp_codec::RespVersion::Resp2)
}
pub fn bulk_array_version<V: AsRef<[u8]> + ?Sized>(
    out: &mut Vec<u8>,
    values: &[Option<&V>],
    version: crate::resp_codec::RespVersion,
) {
    match array_size_version(values, version) {
        Ok(size) => append_array(out, values, size, version),
        Err(msg) => error(out, msg),
    }
}

pub fn append_array<V: AsRef<[u8]> + ?Sized>(
    out: &mut Vec<u8>,
    values: &[Option<&V>],
    size: usize,
    version: crate::resp_codec::RespVersion,
) {
    out.reserve(size);
    out.extend_from_slice(numeric_line(&mut [0; 24], b'*', values.len() as i64));
    for value in values {
        if let Some(value) = value {
            let value = value.as_ref();
            let mut buf = [0; 24];
            append_bulk(out, numeric_line(&mut buf, b'$', value.len() as i64), value);
        } else {
            out.extend_from_slice(nil(version));
        }
    }
}

fn append_bulk(out: &mut Vec<u8>, header: &[u8], value: &[u8]) {
    out.extend_from_slice(header);
    out.extend_from_slice(value);
    out.extend_from_slice(b"\r\n");
}

/// False means the reply was rejected; a mutating caller must keep its state.
pub fn bulk(out: &mut Vec<u8>, value: Option<&[u8]>) -> bool {
    if let Some(value) = value {
        if value.len() > MAX_BULK {
            error(out, "-ERR value exceeds service limit");
            return false;
        }
        let mut buf = [0; 24];
        let header = numeric_line(&mut buf, b'$', value.len() as i64);
        out.reserve(header.len() + value.len() + 2);
        append_bulk(out, header, value);
    } else {
        out.extend_from_slice(NIL);
    }
    true
}

pub fn int(out: &mut Vec<u8>, value: i64) {
    out.extend_from_slice(numeric_line(&mut [0; 24], b':', value));
}

pub(super) fn wrong_arity(out: &mut Vec<u8>, name: &[u8]) {
    out.extend_from_slice(b"-ERR wrong number of arguments for '");
    let module = name
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"FT."))
        || name
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"_FT."));
    #[cfg(feature = "vector")]
    let module = module
        || [
            b"VADD".as_slice(),
            b"VCARD",
            b"VDIM",
            b"VEMB",
            b"VGETATTR",
            b"VINFO",
            b"VLINKS",
            b"VRANDMEMBER",
            b"VREM",
            b"VSETATTR",
            b"VSIM",
            b"VISMEMBER",
            b"VRANGE",
        ]
        .iter()
        .any(|command| name.eq_ignore_ascii_case(command));
    if module {
        out.extend(name.iter().map(u8::to_ascii_uppercase));
    } else {
        out.extend(name.iter().map(u8::to_ascii_lowercase));
    }
    out.extend_from_slice(b"' command\r\n");
}

pub(super) fn unknown_command(out: &mut Vec<u8>, args: Args<'_>) {
    fn literal(out: &mut Vec<u8>, bytes: &[u8], max: usize) {
        out.extend(
            bytes
                .iter()
                .take(max)
                .take_while(|&&b| b != 0)
                .map(|&b| if matches!(b, b'\r' | b'\n') { b' ' } else { b }),
        );
    }
    let verb = args.at(0);
    let container = [
        b"ACL".as_slice(),
        b"CLIENT".as_slice(),
        b"CLUSTER",
        b"MODULE",
        b"BACKUP",
        b"BLESS",
        b"CONFIG",
        b"FUNCTION",
        b"HIMPORT",
        b"SCRIPT",
        b"XGROUP",
        b"XINFO",
        b"COMMAND",
        b"PUBSUB",
    ];
    if let Some(name) = container
        .iter()
        .find(|name| verb.eq_ignore_ascii_case(name))
    {
        if let Some(subcommand) = args.get(1) {
            out.extend_from_slice(b"-ERR unknown subcommand '");
            literal(out, subcommand, 128);
            out.extend_from_slice(b"'. Try ");
        } else {
            out.extend_from_slice(b"-ERR missing subcommand. Try ");
        }
        out.extend_from_slice(name);
        out.extend_from_slice(b" HELP.\r\n");
        return;
    }
    out.extend_from_slice(b"-ERR unknown command '");
    literal(out, verb, 128);
    out.push(b'\'');
    if args.len() > 1 {
        out.extend_from_slice(b", with args beginning with: ");
        let start = out.len();
        for arg in args.tail(1) {
            let used = out.len() - start;
            if used >= 128 {
                break;
            }
            out.push(b'\'');
            literal(out, arg, 128 - used);
            out.extend_from_slice(b"' ");
        }
    }
    out.extend_from_slice(b"\r\n");
}

pub fn error(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
    out.extend_from_slice(b"\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrays_fit_their_exact_wire_capacity_including_a_queued_reply() {
        let value = vec![0xbb; 512 * 1024];
        let prefix = b"+OK\r\n";
        let bulk_len = b"$524288\r\n".len() + value.len() + 2;
        let size = prefix.len() + b"*5\r\n".len() + 4 * bulk_len + NIL.len();
        let mut out = Vec::with_capacity(size);
        out.extend_from_slice(prefix);
        let allocation = out.as_ptr();
        let cap = out.capacity();
        bulk_array(
            &mut out,
            &[Some(&value), None, Some(&value), Some(&value), Some(&value)],
        );
        assert_eq!(out.len(), size);
        assert_eq!(out.capacity(), cap);
        assert_eq!(out.as_ptr(), allocation);
        assert!(out.starts_with(b"+OK\r\n*5\r\n$524288\r\n"));
        assert!(out.ends_with(b"\xbb\r\n"));
    }

    #[test]
    fn decimal_lines_match_the_wire_format() {
        for n in [i64::MIN, -100, -1, 0, 9, 10, 99, 100, i64::MAX] {
            assert_eq!(
                numeric_line(&mut [0; 24], b':', n),
                format!(":{n}\r\n").as_bytes()
            );
        }
    }

    #[test]
    fn length_errors_and_incomplete_headers_keep_their_precedence() {
        assert_eq!(header(b"$xx", 0, b'$'), Ok(None));
        assert_eq!(header(b"$xx\r", 0, b'$'), Ok(None));
        assert_eq!(header(b"$xx\rx", 0, b'$'), Err("bad header terminator"));
        assert_eq!(header(b"$xx\r\n", 0, b'$'), Err("invalid frame length"));
        assert_eq!(
            header(b"$99999999999999999\r\n", 0, b'$'),
            Ok(Some((99_999_999_999_999_999, 20)))
        );
        assert_eq!(
            header(b"$999999999999999999", 0, b'$'),
            Err("invalid frame length")
        );
    }

    #[test]
    fn bounded_headers_keep_all_prefixes_and_stop_before_the_next_frame() {
        for (digits, value) in [
            (b"0".as_slice(), 0_u64),
            (b"4294967295", u64::from(u32::MAX)),
            (b"4294967296", u64::from(u32::MAX) + 1),
            (b"00000000000000042", 42),
            (b"99999999999999999", 99_999_999_999_999_999),
        ] {
            for marker in [b'*', b'$'] {
                let mut wire = b"already consumed\r\n".to_vec();
                let cursor = wire.len();
                wire.push(marker);
                wire.extend_from_slice(digits);
                wire.extend_from_slice(b"\r\n");
                let end = wire.len();
                wire.extend_from_slice(b"$4\r\nNEXT\r\n");
                for split in 0..end {
                    assert_eq!(
                        header(&wire[..split], cursor, marker),
                        Ok(None),
                        "{digits:?}, marker {marker}, split {split}"
                    );
                }
                assert_eq!(
                    header(&wire, cursor, marker),
                    usize::try_from(value)
                        .map(|value| Some((value, end)))
                        .map_err(|_| "invalid frame length")
                );
            }
        }
    }

    #[test]
    fn bounded_headers_preserve_late_digit_errors_and_the_scan_limit() {
        for index in [0, 8, 16] {
            for invalid in [b'/', b':', b'\n', 0, 0xff] {
                let mut wire = b"used$99999999999999999".to_vec();
                let cursor = 4;
                wire[cursor + 1 + index] = invalid;
                for split in cursor..=wire.len() {
                    assert_eq!(header(&wire[..split], cursor, b'$'), Ok(None));
                }
                wire.push(b'\r');
                assert_eq!(header(&wire, cursor, b'$'), Ok(None));
                wire.push(b'X');
                assert_eq!(header(&wire, cursor, b'$'), Err("bad header terminator"));
                *wire.last_mut().unwrap() = b'\n';
                assert_eq!(header(&wire, cursor, b'$'), Err("invalid frame length"));
            }
        }
        // Even eighteen zeroes exceed the syntax limit. A later bad terminator
        // must not replace that error or be interpreted as the next header.
        for digits in [b"000000000000000000", b"999999999999999999"] {
            let mut wire = b"used$".to_vec();
            wire.extend_from_slice(digits);
            for suffix in [b"".as_slice(), b"\r", b"\r\n", b"\rX"] {
                let mut input = wire.clone();
                input.extend_from_slice(suffix);
                assert_eq!(header(&input, 4, b'$'), Err("invalid frame length"));
            }
        }
    }

    #[test]
    fn split_blank_line_is_only_recognized_between_commands() {
        let mut d = Decoder::default();
        assert!(matches!(d.parse(b"\r"), Ok(None)));
        assert!(matches!(d.parse(b"\r\n"), Ok(Some(Frame::EmptyLine(2)))));
        d.consumed(2);
        assert!(matches!(d.parse(b"\r\n*1\r\n"), Ok(None)));
        assert!(d.parse(b"\r\n*1\r\n\r\n").is_err());
    }
}
