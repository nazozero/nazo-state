//! RESP values at the wire boundary. Ordinary Redis commands have a dedicated
//! borrowed argument decoder; this codec also handles heterogeneous replies.
use std::{fmt, io::Write, ops::Range};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RespVersion {
    #[default]
    Resp2,
    Resp3,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Frame<'a> {
    Simple(&'a [u8]),
    Error(&'a [u8]),
    Integer(i64),
    Bulk(&'a [u8]),
    NullBulk,
    Array(Vec<Self>),
    NullArray,
    Null,
    Boolean(bool),
    Double(f64),
    BigNumber(&'a [u8]),
    BulkError(&'a [u8]),
    Verbatim { format: &'a [u8; 3], data: &'a [u8] },
    Map(Vec<(Self, Self)>),
    Attribute(Vec<(Self, Self)>, Box<Self>),
    Set(Vec<Self>),
    Push(Vec<Self>),
    Chunked(Vec<&'a [u8]>),
    StreamedArray(Vec<Self>),
    StreamedSet(Vec<Self>),
    StreamedMap(Vec<(Self, Self)>),
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_frame: usize,
    pub max_bulk: usize,
    /// Total values (including aggregate headers and individual chunks).
    pub max_items: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_frame: crate::limits::MAX_FRAME,
            max_bulk: crate::limits::MAX_BULK,
            max_items: 65_536,
        }
    }
}

// Limits recursive construction, encoding and Drop of caller-visible frames.
const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodecError {
    Invalid(&'static str),
    Limit,
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) => f.write_str(message),
            Self::Limit => f.write_str("RESP frame exceeds limit"),
        }
    }
}

impl std::error::Error for CodecError {}
use CodecError::{Invalid, Limit};

fn decimal(raw: &[u8]) -> Result<usize, CodecError> {
    if raw.is_empty() {
        return Err(Invalid("empty length"));
    }
    raw.iter().try_fold(0usize, |n, b| {
        if !b.is_ascii_digit() {
            return Err(Invalid("invalid length"));
        }
        n.checked_mul(10)
            .and_then(|n| n.checked_add(usize::from(b - b'0')))
            .ok_or(Limit)
    })
}

fn unsigned(raw: &[u8]) -> &[u8] {
    match raw {
        [b'+' | b'-', rest @ ..] => rest,
        _ => raw,
    }
}
fn digits(raw: &[u8]) -> bool {
    !raw.is_empty() && raw.iter().all(u8::is_ascii_digit)
}
fn double(raw: &[u8]) -> Result<f64, CodecError> {
    match raw {
        b"inf" => return Ok(f64::INFINITY),
        b"-inf" => return Ok(f64::NEG_INFINITY),
        b"nan" => return Ok(f64::NAN),
        _ => (),
    }
    let mut exp = unsigned(raw).splitn(2, |&b| b == b'E' || b == b'e');
    let mut parts = exp.next().unwrap().splitn(2, |&b| b == b'.');
    if !digits(parts.next().unwrap())
        || parts.next().is_some_and(|s| !digits(s))
        || exp.next().is_some_and(|s| !digits(unsigned(s)))
    {
        return Err(Invalid("invalid double"));
    }
    std::str::from_utf8(raw)
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|n| n.is_finite())
        .ok_or(Invalid("double out of range"))
}

#[derive(Debug)]
enum Token {
    Bytes(u8, Range<usize>),
    Integer(i64),
    Double(f64),
    Boolean(bool),
    Null(u8),
    // Number of direct children, counting keys and values separately.
    Group {
        tag: u8,
        children: usize,
        streamed: bool,
    },
}

#[derive(Debug)]
struct Group {
    token: usize,
    tag: u8,
    count: usize,
    end: Option<usize>,
    // Cumulative bytes of a streamed bulk string, otherwise zero.
    bulk_bytes: usize,
}

/// Retains only offsets into the caller's growing buffer between reads. Each
/// header byte and completed child is processed once even on bytewise input.
/// Pass the same frame prefix (possibly relocated) until a value is returned.
/// On success advance the input by the returned byte count. Errors reset state.
#[derive(Default)]
pub struct Decoder {
    pos: usize,
    scan: usize,
    bulk: Option<(u8, usize)>,
    tokens: Vec<Token>,
    groups: Vec<Group>,
}

impl Decoder {
    pub fn decode<'a>(
        &mut self,
        input: &'a [u8],
        version: RespVersion,
        limits: Limits,
    ) -> Result<Option<(Frame<'a>, usize)>, CodecError> {
        let bytes = &input[..input.len().min(limits.max_frame)];
        let complete = if self.scan > bytes.len() || self.pos > bytes.len() {
            Err(Invalid("partial frame prefix shortened"))
        } else {
            self.scan_value(bytes, version, limits)
        };
        let result = match complete {
            Ok(false) if bytes.len() < limits.max_frame => return Ok(None),
            Ok(false) => Err(Limit),
            Err(error) => Err(error),
            Ok(true) => build(&mut self.tokens.iter(), bytes).map(|frame| Some((frame, self.pos))),
        };
        self.pos = 0;
        self.scan = 0;
        self.bulk = None;
        self.groups.clear();
        self.tokens.clear();
        // A long exceptional reply must not permanently enlarge a connection.
        if self.tokens.capacity() > 1024 {
            self.tokens = Vec::new();
        }
        result
    }

    fn scan_value(
        &mut self,
        bytes: &[u8],
        version: RespVersion,
        limits: Limits,
    ) -> Result<bool, CodecError> {
        loop {
            if let Some((tag, length)) = self.bulk {
                let end = self.pos.checked_add(length).ok_or(Limit)?;
                let next = end
                    .checked_add(2)
                    .filter(|&n| n <= limits.max_frame)
                    .ok_or(Limit)?;
                if bytes.get(end).is_some_and(|&b| b != b'\r') {
                    return Err(Invalid("invalid blob terminator"));
                }
                if bytes.len() < next {
                    return Ok(false);
                }
                if bytes[end + 1] != b'\n' {
                    return Err(Invalid("invalid blob terminator"));
                }
                if tag == b'=' && bytes[self.pos..end].get(3) != Some(&b':') {
                    return Err(Invalid("invalid verbatim string"));
                }
                self.push_token(Token::Bytes(tag, self.pos..end), limits)?;
                self.bulk = None;
                self.pos = next;
                if self.finish_child() {
                    return Ok(true);
                }
                continue;
            }
            let Some(&tag) = bytes.get(self.pos) else {
                return Ok(false);
            };
            let parent = self.groups.last();
            if parent.is_some_and(|g| g.tag == b'$') != (tag == b';') {
                return Err(Invalid("unexpected chunk marker"));
            }
            let resp3 = version == RespVersion::Resp3;
            match tag {
                b'+' | b'-' | b':' | b'$' | b'*' => (),
                b'_' | b'#' | b',' | b'(' | b'!' | b'=' | b'%' | b'|' | b'~' | b'>' | b';'
                | b'.'
                    if resp3 => {}
                _ => return Err(Invalid("unexpected RESP type")),
            }
            if tag == b'.' && !parent.is_some_and(|g| g.end.is_none() && g.tag != b'$') {
                return Err(Invalid("unexpected aggregate terminator"));
            }
            if tag == b'>'
                && self
                    .groups
                    .iter()
                    .any(|g| g.tag != b'|' || g.end != Some(g.count + 1))
            {
                return Err(Invalid("nested push"));
            }
            let start = self.pos + 1;
            self.scan = self.scan.max(start);
            while self.scan < bytes.len() && !matches!(bytes[self.scan], b'\r' | b'\n') {
                self.scan += 1;
            }
            if self.scan == bytes.len() {
                return Ok(false);
            }
            if bytes[self.scan] != b'\r' {
                return Err(Invalid("expected CRLF"));
            }
            let Some(&lf) = bytes.get(self.scan + 1) else {
                return Ok(false);
            };
            if lf != b'\n' {
                return Err(Invalid("expected CRLF"));
            }
            let range = start..self.scan;
            let raw = &bytes[range.clone()];
            self.pos = self.scan + 2;
            let streamed = raw == b"?" && resp3;
            let token = match tag {
                b'+' | b'-' => Token::Bytes(tag, range),
                b'(' if digits(unsigned(raw)) => Token::Bytes(tag, range),
                b':' => Token::Integer(
                    std::str::from_utf8(raw)
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .ok_or(Invalid("invalid integer"))?,
                ),
                b',' => Token::Double(double(raw)?),
                b'#' if raw == b"t" || raw == b"f" => Token::Boolean(raw == b"t"),
                b'_' if raw.is_empty() => Token::Null(tag),
                b'$' | b'*' if raw == b"-1" => Token::Null(tag),
                b';' if decimal(raw)? == 0 => {
                    self.close_group()?;
                    if self.finish_child() {
                        return Ok(true);
                    }
                    continue;
                }
                b'.' if raw.is_empty() => {
                    self.close_group()?;
                    if self.finish_child() {
                        return Ok(true);
                    }
                    continue;
                }
                b'!' | b'=' | b';' | b'$' if !streamed => {
                    let len = decimal(raw)?;
                    if len > limits.max_bulk {
                        return Err(Limit);
                    }
                    if tag == b';' {
                        let parent = self.groups.last_mut().unwrap();
                        parent.bulk_bytes = parent
                            .bulk_bytes
                            .checked_add(len)
                            .filter(|&n| n <= limits.max_bulk)
                            .ok_or(Limit)?;
                    }
                    self.bulk = Some((tag, len));
                    continue;
                }
                b'*' | b'~' | b'%' | b'|' | b'>' | b'$' => {
                    if streamed && matches!(tag, b'|' | b'>') {
                        return Err(Invalid("invalid streamed type"));
                    }
                    let end = if streamed {
                        None
                    } else {
                        let n = decimal(raw)?;
                        let count = match tag {
                            b'%' => n.checked_mul(2).ok_or(Limit)?,
                            b'|' => n
                                .checked_mul(2)
                                .and_then(|n| n.checked_add(1))
                                .ok_or(Limit)?,
                            _ => n,
                        };
                        if count >= limits.max_items.saturating_sub(self.tokens.len()) {
                            return Err(Limit);
                        }
                        Some(count)
                    };
                    if self.groups.len() >= MAX_DEPTH {
                        return Err(Limit);
                    }
                    let token = self.tokens.len();
                    self.push_token(
                        Token::Group {
                            tag,
                            children: 0,
                            streamed,
                        },
                        limits,
                    )?;
                    if end != Some(0) {
                        self.groups.push(Group {
                            token,
                            tag,
                            count: 0,
                            end,
                            bulk_bytes: 0,
                        });
                        continue;
                    }
                    if tag == b'>' {
                        return Err(Invalid("push requires a kind"));
                    }
                    if self.finish_child() {
                        return Ok(true);
                    }
                    continue;
                }
                _ => return Err(Invalid("invalid RESP value")),
            };
            self.push_token(token, limits)?;
            if self.finish_child() {
                return Ok(true);
            }
        }
    }

    fn push_token(&mut self, value: Token, limits: Limits) -> Result<(), CodecError> {
        if self.tokens.len() >= limits.max_items {
            return Err(Limit);
        }
        self.tokens.push(value);
        Ok(())
    }

    fn close_group(&mut self) -> Result<(), CodecError> {
        let group = self.groups.pop().unwrap();
        if group.tag == b'%' && !group.count.is_multiple_of(2) {
            return Err(Invalid("map is missing its value"));
        }
        if let Token::Group { children, .. } = &mut self.tokens[group.token] {
            *children = group.count;
        }
        Ok(())
    }

    fn finish_child(&mut self) -> bool {
        while let Some(parent) = self.groups.last_mut() {
            parent.count += 1;
            if parent.end != Some(parent.count) {
                return false;
            }
            // Fixed-size maps always have an even child count.
            self.close_group().unwrap();
        }
        true
    }
}

fn build<'a>(
    tokens: &mut std::slice::Iter<'_, Token>,
    bytes: &'a [u8],
) -> Result<Frame<'a>, CodecError> {
    Ok(match tokens.next().unwrap() {
        Token::Bytes(tag, span) => {
            let s = &bytes[span.clone()];
            match tag {
                b'+' => Frame::Simple(s),
                b'-' => Frame::Error(s),
                b'(' => Frame::BigNumber(s),
                b'!' => Frame::BulkError(s),
                b'$' => Frame::Bulk(s),
                b'=' => Frame::Verbatim {
                    format: s[..3].try_into().unwrap(),
                    data: &s[4..],
                },
                _ => unreachable!(),
            }
        }
        Token::Integer(n) => Frame::Integer(*n),
        Token::Double(n) => Frame::Double(*n),
        Token::Boolean(b) => Frame::Boolean(*b),
        Token::Null(b'$') => Frame::NullBulk,
        Token::Null(b'*') => Frame::NullArray,
        Token::Null(_) => Frame::Null,
        Token::Group {
            tag,
            children,
            streamed,
        } => match tag {
            b'%' | b'|' => {
                let entries = (0..children / 2)
                    .map(|_| Ok((build(tokens, bytes)?, build(tokens, bytes)?)))
                    .collect::<Result<_, _>>()?;
                match tag {
                    b'|' => Frame::Attribute(entries, Box::new(build(tokens, bytes)?)),
                    _ if *streamed => Frame::StreamedMap(entries),
                    _ => Frame::Map(entries),
                }
            }
            b'$' => Frame::Chunked(
                (0..*children)
                    .map(|_| match tokens.next().unwrap() {
                        Token::Bytes(b';', span) => &bytes[span.clone()],
                        _ => unreachable!(),
                    })
                    .collect(),
            ),
            _ => {
                let items = (0..*children)
                    .map(|_| build(tokens, bytes))
                    .collect::<Result<Vec<_>, _>>()?;
                match (tag, streamed) {
                    (b'*', true) => Frame::StreamedArray(items),
                    (b'*', false) => Frame::Array(items),
                    (b'~', true) => Frame::StreamedSet(items),
                    (b'~', false) => Frame::Set(items),
                    (b'>', _) if push_kind(&items) => Frame::Push(items),
                    _ => return Err(Invalid("push requires a string kind")),
                }
            }
        },
    })
}

fn push_kind(items: &[Frame<'_>]) -> bool {
    let Some(mut kind) = items.first() else {
        return false;
    };
    while let Frame::Attribute(_, inner) = kind {
        kind = inner;
    }
    matches!(
        kind,
        Frame::Simple(_) | Frame::Bulk(_) | Frame::Chunked(_) | Frame::Verbatim { .. }
    )
}

/// Decode the first complete frame in a contiguous buffer. For repeated
/// fragmented reads retain a `Decoder` between calls.
pub fn decode(
    input: &[u8],
    version: RespVersion,
    limits: Limits,
) -> Result<Option<(Frame<'_>, usize)>, CodecError> {
    Decoder::default().decode(input, version, limits)
}

struct Encoder<'a> {
    out: &'a mut Vec<u8>,
    start: usize,
    version: RespVersion,
    limits: Limits,
    items: usize,
}

impl Encoder<'_> {
    fn append(&mut self, bytes: &[u8]) -> Result<(), CodecError> {
        if bytes.len()
            > self
                .limits
                .max_frame
                .saturating_sub(self.out.len() - self.start)
        {
            return Err(Limit);
        }
        self.out.extend_from_slice(bytes);
        Ok(())
    }

    fn line(&mut self, tag: u8, raw: &[u8]) -> Result<(), CodecError> {
        if raw.iter().any(|&b| matches!(b, b'\r' | b'\n')) {
            return Err(Invalid("line contains a terminator"));
        }
        self.append(&[tag])?;
        self.append(raw)?;
        self.append(b"\r\n")
    }

    fn number(&mut self, tag: u8, number: impl fmt::Display) -> Result<(), CodecError> {
        // Only machine integers enter this path; their text is bounded.
        self.out.push(tag);
        write!(self.out, "{number}\r\n").unwrap();
        if self.out.len() - self.start > self.limits.max_frame {
            return Err(Limit);
        }
        Ok(())
    }

    fn blob(&mut self, tag: u8, payload: &[u8]) -> Result<(), CodecError> {
        if payload.len() > self.limits.max_bulk {
            return Err(Limit);
        }
        self.number(tag, payload.len())?;
        self.append(payload)?;
        self.append(b"\r\n")
    }

    fn value(&mut self, value: &Frame<'_>, depth: usize, top: bool) -> Result<(), CodecError> {
        let group = matches!(
            value,
            Frame::Array(_)
                | Frame::Set(_)
                | Frame::Map(_)
                | Frame::Attribute(_, _)
                | Frame::Push(_)
                | Frame::Chunked(_)
                | Frame::StreamedArray(_)
                | Frame::StreamedMap(_)
                | Frame::StreamedSet(_)
        );
        if (group && depth >= MAX_DEPTH) || self.items == self.limits.max_items {
            return Err(Limit);
        }
        self.items += 1;
        let r3 = self.version == RespVersion::Resp3;
        match value {
            Frame::Simple(s) => self.line(b'+', s),
            Frame::Error(s) => self.line(b'-', s),
            Frame::Integer(n) => self.number(b':', n),
            Frame::Bulk(s) => self.blob(b'$', s),
            Frame::Null | Frame::NullBulk | Frame::NullArray if r3 => self.append(b"_\r\n"),
            Frame::Null | Frame::NullBulk => self.append(b"$-1\r\n"),
            Frame::NullArray => self.append(b"*-1\r\n"),
            Frame::Boolean(flag) if r3 => self.append(if *flag { b"#t\r\n" } else { b"#f\r\n" }),
            Frame::Boolean(flag) => self.number(b':', u8::from(*flag)),
            Frame::Double(n) => {
                let rendered = nazo_state::native::format_float(*n);
                let s = rendered.as_bytes();
                if r3 {
                    self.line(b',', s)
                } else {
                    self.blob(b'$', s)
                }
            }
            Frame::BigNumber(s) => {
                if !digits(unsigned(s)) {
                    return Err(Invalid("invalid big number"));
                }
                if r3 {
                    self.line(b'(', s)
                } else {
                    self.blob(b'$', s)
                }
            }
            Frame::BulkError(s) if r3 => self.blob(b'!', s),
            Frame::BulkError(s) => self.line(b'-', s),
            Frame::Verbatim { format, data } if r3 => {
                let len = data
                    .len()
                    .checked_add(4)
                    .filter(|&n| n <= self.limits.max_bulk)
                    .ok_or(Limit)?;
                self.number(b'=', len)?;
                self.append(format.as_slice())?;
                self.append(b":")?;
                self.append(data)?;
                self.append(b"\r\n")
            }
            Frame::Verbatim { data, .. } => self.blob(b'$', data),
            Frame::Chunked(chunks) => {
                let len = chunks.iter().try_fold(0usize, |len, chunk| {
                    if chunk.is_empty() {
                        return Err(Invalid("empty nonterminal chunk"));
                    }
                    len.checked_add(chunk.len())
                        .filter(|&n| n <= self.limits.max_bulk)
                        .ok_or(Limit)
                })?;
                if chunks.len() > self.limits.max_items - self.items {
                    return Err(Limit);
                }
                self.items += chunks.len();
                if r3 {
                    self.append(b"$?\r\n")?;
                } else {
                    self.number(b'$', len)?;
                }
                for chunk in chunks {
                    if r3 {
                        self.blob(b';', chunk)?;
                    } else {
                        self.append(chunk)?;
                    }
                }
                self.append(if r3 { b";0\r\n" } else { b"\r\n" })
            }
            Frame::Attribute(pairs, inner) => {
                if r3 {
                    self.number(b'|', pairs.len())?;
                    self.pairs(pairs, depth)?;
                }
                self.value(inner, depth + 1, top)
            }
            Frame::Map(pairs) | Frame::StreamedMap(pairs) => {
                let streamed = r3 && matches!(value, Frame::StreamedMap(_));
                if streamed {
                    self.append(b"%?\r\n")?;
                } else if r3 {
                    self.number(b'%', pairs.len())?;
                } else {
                    self.number(b'*', pairs.len().checked_mul(2).ok_or(Limit)?)?;
                }
                self.pairs(pairs, depth)?;
                if streamed {
                    self.append(b".\r\n")?;
                }
                Ok(())
            }
            Frame::Array(items)
            | Frame::StreamedArray(items)
            | Frame::Set(items)
            | Frame::StreamedSet(items)
            | Frame::Push(items) => {
                let tag = match value {
                    Frame::Push(_) if !top || !push_kind(items) => {
                        return Err(Invalid("invalid push"));
                    }
                    Frame::Push(_) if r3 => b'>',
                    Frame::Set(_) | Frame::StreamedSet(_) if r3 => b'~',
                    _ => b'*',
                };
                let streamed =
                    r3 && matches!(value, Frame::StreamedArray(_) | Frame::StreamedSet(_));
                if streamed {
                    self.line(tag, b"?")?;
                } else {
                    self.number(tag, items.len())?;
                }
                for item in items {
                    self.value(item, depth + 1, false)?;
                }
                if streamed {
                    self.append(b".\r\n")?;
                }
                Ok(())
            }
        }
    }

    fn pairs(&mut self, pairs: &[(Frame<'_>, Frame<'_>)], depth: usize) -> Result<(), CodecError> {
        for (key, value) in pairs {
            self.value(key, depth + 1, false)?;
            self.value(value, depth + 1, false)?;
        }
        Ok(())
    }
}

/// Append one negotiated reply. A failure leaves previously queued replies intact.
pub fn encode(
    frame: &Frame<'_>,
    version: RespVersion,
    out: &mut Vec<u8>,
) -> Result<(), CodecError> {
    encode_with_limits(frame, version, out, Limits::default())
}

pub fn encode_with_limits(
    frame: &Frame<'_>,
    version: RespVersion,
    out: &mut Vec<u8>,
    limits: Limits,
) -> Result<(), CodecError> {
    let start = out.len();
    let result = Encoder {
        out,
        start,
        version,
        limits,
        items: 0,
    }
    .value(frame, 0, true);
    if result.is_err() {
        out.truncate(start);
    }
    result
}

pub(crate) struct CommandArgs<'a>(Vec<std::borrow::Cow<'a, [u8]>>);

impl CommandArgs<'_> {
    pub(crate) fn parts(&self) -> smallvec::SmallVec<[&[u8]; 8]> {
        self.0.iter().map(AsRef::as_ref).collect()
    }
}

fn without_attributes<'a>(mut value: Frame<'a>) -> Frame<'a> {
    while let Frame::Attribute(_, inner) = value {
        value = *inner;
    }
    value
}

impl Decoder {
    /// Retain contiguous command arguments in the input. Only a bulk value
    /// split across multiple chunks needs a new backing buffer.
    pub(crate) fn request_args<'a>(
        &mut self,
        input: &'a [u8],
        version: RespVersion,
    ) -> Result<Option<(CommandArgs<'a>, usize)>, CodecError> {
        let limits = Limits {
            max_items: crate::limits::MAX_COMMAND_ARGS + 1,
            ..Limits::default()
        };
        let Some((value, used)) = self.decode(input, version, limits)? else {
            return Ok(None);
        };
        let args = match without_attributes(value) {
            Frame::Array(args) | Frame::StreamedArray(args)
                if (1..=crate::limits::MAX_COMMAND_ARGS).contains(&args.len()) =>
            {
                args
            }
            _ => return Err(Invalid("expected command array")),
        };
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            values.push(match without_attributes(arg) {
                Frame::Bulk(value) => std::borrow::Cow::Borrowed(value),
                Frame::Chunked(chunks) => match chunks.as_slice() {
                    [] => std::borrow::Cow::Borrowed(&[][..]),
                    [one] => std::borrow::Cow::Borrowed(*one),
                    _ => std::borrow::Cow::Owned(chunks.concat()),
                },
                _ => return Err(Invalid("expected bulk command argument")),
            });
        }
        Ok(Some((CommandArgs(values), used)))
    }

    /// Encode an extended request as a RESP2 command for callers needing wire bytes.
    pub fn normalize_request(
        &mut self,
        input: &[u8],
        version: RespVersion,
    ) -> Result<Option<(Vec<u8>, usize)>, CodecError> {
        let Some((args, used)) = self.request_args(input, version)? else {
            return Ok(None);
        };
        let mut out = Vec::new();
        let mut encoder = Encoder {
            out: &mut out,
            start: 0,
            version: RespVersion::Resp2,
            limits: Limits::default(),
            items: 0,
        };
        encoder.number(b'*', args.0.len())?;
        for arg in args.0 {
            encoder.blob(b'$', &arg)?;
        }
        Ok(Some((out, used)))
    }
}

pub fn normalize_request(
    input: &[u8],
    version: RespVersion,
) -> Result<Option<(Vec<u8>, usize)>, CodecError> {
    Decoder::default().normalize_request(input, version)
}

#[cfg(test)]
#[path = "../tests/unit/resp_codec.rs"]
mod tests;
