//! Bounded borrowed stream results for direct script projection.
use super::StreamLimits;
use crate::resp_codec::RespVersion;
use crate::{resp, script_budget};
use nazo_state::native::{StreamFieldsRef, StreamRangeView, StreamReadView};
use smallvec::SmallVec;
use std::{io, ops::Range};

struct Row {
    id: SmallVec<[u8; 64]>,
    fields: Range<usize>,
}
pub(crate) struct StreamPage<'a> {
    rows: SmallVec<[Row; 8]>,
    fields: SmallVec<[&'a [u8]; 32]>,
    wire: usize,
    items: usize,
}
impl<'a> StreamPage<'a> {
    fn empty() -> Self {
        Self {
            rows: SmallVec::new(),
            fields: SmallVec::new(),
            wire: 0,
            items: 1,
        }
    }
    pub(super) fn read(view: StreamRangeView<'a>) -> io::Result<Option<Self>> {
        let mut page = Self::empty();
        let result = view.visit(|id, fields| page.push(id, fields))?;
        Ok(result.map(|_| page))
    }
    fn push(&mut self, id: &[u8], fields: StreamFieldsRef<'a>) -> io::Result<()> {
        let count = fields.len().saturating_mul(2);
        self.items = self.items.saturating_add(3).saturating_add(count);
        if self.items > script_budget::SCRIPT_ITEMS {
            return Err(budget());
        }
        // Exact RESP bytes without the enclosing result's array header.
        self.wire = self
            .wire
            .saturating_add(4 + bytes_size(id)? + header_size(count));
        let start = self.fields.len();
        for field in fields {
            let (name, value) = field?;
            self.wire = self
                .wire
                .saturating_add(bytes_size(name)?)
                .saturating_add(bytes_size(value)?);
            if self.wire_bound() > script_budget::SCRIPT_FRAME_BYTES {
                return Err(budget());
            }
            self.fields.push(name);
            self.fields.push(value);
        }
        self.rows.push(Row {
            id: SmallVec::from_slice(id),
            fields: start..self.fields.len(),
        });
        if self.wire_bound() > script_budget::SCRIPT_FRAME_BYTES {
            return Err(budget());
        }
        Ok(())
    }
    pub(crate) fn wire_bound(&self) -> usize {
        self.wire + header_size(self.rows.len())
    }
    pub(crate) fn view(&self) -> StreamPageView<'_> {
        StreamPageView {
            rows: &self.rows,
            fields: &self.fields,
            wire: self.wire_bound(),
        }
    }
}

pub(crate) struct StreamPageView<'a> {
    rows: &'a [Row],
    fields: &'a [&'a [u8]],
    wire: usize,
}
impl StreamPageView<'_> {
    pub(crate) fn wire_bound(&self) -> usize {
        self.wire
    }
    pub(crate) fn rows(&self) -> impl Iterator<Item = (&[u8], &[&[u8]])> {
        self.rows
            .iter()
            .map(|r| (r.id.as_slice(), &self.fields[r.fields.clone()]))
    }
    pub(crate) fn append(&self, out: &mut Vec<u8>) {
        resp::array(out, self.rows.len());
        for (id, fields) in self.rows() {
            resp::array(out, 2);
            resp::bulk(out, Some(id));
            resp::array(out, fields.len());
            for field in fields {
                resp::bulk(out, Some(field));
            }
        }
    }
    pub(crate) fn detach(&self) -> OwnedStreamPage {
        let mut page = OwnedStreamPage {
            bytes: Vec::with_capacity(self.wire),
            spans: Vec::new(),
            rows: Vec::new(),
        };
        for (id, fields) in self.rows() {
            let start = page.spans.len();
            for value in std::iter::once(id).chain(fields.iter().copied()) {
                let begin = page.bytes.len();
                page.bytes.extend_from_slice(value);
                page.spans.push(begin..page.bytes.len());
            }
            page.rows.push(start..page.spans.len());
        }
        page
    }
}

/// A Function's native result crosses the VM host boundary. Move a single
/// bounded backing allocation rather than round-tripping through RESP.
pub(crate) struct OwnedStreamPage {
    bytes: Vec<u8>,
    spans: Vec<Range<usize>>,
    rows: Vec<Range<usize>>,
}
impl OwnedStreamPage {
    pub(crate) fn rows(&self) -> impl Iterator<Item = (&[u8], impl Iterator<Item = &[u8]>)> {
        self.rows.iter().map(|row| {
            let spans = &self.spans[row.clone()];
            (
                &self.bytes[spans[0].clone()],
                spans[1..].iter().map(|span| &self.bytes[span.clone()]),
            )
        })
    }
}

fn header_size(count: usize) -> usize {
    resp::decimal_digits(count) + 3
}
fn budget() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "ERR script command reply exceeds budget",
    )
}
fn bytes_size(value: &[u8]) -> io::Result<usize> {
    if value.len() > script_budget::SCRIPT_VALUE_BYTES {
        return Err(budget());
    }
    Ok(value.len() + resp::decimal_digits(value.len()) + 5)
}

pub(crate) struct StreamBatch<'a> {
    streams: Vec<(&'a [u8], StreamPage<'a>)>,
    wire: usize,
}
impl<'a> StreamBatch<'a> {
    pub(super) fn read(
        view: StreamReadView<'a>,
        limits: StreamLimits,
        version: RespVersion,
    ) -> io::Result<Option<Self>> {
        let mut batch = Self {
            streams: Vec::new(),
            wire: 0,
        };
        let mut emitted = 0usize;
        let mut items = 1usize;
        view.visit(|key, records| {
            if limits.exhausted_bytes(emitted, batch.wire) {
                return Ok(());
            }
            let tuple = usize::from(version == RespVersion::Resp2);
            let prefix = bytes_size(key)? + 4 * tuple;
            let mut page = StreamPage::empty();
            records.visit(|id, fields| {
                if limits.exhausted_bytes(emitted, batch.wire + prefix + page.wire) {
                    return Ok(false);
                }
                page.push(id, fields)?;
                if items + tuple + 1 + page.items > script_budget::SCRIPT_ITEMS
                    || batch.wire + prefix + page.wire_bound() + 8
                        > script_budget::SCRIPT_FRAME_BYTES
                {
                    return Err(budget());
                }
                emitted += 1;
                Ok(true)
            })?;
            items += tuple + 1 + page.items;
            batch.wire += prefix + page.wire_bound();
            batch.streams.push((key, page));
            if items > script_budget::SCRIPT_ITEMS
                || batch.wire_bound() > script_budget::SCRIPT_FRAME_BYTES
            {
                return Err(budget());
            }
            Ok(())
        })?;
        Ok((!batch.streams.is_empty()).then_some(batch))
    }
    pub(crate) fn wire_bound(&self) -> usize {
        self.wire + header_size(self.streams.len())
    }
    pub(crate) fn view(&self) -> StreamBatchView<'_> {
        StreamBatchView {
            streams: self
                .streams
                .iter()
                .map(|(key, page)| (*key, page.view()))
                .collect(),
            wire: self.wire_bound(),
        }
    }
}
pub(crate) struct StreamBatchView<'a> {
    streams: Vec<(&'a [u8], StreamPageView<'a>)>,
    wire: usize,
}
impl StreamBatchView<'_> {
    pub(crate) fn wire_bound(&self) -> usize {
        self.wire
    }
    pub(crate) fn rows(&self) -> impl Iterator<Item = (&[u8], &StreamPageView<'_>)> {
        self.streams.iter().map(|(key, page)| (*key, page))
    }
    pub(crate) fn append(&self, out: &mut Vec<u8>, version: RespVersion) {
        resp::aggregate_header(
            out,
            if version == RespVersion::Resp3 {
                b'%'
            } else {
                b'*'
            },
            self.streams.len(),
        );
        for (key, page) in self.rows() {
            if version == RespVersion::Resp2 {
                resp::array(out, 2);
            }
            resp::bulk(out, Some(key));
            page.append(out);
        }
    }
    pub(crate) fn detach(&self) -> OwnedStreamBatch {
        OwnedStreamBatch(
            self.streams
                .iter()
                .map(|(key, page)| (key.to_vec(), page.detach()))
                .collect(),
        )
    }
}
pub(crate) struct OwnedStreamBatch(Vec<(Vec<u8>, OwnedStreamPage)>);
impl OwnedStreamBatch {
    pub(crate) fn rows(&self) -> impl Iterator<Item = (&[u8], &OwnedStreamPage)> {
        self.0.iter().map(|(key, page)| (key.as_slice(), page))
    }
}
