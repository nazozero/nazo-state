#[cfg(test)]
mod args_contract_tests;
#[cfg(test)]
mod borrowed_args_tests;
mod inline;
#[cfg(any(feature = "replication", feature = "timeseries"))]
mod quoted;
#[cfg(any(feature = "replication", feature = "timeseries"))]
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
        Args::from_spans(bytes, &self.spans[range])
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
    // With a 64-bit usize, all accepted headers (at most 17 digits)
    // fit without overflowing. Defer malformed-digit diagnostics until CRLF.
    let mut n: usize = 0;
    let mut valid = true;
    for (i, &b) in after.iter().take(18).enumerate() {
        if b == b'\r' {
            return match after.get(i + 1) {
                None => Ok(None),
                Some(b'\n') if i > 0 && valid => Ok(Some((n, cursor + i + 3))),
                Some(b'\n') => Err("invalid frame length"),
                _ => Err("bad header terminator"),
            };
        }
        let digit = b.wrapping_sub(b'0');
        valid &= digit < 10;
        match n
            .checked_mul(10)
            .and_then(|n| n.checked_add(usize::from(digit.min(9))))
        {
            Some(next) => n = next,
            None => valid = false,
        }
    }
    if after.len() >= 18 {
        Err("invalid frame length")
    } else {
        Ok(None)
    }
}

#[derive(Clone, Copy)]
enum ArgView<'a> {
    Spans {
        bytes: &'a [u8],
        spans: &'a [(usize, usize)],
    },
    Borrowed(&'a [&'a [u8]]),
}

#[derive(Clone, Copy)]
pub struct Args<'a>(ArgView<'a>);

impl<'a> Args<'a> {
    #[inline]
    pub(super) fn from_spans(bytes: &'a [u8], spans: &'a [(usize, usize)]) -> Self {
        Self(ArgView::Spans { bytes, spans })
    }
    #[inline]
    pub(super) fn from_borrowed(argv: &'a [&'a [u8]]) -> Self {
        Self(ArgView::Borrowed(argv))
    }
    #[inline]
    pub fn get(self, index: usize) -> Option<&'a [u8]> {
        match self.0 {
            ArgView::Spans { bytes, spans } => {
                let &(a, b) = spans.get(index)?;
                Some(&bytes[a..b])
            }
            ArgView::Borrowed(argv) => argv.get(index).copied(),
        }
    }
    #[inline]
    pub fn at(self, index: usize) -> &'a [u8] {
        self.get(index).expect("command arity checked")
    }
    #[inline]
    pub fn len(self) -> usize {
        match self.0 {
            ArgView::Spans { spans, .. } => spans.len(),
            ArgView::Borrowed(argv) => argv.len(),
        }
    }
    #[inline]
    fn suffix(self, count: usize) -> Self {
        Self(match self.0 {
            ArgView::Spans { bytes, spans } => ArgView::Spans {
                bytes,
                spans: &spans[count..],
            },
            ArgView::Borrowed(argv) => ArgView::Borrowed(&argv[count..]),
        })
    }
    #[cfg(all(feature = "search", feature = "cluster"))]
    #[inline]
    pub(crate) fn skip(self, count: usize) -> Self {
        self.suffix(count)
    }
    #[inline]
    pub fn tail(self, start: usize) -> impl ExactSizeIterator<Item = &'a [u8]> + Clone {
        ArgsTail(self.suffix(start))
    }
}

// Consume the remaining view instead of storing an additional cursor. The
// span arm still resolves bounds only when an argument is actually visited.
#[derive(Clone)]
struct ArgsTail<'a>(Args<'a>);
impl<'a> Iterator for ArgsTail<'a> {
    type Item = &'a [u8];

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.0.0 {
            ArgView::Spans { bytes, spans } => {
                let (&(start, end), rest) = (*spans).split_first()?;
                *spans = rest;
                Some(&(*bytes)[start..end])
            }
            ArgView::Borrowed(argv) => {
                let (&word, rest) = (*argv).split_first()?;
                *argv = rest;
                Some(word)
            }
        }
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.0.len();
        (len, Some(len))
    }
    #[inline]
    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        let count = n.min(self.0.len());
        self.0 = self.0.suffix(count);
        if count == n { self.next() } else { None }
    }
    #[inline]
    fn last(self) -> Option<Self::Item> {
        self.0.get(self.0.len().checked_sub(1)?)
    }
    #[inline]
    fn fold<B, F>(self, init: B, mut fold: F) -> B
    where
        F: FnMut(B, Self::Item) -> B,
    {
        // Select once for fold-based consumers instead of branching per item.
        match self.0.0 {
            ArgView::Spans { bytes, spans } => spans
                .iter()
                .fold(init, |acc, &(start, end)| fold(acc, &bytes[start..end])),
            ArgView::Borrowed(argv) => argv.iter().copied().fold(init, fold),
        }
    }
}
impl ExactSizeIterator for ArgsTail<'_> {
    #[inline]
    fn len(&self) -> usize {
        self.0.len()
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
    #[cfg(feature = "search")]
    let module = name
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"FT."))
        || name
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"_FT."));
    #[cfg(not(feature = "search"))]
    let module = false;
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
        #[cfg(feature = "cluster")]
        b"CLUSTER",
        b"MODULE",
        b"BACKUP",
        b"BLESS",
        b"CONFIG",
        #[cfg(feature = "lua")]
        b"FUNCTION",
        b"HIMPORT",
        #[cfg(feature = "lua")]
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

#[cfg(any(feature = "replication", feature = "timeseries"))]
pub(crate) fn command(out: &mut Vec<u8>, args: &[&[u8]]) {
    out.extend_from_slice(numeric_line(&mut [0; 24], b'*', args.len() as i64));
    for s in args {
        bulk(out, Some(s));
    }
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
    fn split_blank_line_is_only_recognized_between_commands() {
        let mut d = Decoder::default();
        assert!(matches!(d.parse(b"\r"), Ok(None)));
        assert!(matches!(d.parse(b"\r\n"), Ok(Some(Frame::EmptyLine(2)))));
        d.consumed(2);
        assert!(matches!(d.parse(b"\r\n*1\r\n"), Ok(None)));
        assert!(d.parse(b"\r\n*1\r\n\r\n").is_err());
    }
}
