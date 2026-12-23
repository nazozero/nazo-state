//! Shared statically dispatched search reply projection.
use crate::{resp, resp_codec::RespVersion};

// The wire encoder remains a direct Vec
// sink; scripts use a bounded flat typed page and never serialize RESP.
pub(crate) trait Sink {
    fn aggregate(&mut self, kind: u8, count: usize);
    fn text(&mut self, kind: u8, value: &[u8]);
    fn integer(&mut self, value: i64);
    fn null(&mut self, version: RespVersion);
    fn size(&self) -> usize;
    fn limit(&self) -> usize;
    fn combine(&mut self, other: Self)
    where
        Self: Sized;
}

impl Sink for Vec<u8> {
    fn aggregate(&mut self, kind: u8, count: usize) {
        super::header(self, kind, count);
    }
    fn text(&mut self, kind: u8, value: &[u8]) {
        if kind == b'$' {
            resp::bulk(self, Some(value));
            return;
        }
        self.push(kind);
        if kind == b'+' {
            self.extend(
                value
                    .iter()
                    .map(|&c| if matches!(c, b'\r' | b'\n') { b' ' } else { c }),
            );
        } else {
            self.extend_from_slice(value);
        }
        self.extend_from_slice(b"\r\n");
    }
    fn integer(&mut self, value: i64) {
        resp::int(self, value);
    }
    fn null(&mut self, version: RespVersion) {
        self.extend_from_slice(resp::nil(version));
    }
    fn size(&self) -> usize {
        self.len()
    }
    fn limit(&self) -> usize {
        crate::limits::MAX_FRAME
    }
    fn combine(&mut self, other: Self) {
        self.extend_from_slice(&other);
    }
}
#[cfg(feature = "lua")]
#[derive(Debug)]
pub(crate) enum ProjectionToken {
    Aggregate(u8, usize),
    Text(u8, std::ops::Range<usize>),
    Integer(i64),
    Null(RespVersion),
}

/// Bounded native search response events; one byte arena, no RESP framing or
/// per-node allocations. The function worker can take ownership directly.
#[cfg(feature = "lua")]
#[derive(Default)]
pub(crate) struct ProjectionPage {
    pub(crate) tokens: Vec<ProjectionToken>,
    pub(crate) bytes: Vec<u8>,
    bound: usize,
    exceeded: bool,
}

#[cfg(feature = "lua")]
impl ProjectionPage {
    fn reserve(&mut self, bytes: usize) -> bool {
        let Some(bound) = self
            .bound
            .checked_add(bytes)
            .and_then(|n| n.checked_add(32))
        else {
            self.exceeded = true;
            return false;
        };
        if self.exceeded
            || bound > crate::script_budget::SCRIPT_FRAME_BYTES
            || self.tokens.len() >= crate::script_budget::SCRIPT_COLLECTION_WORK
        {
            self.exceeded = true;
            return false;
        }
        self.bound = bound;
        true
    }
    pub(super) fn finish(self) -> std::io::Result<Self> {
        if self.exceeded {
            return Err(super::invalid("ERR script search reply exceeds budget"));
        }
        Ok(self)
    }
    pub(super) fn finish_data(self) -> std::io::Result<Self> {
        if self.tokens.len() > crate::script_budget::SCRIPT_ITEMS {
            return Err(super::invalid("ERR script search reply exceeds budget"));
        }
        self.finish()
    }
    pub(crate) fn bound(&self) -> usize {
        self.bound
    }
    pub(crate) fn append(&self, out: &mut Vec<u8>) {
        for token in &self.tokens {
            match token {
                ProjectionToken::Aggregate(kind, count) => out.aggregate(*kind, *count),
                ProjectionToken::Text(kind, range) => out.text(*kind, &self.bytes[range.clone()]),
                ProjectionToken::Integer(n) => out.integer(*n),
                ProjectionToken::Null(version) => out.null(*version),
            }
        }
    }
}

#[cfg(feature = "lua")]
impl Sink for ProjectionPage {
    fn aggregate(&mut self, kind: u8, count: usize) {
        if count > crate::script_budget::SCRIPT_ITEMS {
            self.exceeded = true;
        }
        if self.reserve(0) {
            self.tokens.push(ProjectionToken::Aggregate(kind, count));
        }
    }
    fn text(&mut self, kind: u8, value: &[u8]) {
        if !self.reserve(value.len()) {
            return;
        }
        let start = self.bytes.len();
        self.bytes.extend(value.iter().map(|&c| {
            if kind == b'+' && matches!(c, b'\r' | b'\n') {
                b' '
            } else {
                c
            }
        }));
        self.tokens
            .push(ProjectionToken::Text(kind, start..self.bytes.len()));
    }
    fn integer(&mut self, n: i64) {
        if self.reserve(0) {
            self.tokens.push(ProjectionToken::Integer(n));
        }
    }
    fn null(&mut self, version: RespVersion) {
        if self.reserve(0) {
            self.tokens.push(ProjectionToken::Null(version));
        }
    }
    fn size(&self) -> usize {
        if self.exceeded {
            self.limit() + 1
        } else {
            self.bound
        }
    }
    fn limit(&self) -> usize {
        crate::script_budget::SCRIPT_FRAME_BYTES
    }
    fn combine(&mut self, mut other: Self) {
        if self.exceeded
            || other.exceeded
            || self.bound.saturating_add(other.bound) > self.limit()
            || self.tokens.len().saturating_add(other.tokens.len())
                > crate::script_budget::SCRIPT_COLLECTION_WORK
        {
            self.exceeded = true;
            return;
        }
        self.bound += other.bound;
        let offset = self.bytes.len();
        if offset != 0 {
            for token in &mut other.tokens {
                if let ProjectionToken::Text(_, range) = token {
                    range.start += offset;
                    range.end += offset;
                }
            }
        }
        self.bytes.append(&mut other.bytes);
        self.tokens.append(&mut other.tokens);
    }
}
