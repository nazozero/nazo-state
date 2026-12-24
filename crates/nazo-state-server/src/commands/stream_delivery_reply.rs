//! A bounded typed snapshot of a consumer delivery. Native fields may point
//! into a mutable staging image, so retain them in one arena until the
//! enclosing transaction commits. Ordinary wire delivery does not use this.
use super::GroupOutput;
use crate::{
    commands::{ReplyLimits, StreamLimits},
    resp,
    resp_codec::RespVersion,
};
use nazo_state::native::StreamFieldsRef;
use std::{io, ops::Range};

struct Row {
    id: Range<usize>,
    fields: Option<Range<usize>>,
    claim: Option<(u64, u64)>,
}
struct Stream {
    key: Range<usize>,
    rows: Range<usize>,
}
pub(crate) struct GroupPage {
    bytes: Vec<u8>,
    fields: Vec<Range<usize>>,
    rows: Vec<Row>,
    streams: Vec<Stream>,
    version: RespVersion,
    wire: usize,
    items: usize,
    limits: ReplyLimits,
    work: Option<usize>,
    start: Option<(Range<usize>, usize, usize, usize)>,
}
pub(crate) struct GroupRowView<'a> {
    pub id: &'a [u8],
    pub fields: Option<&'a [Range<usize>]>,
    pub claim: Option<(u64, u64)>,
}
impl GroupPage {
    pub(super) fn new(version: RespVersion, limits: ReplyLimits, work: Option<usize>) -> Self {
        Self {
            bytes: Vec::new(),
            fields: Vec::new(),
            rows: Vec::new(),
            streams: Vec::new(),
            version,
            wire: 0,
            items: 1,
            limits,
            work,
            start: None,
        }
    }
    fn room(&self) -> io::Result<()> {
        if self.items > self.limits.nodes || self.wire.saturating_add(24) > self.limits.frame_bytes
        {
            Err(budget())
        } else {
            Ok(())
        }
    }
    fn store(&mut self, value: &[u8]) -> io::Result<Range<usize>> {
        if value.len() > self.limits.value_bytes {
            return Err(budget());
        }
        self.wire = self
            .wire
            .saturating_add(value.len() + resp::decimal_digits(value.len()) + 5);
        self.room()?;
        let start = self.bytes.len();
        self.bytes.extend_from_slice(value);
        Ok(start..self.bytes.len())
    }
    pub(crate) fn bytes(&self, span: &Range<usize>) -> &[u8] {
        &self.bytes[span.clone()]
    }
    pub(crate) fn wire_bound(&self) -> usize {
        self.wire + resp::decimal_digits(self.streams.len()) + 3
    }
    fn row(&self, row: &Row) -> GroupRowView<'_> {
        GroupRowView {
            id: self.bytes(&row.id),
            fields: row.fields.as_ref().map(|span| &self.fields[span.clone()]),
            claim: row.claim,
        }
    }
    pub(crate) fn streams(
        &self,
    ) -> impl Iterator<Item = (&[u8], impl ExactSizeIterator<Item = GroupRowView<'_>>)> {
        self.streams.iter().map(|s| {
            (
                self.bytes(&s.key),
                self.rows[s.rows.clone()].iter().map(|r| self.row(r)),
            )
        })
    }
    pub(crate) fn append(&self, out: &mut Vec<u8>, v: RespVersion) {
        resp::aggregate_header(
            out,
            if v == RespVersion::Resp3 { b'%' } else { b'*' },
            self.streams.len(),
        );
        for (key, rows) in self.streams() {
            if v == RespVersion::Resp2 {
                resp::array(out, 2);
            }
            resp::bulk(out, Some(key));
            append_rows(self, out, rows, false, v);
        }
    }
}
fn append_rows<'a>(
    arena: &GroupPage,
    out: &mut Vec<u8>,
    rows: impl ExactSizeIterator<Item = GroupRowView<'a>>,
    just_id: bool,
    v: RespVersion,
) {
    resp::array(out, rows.len());
    for row in rows {
        if just_id {
            resp::bulk(out, Some(row.id));
            continue;
        }
        resp::array(out, if row.claim.is_some() { 4 } else { 2 });
        resp::bulk(out, Some(row.id));
        if let Some(fields) = row.fields {
            resp::array(out, fields.len());
            for field in fields {
                resp::bulk(out, Some(arena.bytes(field)));
            }
        } else {
            out.extend_from_slice(if v == RespVersion::Resp3 {
                b"_\r\n"
            } else {
                b"*-1\r\n"
            });
        }
        if let Some((idle, deliveries)) = row.claim {
            super::int(out, idle.min(i64::MAX as u64) as i64);
            super::int(out, deliveries.min(i64::MAX as u64) as i64);
        }
    }
}
fn budget() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "ERR script command reply exceeds budget",
    )
}
impl GroupOutput for GroupPage {
    fn work(&self) -> Option<usize> {
        self.work
    }
    fn exhausted(&self, limits: StreamLimits, emitted: usize, _in_stream: bool) -> bool {
        limits.exhausted_bytes(emitted, self.wire)
    }
    fn begin(&mut self, key: &[u8]) -> io::Result<()> {
        let wire = self.wire;
        let items = self.items;
        self.items += if self.version == RespVersion::Resp2 {
            3
        } else {
            2
        };
        self.wire += if self.version == RespVersion::Resp2 {
            4
        } else {
            0
        };
        let key = self.store(key)?;
        self.start = Some((key, self.rows.len(), wire, items));
        Ok(())
    }
    fn entry(
        &mut self,
        id: &[u8],
        fields: Option<StreamFieldsRef<'_>>,
        claim: Option<(u64, u64)>,
    ) -> io::Result<()> {
        self.items = self.items.saturating_add(
            3 + usize::from(claim.is_some()) * 2 + fields.map_or(0, |f| f.len().saturating_mul(2)),
        );
        self.wire += 4;
        let id = self.store(id)?;
        let fields = if let Some(fields) = fields {
            self.wire += resp::decimal_digits(fields.len() * 2) + 3;
            let start = self.fields.len();
            for field in fields {
                let (name, value) = field?;
                let name = self.store(name)?;
                let value = self.store(value)?;
                self.fields.extend([name, value]);
            }
            Some(start..self.fields.len())
        } else {
            self.wire += if self.version == RespVersion::Resp3 {
                3
            } else {
                5
            };
            None
        };
        if let Some((idle, deliveries)) = claim {
            self.wire += resp::decimal_digits(idle.min(i64::MAX as u64) as usize)
                + resp::decimal_digits(deliveries.min(i64::MAX as u64) as usize)
                + 6;
        }
        self.room()?;
        self.rows.push(Row { id, fields, claim });
        Ok(())
    }
    fn end(&mut self, include: bool, delivered: usize) -> io::Result<()> {
        let (key, start, wire, items) = self.start.take().expect("group stream begun");
        if include {
            self.wire += resp::decimal_digits(delivered) + 3;
            self.streams.push(Stream {
                key,
                rows: start..self.rows.len(),
            });
            self.room()
        } else {
            self.bytes.truncate(key.start);
            self.wire = wire;
            self.items = items;
            Ok(())
        }
    }
    fn finish(&mut self, _count: usize) -> io::Result<()> {
        self.room()
    }
}

/// Claims use the same bounded row arena as group deliveries, without a
/// stream-name wrapper. An autoclaim additionally carries its cursor and
/// deleted IDs. Every byte is admitted before the native edit commits.
pub(crate) struct ClaimPage {
    arena: GroupPage,
    cursor: Option<Range<usize>>,
    deleted: Vec<Range<usize>>,
    pub just_id: bool,
}

impl ClaimPage {
    pub(super) fn new(
        version: RespVersion,
        just_id: bool,
        limits: ReplyLimits,
        work: Option<usize>,
    ) -> Self {
        Self {
            arena: GroupPage::new(version, limits, work),
            cursor: None,
            deleted: Vec::new(),
            just_id,
        }
    }
    pub(super) fn entry(&mut self, id: &[u8], fields: StreamFieldsRef<'_>) -> io::Result<()> {
        if self.just_id {
            self.arena.items += 1;
            let id = self.arena.store(id)?;
            self.arena.rows.push(Row {
                id,
                fields: None,
                claim: None,
            });
            Ok(())
        } else {
            self.arena.entry(id, Some(fields), None)
        }
    }
    pub(super) fn begin_auto(&mut self, cursor: &[u8]) -> io::Result<()> {
        self.arena.items += 3;
        self.cursor = Some(self.arena.store(cursor)?);
        Ok(())
    }
    pub(super) fn deleted(&mut self, id: &[u8]) -> io::Result<()> {
        self.arena.items += 1;
        let span = self.arena.store(id)?;
        self.deleted.push(span);
        Ok(())
    }
    pub(crate) fn wire_bound(&self) -> usize {
        self.arena.wire + 24
    }
    pub(crate) fn bytes(&self, span: &Range<usize>) -> &[u8] {
        self.arena.bytes(span)
    }
    pub(crate) fn cursor(&self) -> Option<&[u8]> {
        self.cursor.as_ref().map(|span| self.bytes(span))
    }
    pub(crate) fn deleted_ids(&self) -> impl ExactSizeIterator<Item = &[u8]> {
        self.deleted.iter().map(|span| self.bytes(span))
    }
    pub(crate) fn rows(&self) -> impl ExactSizeIterator<Item = GroupRowView<'_>> {
        self.arena.rows.iter().map(|row| self.arena.row(row))
    }
    pub(crate) fn append(&self, out: &mut Vec<u8>, v: RespVersion) {
        if let Some(cursor) = self.cursor() {
            resp::array(out, 3);
            resp::bulk(out, Some(cursor));
        }
        append_rows(&self.arena, out, self.rows(), self.just_id, v);
        if self.cursor.is_some() {
            resp::array(out, self.deleted.len());
            for id in self.deleted_ids() {
                resp::bulk(out, Some(id));
            }
        }
    }
}
