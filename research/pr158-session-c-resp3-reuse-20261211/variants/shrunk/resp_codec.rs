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
        self.blob_span(tag, payload).map(|_| ())
    }

    fn blob_span(&mut self, tag: u8, payload: &[u8]) -> Result<Range<usize>, CodecError> {
        if payload.len() > self.limits.max_bulk {
            return Err(Limit);
        }
        self.number(tag, payload.len())?;
        let start = self.out.len();
        self.append(payload)?;
        let end = self.out.len();
        self.append(b"\r\n")?;
        Ok(start..end)
    }

    fn begin_value(&mut self, group: bool, depth: usize) -> Result<(), CodecError> {
        if (group && depth >= MAX_DEPTH) || self.items == self.limits.max_items {
            return Err(Limit);
        }
        self.items += 1;
        Ok(())
    }

    // The returned body is contiguous payload for RESP2. In RESP3 it includes
    // chunk framing; general value encoding ignores this range.
    fn chunked_span(&mut self, chunks: &[&[u8]]) -> Result<Range<usize>, CodecError> {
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
        let r3 = self.version == RespVersion::Resp3;
        if r3 {
            self.append(b"$?\r\n")?;
        } else {
            self.number(b'$', len)?;
        }
        let start = self.out.len();
        for chunk in chunks {
            if r3 {
                self.blob(b';', chunk)?;
            } else {
                self.append(chunk)?;
            }
        }
        let end = self.out.len();
        self.append(if r3 { b";0\r\n" } else { b"\r\n" })?;
        Ok(start..end)
    }

    fn request_argument(&mut self, value: &Frame<'_>) -> Result<Range<usize>, CodecError> {
        match value {
            Frame::Bulk(payload) => {
                self.begin_value(false, 1)?;
                self.blob_span(b'$', payload)
            }
            Frame::Chunked(chunks) => {
                self.begin_value(true, 1)?;
                self.chunked_span(chunks)
            }
            _ => Err(Invalid("expected bulk command argument")),
        }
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
        self.begin_value(group, depth)?;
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
            Frame::Chunked(chunks) => self.chunked_span(chunks).map(|_| ()),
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

fn without_attributes<'a>(mut value: Frame<'a>) -> Frame<'a> {
    while let Frame::Attribute(_, inner) = value {
        value = *inner;
    }
    value
}

pub(crate) struct NormalizedRequest {
    pub(crate) wire: Vec<u8>,
    pub(crate) spans: Vec<(usize, usize)>,
}

impl Decoder {
    /// Adapt a fragmented extended RESP3 request to the server's existing bulk
    /// argument parser. Only this path copies discontiguous command arguments.
    pub fn normalize_request(
        &mut self,
        input: &[u8],
        version: RespVersion,
    ) -> Result<Option<(Vec<u8>, usize)>, CodecError> {
        self.normalize_request_with(input, version, |args, encoder| {
            for arg in args {
                encoder.request_argument(&without_attributes(arg))?;
            }
            Ok(())
        })
        .map(|request| request.map(|(wire, (), used)| (wire, used)))
    }

    pub(crate) fn normalize_command(
        &mut self,
        input: &[u8],
        version: RespVersion,
    ) -> Result<Option<(NormalizedRequest, usize)>, CodecError> {
        self.normalize_request_with(input, version, |args, encoder| {
            let mut spans = args
                .map(|arg| {
                    let span = encoder.request_argument(&without_attributes(arg))?;
                    Ok((span.start, span.end))
                })
                .collect::<Result<Vec<_>, CodecError>>()?;
            // Consuming collection can reuse the larger Frame allocation.
            // Retain only the completed command's offset directory afterward.
            spans.shrink_to_fit();
            Ok(spans)
        })
        .map(|request| request.map(|(wire, spans, used)| (NormalizedRequest { wire, spans }, used)))
    }

    fn normalize_request_with<'input, T>(
        &mut self,
        input: &'input [u8],
        version: RespVersion,
        encode: impl FnOnce(
            std::vec::IntoIter<Frame<'input>>,
            &mut Encoder<'_>,
        ) -> Result<T, CodecError>,
    ) -> Result<Option<(Vec<u8>, T, usize)>, CodecError> {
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
        let mut out = Vec::new();
        let mut encoder = Encoder {
            out: &mut out,
            start: 0,
            version: RespVersion::Resp2,
            limits,
            items: 0,
        };
        encoder.number(b'*', args.len())?;
        let encoded = encode(args.into_iter(), &mut encoder)?;
        Ok(Some((out, encoded, used)))
    }
}

pub fn normalize_request(
    input: &[u8],
    version: RespVersion,
) -> Result<Option<(Vec<u8>, usize)>, CodecError> {
    Decoder::default().normalize_request(input, version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use RespVersion::{Resp2, Resp3};

    // The original normalization body and subsequent bulk parser remain an
    // oracle for the new service projection, including error precedence.
    fn original_normalize_request(
        decoder: &mut Decoder,
        input: &[u8],
        version: RespVersion,
    ) -> Result<Option<(Vec<u8>, usize)>, CodecError> {
        let limits = Limits {
            max_items: crate::limits::MAX_COMMAND_ARGS + 1,
            ..Limits::default()
        };
        let Some((value, used)) = decoder.decode(input, version, limits)? else {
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
        let mut out = Vec::new();
        let mut encoder = Encoder {
            out: &mut out,
            start: 0,
            version: Resp2,
            limits,
            items: 0,
        };
        encoder.number(b'*', args.len())?;
        for arg in args {
            match without_attributes(arg) {
                arg @ (Frame::Bulk(_) | Frame::Chunked(_)) => encoder.value(&arg, 1, false)?,
                _ => return Err(Invalid("expected bulk command argument")),
            }
        }
        Ok(Some((out, used)))
    }

    fn compare_normalized(
        original: Result<Option<(Vec<u8>, usize)>, CodecError>,
        command: Result<Option<(NormalizedRequest, usize)>, CodecError>,
        public: Result<Option<(Vec<u8>, usize)>, CodecError>,
    ) -> bool {
        assert_eq!(public, original);
        match (original, command) {
            (Ok(None), Ok(None)) => false,
            (Err(before), Err(after)) => {
                assert_eq!(before, after);
                true
            }
            (Ok(Some((wire, used))), Ok(Some((command, consumed)))) => {
                assert_eq!(consumed, used);
                assert_eq!(command.wire, wire);
                let mut parser = crate::resp::Decoder::default();
                assert!(matches!(
                    parser.parse(&wire),
                    Ok(Some(crate::resp::Frame::Command(end))) if end == wire.len()
                ));
                let expected: Vec<_> = parser.command(&wire).tail(0).collect();
                let actual: Vec<_> = crate::resp::Args::from_spans(&command.wire, &command.spans)
                    .tail(0)
                    .collect();
                assert_eq!(actual, expected);
                true
            }
            _ => panic!("normalization result changed"),
        }
    }

    fn compare_every_split(input: &[u8], version: RespVersion) {
        const NEXT: &[u8] = b"*1\r\n$4\r\nPING\r\n";
        let pipeline = [input, NEXT].concat();
        for split in 0..=input.len() {
            let mut original = Decoder::default();
            let mut command = Decoder::default();
            let mut public = Decoder::default();
            if !compare_normalized(
                original_normalize_request(&mut original, &input[..split], version),
                command.normalize_command(&input[..split], version),
                public.normalize_request(&input[..split], version),
            ) {
                assert!(compare_normalized(
                    original_normalize_request(&mut original, &pipeline, version),
                    command.normalize_command(&pipeline, version),
                    public.normalize_request(&pipeline, version),
                ));
            }
        }
        let mut original = Decoder::default();
        let mut command = Decoder::default();
        let mut public = Decoder::default();
        let mut finished = false;
        for end in 0..=input.len() {
            if compare_normalized(
                original_normalize_request(&mut original, &input[..end], version),
                command.normalize_command(&input[..end], version),
                public.normalize_request(&input[..end], version),
            ) {
                finished = true;
                break;
            }
        }
        assert!(finished, "fixture did not complete or fail");
        let mut original = Decoder::default();
        let mut command = Decoder::default();
        let mut public = Decoder::default();
        let reference = original_normalize_request(&mut original, &pipeline, version);
        let public_result = public.normalize_request(&pipeline, version);
        let candidate = command.normalize_command(&pipeline, version);
        let used = candidate
            .as_ref()
            .ok()
            .and_then(|value| value.as_ref())
            .map(|(_, used)| *used);
        compare_normalized(reference, candidate, public_result);
        if let Some(used) = used {
            assert_eq!(used, input.len());
            compare_normalized(
                original_normalize_request(&mut original, &pipeline[used..], version),
                command.normalize_command(&pipeline[used..], version),
                public.normalize_request(&pipeline[used..], version),
            );
        }
    }

    #[test]
    fn normalized_spans_match_original_wire_and_args_at_every_split() {
        for input in [
            b"*1\r\n$4\r\nPING\r\n".as_slice(),
            b"|0\r\n*2\r\n$4\r\nECHO\r\n$0\r\n\r\n",
            b"|0\r\n|1\r\n+meta\r\n%1\r\n+k\r\n#t\r\n*?\r\n$4\r\nECHO\r\n|0\r\n$?\r\n;2\r\n\xff\0\r\n;2\r\n\r\n\r\n;1\r\nX\r\n;0\r\n.\r\n",
            b"*?\r\n$4\r\nECHO\r\n$?\r\n;0\r\n.\r\n",
            b"*3\r\n|0\r\n$3\r\nSET\r\n|0\r\n|0\r\n$1\r\nk\r\n$3\r\n\0\xffX\r\n",
        ] {
            for version in [Resp2, Resp3] {
                compare_every_split(input, version);
            }
        }
        for size in [0, 1, 9, 10, 99, 100, 999, 1000] {
            let mut input = format!("|0\r\n*2\r\n$4\r\nECHO\r\n${size}\r\n").into_bytes();
            input.extend((0..size).map(|i| [b'\0', b'\r', b'\n', 255][i % 4]));
            input.extend_from_slice(b"\r\n");
            compare_every_split(&input, Resp3);
        }
    }

    #[test]
    fn normalized_spans_preserve_decode_and_argument_error_precedence() {
        let mut inputs = vec![
            b"*0\r\n".to_vec(),
            b"*?\r\n.\r\n".to_vec(),
            b"|0\r\n_\r\n".to_vec(),
            b"*1\r\n+PING\r\n".to_vec(),
            b"*1\r\n=8\r\ntxt:PING\r\n".to_vec(),
            b"*1\r\n$-1\r\n".to_vec(),
            b"*1\r\n|0\r\n#t\r\n".to_vec(),
            b"*2\r\n#t\r\n$1\r\nx!\r\n".to_vec(),
            b"|1\r\n+k\r\n>1\r\n:1\r\n*1\r\n$4\r\nPING\r\n".to_vec(),
            b"*1\r\n$?\r\n;1\r\nx\r!;0\r\n".to_vec(),
            b"*1\r\n$?\r\n;-1\r\n".to_vec(),
        ];
        inputs.push(format!("*{}\r\n", crate::limits::MAX_COMMAND_ARGS + 1).into_bytes());
        inputs.push(format!("*2\r\n#t\r\n${}\r\n", crate::limits::MAX_BULK + 1).into_bytes());
        inputs
            .push(format!("*1\r\n$?\r\n;1\r\nx\r\n;{}\r\n", crate::limits::MAX_BULK).into_bytes());
        let mut deep = b"|0\r\n".repeat(MAX_DEPTH + 1);
        deep.extend_from_slice(b"*1\r\n$4\r\nPING\r\n");
        inputs.push(deep);
        for input in &inputs {
            for version in [Resp2, Resp3] {
                compare_every_split(input, version);
            }
        }
        assert_eq!(
            normalize_request(b"*2\r\n#t\r\n$1\r\nx!\r\n", Resp3),
            Err(Invalid("invalid blob terminator"))
        );
        assert_eq!(normalize_request(&inputs[12], Resp3), Err(Limit));
    }

    // Frozen Bulk/Chunked branches from Encoder::value before span recording.
    // Keep their own accounting and emission, rather than using the new helpers.
    fn original_argument(encoder: &mut Encoder<'_>, value: &Frame<'_>) -> Result<(), CodecError> {
        if encoder.items == encoder.limits.max_items {
            return Err(Limit);
        }
        encoder.items += 1;
        match value {
            Frame::Bulk(payload) => {
                if payload.len() > encoder.limits.max_bulk {
                    return Err(Limit);
                }
                encoder.number(b'$', payload.len())?;
                encoder.append(payload)?;
                encoder.append(b"\r\n")
            }
            Frame::Chunked(chunks) => {
                let len = chunks.iter().try_fold(0usize, |len, chunk| {
                    if chunk.is_empty() {
                        return Err(Invalid("empty nonterminal chunk"));
                    }
                    len.checked_add(chunk.len())
                        .filter(|&n| n <= encoder.limits.max_bulk)
                        .ok_or(Limit)
                })?;
                if chunks.len() > encoder.limits.max_items - encoder.items {
                    return Err(Limit);
                }
                encoder.items += chunks.len();
                let r3 = encoder.version == Resp3;
                if r3 {
                    encoder.append(b"$?\r\n")?;
                } else {
                    encoder.number(b'$', len)?;
                }
                for chunk in chunks {
                    if r3 {
                        if chunk.len() > encoder.limits.max_bulk {
                            return Err(Limit);
                        }
                        encoder.number(b';', chunk.len())?;
                        encoder.append(chunk)?;
                        encoder.append(b"\r\n")?;
                    } else {
                        encoder.append(chunk)?;
                    }
                }
                encoder.append(if r3 { b";0\r\n" } else { b"\r\n" })
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn span_recording_preserves_encoder_limits_partial_bytes_and_item_counts() {
        let values = [
            Frame::Bulk(b""),
            Frame::Bulk(b"\0\xffX"),
            Frame::Chunked(vec![]),
            Frame::Chunked(vec![b"x", b"\r\n"]),
            Frame::Chunked(vec![b"x", b""]),
        ];
        for max_frame in [0, 1, 5, 8, 16, 32] {
            for max_bulk in [0, 1, 2, 4] {
                for max_items in [0, 1, 2, 4, 8] {
                    for items in 0..=max_items {
                        for version in [Resp2, Resp3] {
                            for value in &values {
                                let limits = Limits {
                                    max_frame,
                                    max_bulk,
                                    max_items,
                                };
                                let mut before = b"+earlier\r\n".to_vec();
                                let mut after = before.clone();
                                let start = before.len();
                                let mut original = Encoder {
                                    out: &mut before,
                                    start,
                                    version,
                                    limits,
                                    items,
                                };
                                let mut candidate = Encoder {
                                    out: &mut after,
                                    start,
                                    version,
                                    limits,
                                    items,
                                };
                                let expected = original_argument(&mut original, value);
                                let actual = if version == Resp2 {
                                    candidate.request_argument(value).map(|span| {
                                        let payload = match value {
                                            Frame::Bulk(bytes) => bytes.to_vec(),
                                            Frame::Chunked(chunks) => chunks.concat(),
                                            _ => unreachable!(),
                                        };
                                        assert_eq!(&candidate.out[span], payload);
                                    })
                                } else {
                                    candidate.value(value, 1, false)
                                };
                                assert_eq!(actual, expected);
                                assert_eq!(candidate.items, original.items);
                                assert_eq!(after, before);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_type_survives_every_split_and_a_following_reply() {
        let examples: &[&[u8]] = &[
            b"+OK\r\n",
            b"-ERR reason\r\n",
            b":-9223372036854775808\r\n",
            b"$5\r\n\0\xff\r\na\r\n",
            b"_\r\n",
            b"#t\r\n",
            b"#f\r\n",
            b",1.25\r\n",
            b",inf\r\n",
            b",-inf\r\n",
            b",nan\r\n",
            b"(+9846389876587654567890\r\n",
            b"!4\r\nE\r\n\0\r\n",
            b"=4\r\ntxt:\r\n",
            b"*2\r\n+one\r\n~0\r\n",
            b"%1\r\n*0\r\n#f\r\n",
            b"~2\r\n:1\r\n:2\r\n",
            b">2\r\n+message\r\n$0\r\n\r\n",
            b"|1\r\n+k\r\n:1\r\n|0\r\n>1\r\n$1\r\np\r\n",
            b"*1\r\n|1\r\n|0\r\n+k\r\n~0\r\n:4\r\n",
            b"$?\r\n;1\r\n\xff\r\n;2\r\n\r\n\r\n;0\r\n",
            b"$?\r\n;0\r\n",
            b"*?\r\n.\r\n",
            b"%?\r\n|0\r\n$?\r\n;0\r\n~?\r\n:42\r\n.\r\n.\r\n",
        ];
        for &wire in examples {
            let pipeline = [wire, b"+NEXT\r\n"].concat();
            for split in 0..wire.len() {
                let mut decoder = Decoder::default();
                assert_eq!(
                    decoder
                        .decode(&wire[..split], Resp3, Limits::default())
                        .unwrap(),
                    None,
                    "{wire:?} at {split}"
                );
                let (value, used) = decoder
                    .decode(&pipeline, Resp3, Limits::default())
                    .unwrap()
                    .unwrap();
                assert_eq!(used, wire.len());
                let mut output = Vec::new();
                encode(&value, Resp3, &mut output).unwrap();
                assert_eq!(output, wire);
                assert_eq!(
                    decoder
                        .decode(&pipeline[used..], Resp2, Limits::default())
                        .unwrap()
                        .unwrap()
                        .0,
                    Frame::Simple(b"NEXT")
                );
            }
        }
    }

    #[test]
    fn resp2_nulls_and_negotiated_replies() {
        for (wire, value) in [
            (b"$-1\r\n".as_slice(), Frame::NullBulk),
            (b"*-1\r\n".as_slice(), Frame::NullArray),
        ] {
            assert_eq!(
                decode(wire, Resp2, Limits::default()).unwrap(),
                Some((value.clone(), wire.len()))
            );
            let mut output = Vec::new();
            encode(&value, Resp2, &mut output).unwrap();
            encode(&value, Resp3, &mut output).unwrap();
            assert_eq!(output, [wire, b"_\r\n"].concat());
        }
        let value = Frame::Attribute(
            vec![],
            Box::new(Frame::Map(vec![(
                Frame::Simple(b"k"),
                Frame::Set(vec![Frame::Boolean(false), Frame::Double(1.5)]),
            )])),
        );
        let mut out = Vec::new();
        encode(&value, Resp2, &mut out).unwrap();
        assert_eq!(out, b"*2\r\n+k\r\n*2\r\n:0\r\n$3\r\n1.5\r\n");
        assert!(decode(b"#t\r\n", Resp2, Limits::default()).is_err());
        assert!(decode(b"*?\r\n.\r\n", Resp2, Limits::default()).is_err());
    }

    #[test]
    fn fragmented_request_with_metadata_and_discontiguous_binary_arguments() {
        let wire = b"|0\r\n*?\r\n$4\r\nECHO\r\n|1\r\n+key\r\n#t\r\n$?\r\n;2\r\n\xff\0\r\n;1\r\nX\r\n;0\r\n.\r\n";
        let mut decoder = Decoder::default();
        for end in 0..wire.len() {
            assert_eq!(
                decoder.normalize_request(&wire[..end], Resp3).unwrap(),
                None
            );
        }
        assert_eq!(
            decoder.normalize_request(wire, Resp3).unwrap(),
            Some((
                b"*2\r\n$4\r\nECHO\r\n$3\r\n\xff\0X\r\n".to_vec(),
                wire.len()
            ))
        );
        assert!(normalize_request(b"*1\r\n#t\r\n", Resp3).is_err());
    }

    #[test]
    fn rejects_malformed_without_consuming_next_pipeline_reply() {
        for &wire in &[
            b"+line\n".as_slice(),
            b"-line\r!",
            b"$1\r\nx!",
            b"$1\r\nx\r!",
            b"$-2\r\n",
            b"$+1\r\n",
            b"*\r\n",
            b"*184467440737095516161\r\n",
            b"!1\r\nx\n",
            b"=?\r\n",
            b"=3\r\ntxt\r\n",
            b"=4\r\ntxt-\r\n",
            b"#T\r\n",
            b"_x\r\n",
            b":9223372036854775808\r\n",
            b"(+-42\r\n",
            b",-nan\r\n",
            b",.5\r\n",
            b",5.\r\n",
            b",1e\r\n",
            b",+inf\r\n",
            b",1E999\r\n",
            b"|?\r\n",
            b">?\r\n",
            b">0\r\n",
            b">1\r\n:1\r\n",
            b"*1\r\n>1\r\n+k\r\n",
            b".\r\n",
            b";0\r\n",
            b"$?\r\n.\r\n",
            b"%?\r\n+k\r\n.\r\n",
            b"*?\r\n.x\r\n",
        ] {
            let mut decoder = Decoder::default();
            assert!(
                decoder.decode(wire, Resp3, Limits::default()).is_err(),
                "{wire:?}"
            );
            assert_eq!(
                decoder
                    .decode(b":1\r\n", Resp3, Limits::default())
                    .unwrap()
                    .unwrap()
                    .0,
                Frame::Integer(1)
            );
        }
    }

    #[test]
    fn budgets_include_framing_all_descendants_and_summed_chunks() {
        let l = Limits {
            max_frame: 32,
            max_bulk: 2,
            max_items: 4,
        };
        for wire in [
            b"$3\r\n".as_slice(),
            b"$?\r\n;2\r\nab\r\n;1\r\n",
            b"*4\r\n",
            b"*2\r\n*1\r\n*1\r\n:1\r\n:2\r\n",
            b"+abcdefghijklmnopqrstuvwxyz0123456789",
        ] {
            assert_eq!(decode(wire, Resp3, l), Err(Limit), "{wire:?}");
        }
        let l = Limits { max_frame: 4, ..l };
        assert_eq!(
            decode(b"+x\r\n+abc\r\n", Resp3, l).unwrap(),
            Some((Frame::Simple(b"x"), 4))
        );
        assert_eq!(decode(b"$1\r\na\r\n", Resp3, l), Err(Limit));
        let mut deep = b"|0\r\n".repeat(MAX_DEPTH + 1);
        deep.extend_from_slice(b":1\r\n");
        assert_eq!(decode(&deep, Resp3, Limits::default()), Err(Limit));
        let mut deep_empty = Frame::Array(Vec::new());
        for _ in 0..MAX_DEPTH {
            deep_empty = Frame::Array(vec![deep_empty]);
        }
        assert_eq!(encode(&deep_empty, Resp3, &mut Vec::new()), Err(Limit));
    }

    #[test]
    fn partial_encode_rolls_back_and_bulk_borrows_input() {
        let mut out = b"+earlier\r\n".to_vec();
        let before = out.clone();
        assert!(
            encode(
                &Frame::Array(vec![Frame::Integer(42), Frame::Simple(b"bad\rdata")]),
                Resp3,
                &mut out
            )
            .is_err()
        );
        assert_eq!(out, before);
        let bytes = b"$4\r\ndata\r\n";
        let Some((Frame::Bulk(data), _)) = decode(bytes, Resp3, Limits::default()).unwrap() else {
            panic!()
        };
        assert_eq!(data.as_ptr(), bytes[4..].as_ptr());
        let Some((Frame::Double(n), _)) =
            decode(b",+1.5E-3\r\n", Resp3, Limits::default()).unwrap()
        else {
            panic!()
        };
        assert_eq!(n, 0.0015);
    }
}
