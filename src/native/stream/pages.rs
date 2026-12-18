//! A stream owns its record pages. The directory is keyed by the first
//! *physical* ID (deleting that ID must not move the key). Only touched
//! pages enter an EXEC overlay. Publication is after successful submission.
use super::*;
use std::{collections::BTreeMap, sync::Arc};
#[derive(Debug, Clone)]
struct Body {
    data: Box<[u8]>,
    layout: Box<[u8]>,
}

// Keep physical records immutable. The deletion order is needed only for
// lossless RDB/byte export, the bit test is sufficient for normal reads.
#[derive(Debug, Clone, Default)]
struct Removed {
    mask: u128,
    order: smallvec::SmallVec<[u8; 8]>,
    bytes: usize,
}
#[derive(Debug, Clone)]
struct Page {
    // Both counts are bounded by the stream format. A zero stride means
    // variable-length records. No per-record offsets or on-disk fields.
    live: u32,
    stride: u32,
    body: Arc<Body>,
    removed: Option<Box<Removed>>,
}
struct Records<'a> {
    pack: Pack<'a>,
    mask: u128,
    pos: usize,
    // Sealed fixed-width pages omit the redundant field length and store
    // two 16-bit ID components relative to the first millisecond.
    compact: Option<(u64, usize, usize)>,
}
impl<'a> Records<'a> {
    #[inline]
    fn next(&mut self) -> io::Result<(Id, &'a [u8])> {
        loop {
            let row = if let Some((base, width, prefix)) = self.compact {
                let (item, rest) = self.pack.data.split_at_checked(width).ok_or_else(corrupt)?;
                self.pack.data = rest;
                self.pack.count -= 1;
                (short_id(base, item, prefix), &item[prefix..])
            } else {
                record(&mut self.pack)?
            };
            self.pos += 1;
            let skip = self.mask & 1 != 0;
            self.mask >>= 1;
            if !skip {
                return Ok(row);
            }
        }
    }
}
fn short_id(base: u64, row: &[u8], prefix: usize) -> Id {
    if prefix == 1 {
        return (base + row[0] as u64, 0);
    }
    (
        base + u16::from_le_bytes([row[0], row[1]]) as u64,
        u16::from_le_bytes([row[2], row[3]]) as u64,
    )
}

impl Page {
    fn physical(&self) -> usize {
        self.live() + self.removed.as_ref().map_or(0, |d| d.order.len())
    }

    // Canonical loads use the same compact representation as live appends.
    // The byte image, including deleted records, is unchanged on export.
    fn seal(mut self) -> Self {
        let n = self.live();
        let width = self.stride as usize;
        if width == 0 || !(2..=128).contains(&n) || self.removed.is_some() || self.saved() != 0 {
            return self;
        }
        let data = &self.body.data;
        let mut rows = data.chunks_exact(width);
        let Ok((base, _)) = read_id(&mut &data[..]) else {
            return self;
        };
        let narrow = rows
            .clone()
            .all(|row| matches!(read_id(&mut &row[..]),Ok((ms,0)) if ms-base<=255));
        let mut packed = Vec::with_capacity(8 + n * (width - if narrow { 19 } else { 16 }));
        packed.extend_from_slice(&base.to_le_bytes());
        for row in &mut rows {
            let Ok((ms, seq)) = read_id(&mut &row[..]) else {
                return self;
            };
            let (Ok(delta), Ok(seq)) = (u16::try_from(ms - base), u16::try_from(seq)) else {
                return self;
            };
            if narrow {
                packed.push(delta as u8)
            } else {
                packed.extend_from_slice(&delta.to_le_bytes());
                packed.extend_from_slice(&seq.to_le_bytes());
            }
            packed.extend_from_slice(&row[20..]);
        }
        Arc::make_mut(&mut self.body).data = packed.into_boxed_slice();
        self
    }
    // Keep the tail in its final layout from the second equal-width row.
    // On a width/ID overflow restore only this page to plain records.
    fn appended(&self, id: Id, bytes: &[u8], layout: Box<[u8]>) -> io::Result<Self> {
        let stride = self.stride as usize;
        if stride == bytes.len()
            && self.removed.is_none()
            && self.live() < 128
            && (self.live() == 1 || self.saved() != 0)
        {
            let data = &self.body.data;
            let base = u64::from_le_bytes(data[..8].try_into().unwrap());
            if let (Ok(delta), Ok(seq)) = (u16::try_from(id.0 - base), u16::try_from(id.1))
                && (self.live() != 1
                    || u64::from_le_bytes(data[8..16].try_into().unwrap()) <= u16::MAX as u64)
            {
                let first = self.live() == 1;
                let was_short = !first && self.narrow();
                let narrow =
                    delta <= 255 && seq == 0 && (was_short || (first && data[8..10] == [0, 0]));
                let width = stride - if narrow { 19 } else { 16 };
                let mut out = Vec::with_capacity(8 + (self.live() + 1) * width);
                if first {
                    out.extend_from_slice(&data[..8]);
                    if narrow {
                        out.push(0)
                    } else {
                        out.extend_from_slice(&[0, 0, data[8], data[9]])
                    }
                    out.extend_from_slice(&data[20..]);
                } else if was_short && !narrow {
                    out.extend_from_slice(&data[..8]);
                    for old in data[8..].chunks_exact(stride - 19) {
                        out.extend_from_slice(&[old[0], 0, 0, 0]);
                        out.extend_from_slice(&old[1..]);
                    }
                } else {
                    out.extend_from_slice(data);
                }
                if narrow {
                    out.push(delta as u8)
                } else {
                    out.extend_from_slice(&delta.to_le_bytes());
                    out.extend_from_slice(&seq.to_le_bytes());
                }
                out.extend_from_slice(&bytes[20..]);
                return Ok(Self::new(self.live() + 1, out.into(), layout, stride));
            }
        }
        let plain = self.canonical()?;
        let mut out = Vec::with_capacity(plain.data.len() + bytes.len());
        out.extend_from_slice(&plain.data);
        out.extend_from_slice(bytes);
        Ok(Self::new(
            self.live() + 1,
            out.into(),
            layout,
            if stride == bytes.len() { stride } else { 0 },
        ))
    }

    // Both encodings are unambiguous from the physical row count, even
    // when some rows are masked by deletions. No extra page header or tag.
    fn narrow(&self) -> bool {
        self.stride >= 20
            && self.body.data.len() == 8 + self.physical() * (self.stride as usize - 19)
    }
    fn saved(&self) -> usize {
        (self.physical() * self.stride as usize).saturating_sub(self.body.data.len())
    }

    fn live(&self) -> usize {
        self.live as usize
    }

    fn new(live: usize, data: Box<[u8]>, layout: Box<[u8]>, stride: usize) -> Self {
        Self {
            live: u32::try_from(live).expect("page is bounded by the stream count"),
            stride: u32::try_from(stride).unwrap_or(0),
            body: Arc::new(Body { data, layout }),
            removed: None,
        }
    }
    fn len(&self) -> usize {
        self.body.data.len() + self.saved() + self.body.layout.len()
    }
    fn layout_len(&self) -> usize {
        self.body.layout.len() + self.removed.as_ref().map_or(0, |d| d.bytes)
    }
    fn extra(&self) -> usize {
        self.removed.as_ref().map_or(0, |d| {
            size_of::<Removed>()
                + if d.order.spilled() {
                    d.order.capacity()
                } else {
                    0
                }
        })
    }
    fn records(&self) -> Records<'_> {
        let mut data = &self.body.data[..];
        let compact = (self.saved() != 0).then(|| {
            let id_width = if self.narrow() { 1 } else { 4 };
            let (prefix, rest) = data.split_at(8);
            data = rest;
            (
                u64::from_le_bytes(prefix.try_into().unwrap()),
                self.stride as usize - 20 + id_width,
                id_width,
            )
        });
        Records {
            compact,
            pack: Pack {
                count: self.physical(),
                data,
            },
            mask: self.removed.as_ref().map_or(0, |d| d.mask),
            pos: 0,
        }
    }
    // Only validated, equally sized records admit random access. The
    // deletion bitmap refers to physical offsets, even after a seek.
    fn seek(&self, lower: Id) -> io::Result<(Records<'_>, usize)> {
        let mut rows = self.records();
        let stride = rows
            .compact
            .map_or(self.stride as usize, |(_, width, _)| width);
        if stride == 0 || rows.pack.count <= 4 || lower == (0, 0) {
            return Ok((rows, self.live()));
        }
        let mut lo = 0;
        let mut hi = rows.pack.count;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let mut at = &rows.pack.data[mid * stride..];
            let candidate = match rows.compact {
                Some((origin, _, prefix)) => short_id(origin, at, prefix),
                None => read_id(&mut at)?,
            };
            if candidate < lower {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        rows.pos = lo;
        rows.pack.data = &rows.pack.data[lo * stride..];
        rows.pack.count -= lo;
        rows.mask = rows.mask.checked_shr(lo as u32).unwrap_or(0);
        let left = rows.pack.count - rows.mask.count_ones() as usize;
        Ok((rows, left))
    }
    fn position(&self, id: Id) -> io::Result<Option<(usize, usize, usize)>> {
        let (mut rows, left) = self.seek(id)?;
        for _ in 0..left {
            let (got, fields) = rows.next()?;
            if got > id {
                break;
            }
            if got == id {
                return Ok(Some((
                    rows.pos - 1,
                    20 + fields.len(),
                    rows.pack.data.len(),
                )));
            }
        }
        Ok(None)
    }

    fn mark(&mut self, slot: usize, bytes: usize) {
        let removed = self.removed.get_or_insert_with(Default::default);
        removed.mask |= 1 << slot;
        removed.order.push(slot as u8);
        removed.bytes += bytes;
        self.live -= 1;
    }

    fn canonical(&self) -> io::Result<std::borrow::Cow<'_, Body>> {
        if self.saved() != 0 {
            let mut rows = self.records();
            rows.mask = 0;
            let mut data = Vec::with_capacity(self.body.data.len() + self.saved());
            for _ in 0..self.physical() {
                let ((ms, seq), fields) = rows.next()?;
                data.extend_from_slice(&ms.to_le_bytes());
                data.extend_from_slice(&seq.to_le_bytes());
                append(&mut data, fields)?;
            }
            let body = Body {
                data: data.into(),
                layout: self.body.layout.clone(),
            };
            if self.removed.is_none() {
                return Ok(std::borrow::Cow::Owned(body));
            }
            let mut expanded = self.clone();
            expanded.body = Arc::new(body);
            return Ok(std::borrow::Cow::Owned(expanded.canonical()?.into_owned()));
        }
        let Some(del) = &self.removed else {
            return Ok(std::borrow::Cow::Borrowed(&self.body));
        };
        let mut node = nodes::Node::decode(&mut &*self.body.layout)?;
        let mut rows = self.records().pack;
        let mut data = Vec::with_capacity(self.body.data.len() - del.bytes);
        let mut deleted = [&[][..]; 128];
        for (i, slot) in deleted.iter_mut().enumerate().take(rows.count) {
            let start = rows.data;
            record(&mut rows)?;
            let value = &start[..start.len() - rows.data.len()];
            if del.mask & (1 << i) != 0 {
                *slot = value
            } else {
                data.extend(value)
            }
        }
        for &i in &del.order {
            node.remove(deleted[i as usize])?
        }
        let mut layout = Vec::with_capacity(self.layout_len());
        node.write(&mut layout)?;
        Ok(std::borrow::Cow::Owned(Body {
            data: data.into(),
            layout: layout.into(),
        }))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Header {
    meta: StreamMeta,
    count: usize,
    layout: usize,
    len: usize,
    spare: usize,
    extra: usize,
    saved: usize,
}
pub(crate) struct Pages {
    head: Header,
    pages: BTreeMap<Id, Arc<Page>>,
    registry: Arc<[u8]>,
    groups: Arc<[u8]>,
}
// A single touched page needs no directory allocation. Only multi-page
// edits and overlays promote the same ordered view to a tree.
#[derive(Debug, Default, Clone)]
enum Edits {
    #[default]
    Empty,
    One(Id, Option<Arc<Page>>),
    Tree(BTreeMap<Id, Option<Arc<Page>>>),
}
impl Edits {
    fn insert(&mut self, k: Id, v: Option<Arc<Page>>) {
        match self {
            Self::Empty => *self = Self::One(k, v),
            Self::One(old, slot) if *old == k => *slot = v,
            Self::One(old, slot) => {
                *self = Self::Tree(BTreeMap::from([(*old, slot.take()), (k, v)]))
            }
            Self::Tree(t) => {
                t.insert(k, v);
            }
        }
    }
    fn get(&self, k: &Id) -> Option<&Option<Arc<Page>>> {
        match self {
            Self::One(key, slot) if key == k => Some(slot),
            Self::Tree(t) => t.get(k),
            _ => None,
        }
    }
    fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }
    fn range(
        &self,
        r: impl std::ops::RangeBounds<Id>,
    ) -> impl DoubleEndedIterator<Item = (&Id, &Option<Arc<Page>>)> {
        let (one, tree) = match self {
            Self::Empty => (None, None),
            Self::One(k, v) => (r.contains(k).then_some((k, v)), None),
            Self::Tree(t) => (None, Some(t.range(r))),
        };
        one.into_iter().chain(tree.into_iter().flatten())
    }
}
#[derive(Debug)]
pub(crate) struct Patch {
    prior: Header,
    head: Header,
    changed: Edits,
    groups: Option<Arc<[u8]>>,
    registry: Option<Arc<[u8]>>,
    pub(crate) log: Vec<u8>,
}
#[derive(Clone, Copy)]
pub struct StreamView<'a> {
    base: &'a Pages,
    patch: Option<&'a Patch>,
}
type Resolve<'a> = dyn FnMut(StreamView<'_>) -> io::Result<Vec<u8>> + 'a;
pub(super) enum Action<'a> {
    Resolve(&'a mut Resolve<'a>),
    Delete(&'a [Id], &'a mut usize),
}
/// Only the stream evaluator constructs replay bytes. Callers cannot supply a
/// partially valid sequence of edits to an already staged transaction.
pub struct StreamEdit<'a> {
    pub(super) action: Action<'a>,
    pub(super) trim: Option<(StreamTrim, &'a mut usize)>,
}
impl StreamEdit<'_> {
    pub(crate) fn promote(&self, raw: &[u8], compact: bool) -> Option<bool> {
        let (_, pack) = open(Some(raw)).ok()?;
        // Keep short append-only streams packed on the memory path. Durable edits log
        // their logical result independently of the in-memory threshold.
        if compact && pack.count < 96 && raw.len() < 16384 {
            return None;
        }
        if let Action::Delete([id], _) = &self.action {
            // A negative probe must not build a directory for the whole stream.
            let mut r = StreamRecords::seek(pack, (*id, false), (*id, false), Some(1)).ok()?;
            if r.next_raw().transpose().ok()?.is_none() {
                return Some(false);
            }
        }
        Some(true)
    }
}
fn record<'a>(pack: &mut Pack<'a>) -> io::Result<(Id, &'a [u8])> {
    let id = read_id(&mut pack.data)?;
    Ok((id, pack.one()?))
}
// A single mark is resolved while the sequence is exclusively reserved.
// No page is replaced or touched until the normal commit callback succeeds.
pub(crate) struct Mark {
    page: Id,
    id: Id,
    slot: usize,
    bytes: usize,
}

pub(crate) enum DeletePlan {
    General,
    Missing,
    Mark(Mark),
}

impl Mark {
    pub(crate) fn log(&self) -> [u8; 17] {
        let mut log = [0; 17];
        log[1..9].copy_from_slice(&self.id.0.to_le_bytes());
        log[9..].copy_from_slice(&self.id.1.to_le_bytes());
        log
    }
}

impl Pages {
    pub(crate) fn plan(&self, edit: &mut StreamEdit<'_>) -> io::Result<DeletePlan> {
        if edit.trim.is_some() {
            return Ok(DeletePlan::General);
        }
        let Action::Delete([id], removed) = &mut edit.action else {
            return Ok(DeletePlan::General);
        };
        **removed = 0;
        let Some((&key, p)) = self.pages.range(..=*id).next_back() else {
            return Ok(DeletePlan::Missing);
        };
        if p.live() == 1 || p.records().pack.count > 128 {
            return Ok(DeletePlan::General);
        }
        let Some((slot, bytes, _)) = p.position(*id)? else {
            return Ok(DeletePlan::Missing);
        };
        if self.head.layout + bytes > u32::MAX as usize {
            return Err(invalid("stream node directory too large"));
        }
        **removed = 1;
        Ok(DeletePlan::Mark(Mark {
            page: key,
            id: *id,
            slot,
            bytes,
        }))
    }

    pub(crate) fn marked_len(&self) -> usize {
        self.head.len - self.head.spare
    }

    pub(crate) fn publish_mark(&mut self, mark: Mark) {
        let p = Arc::make_mut(self.pages.get_mut(&mark.page).unwrap());
        self.head.extra -= p.extra();
        p.mark(mark.slot, mark.bytes);
        self.head.extra += p.extra();
        self.head.layout += mark.bytes;
        self.head.len = self.marked_len();
        self.head.spare = 0;
        self.head.count -= 1;
        self.head.meta.max_deleted = self.head.meta.max_deleted.max(mark.id);
    }

    pub(crate) fn load(raw: &[u8]) -> io::Result<Self> {
        let (meta, pack) = open(Some(raw))?;
        let (v, groups) = groups::split(Some(raw))?;
        let spare = v.ok_or_else(corrupt)?.len() - HEADER - pack.data.len();
        if v.unwrap()[HEADER + pack.data.len()..]
            .iter()
            .any(|&b| b != 0)
        {
            return Err(corrupt());
        }
        let (base, registry) = nodes::split(pack.data)?;
        let (mut body, mut layout) = nodes::split(base)?;
        let mut head = Header {
            meta,
            count: pack.count,
            layout: layout.len(),
            len: raw.len(),
            spare,
            extra: 0,
            saved: 0,
        };
        let mut pages = BTreeMap::new();
        let mut count = 0;
        let mut last = (0, 0);
        while !layout.is_empty() {
            let start = layout;
            let node = nodes::Node::decode(&mut layout)?;
            if node.first <= last || node.last > meta.last {
                return Err(corrupt());
            }
            let (data, rest) = body.split_at_checked(node.body_bytes).ok_or_else(corrupt)?;
            let mut records = Pack {
                count: node.live,
                data,
            };
            let mut stride = data.len().checked_div(node.live).unwrap_or(0);
            for _ in 0..node.live {
                let (id, fields) = record(&mut records)?;
                if fields.len() + 20 != stride {
                    stride = 0;
                }
                if id <= last || id < node.first || id > node.last {
                    return Err(corrupt());
                }
                last = id;
                for pair in stream_fields(fields)? {
                    pair?;
                }
            }
            if !records.data.is_empty() {
                return Err(corrupt());
            }
            last = node.last;
            count += node.live;
            let page = Page::new(
                node.live,
                data.into(),
                start[..start.len() - layout.len()].into(),
                stride,
            );
            let page = page.seal();
            head.saved += page.saved();
            pages.insert(node.first, Arc::new(page));
            body = rest;
        }
        if !body.is_empty() || count != pack.count || pack.data.len() < 8 {
            return Err(corrupt());
        }
        Ok(Self {
            head,
            pages,
            registry: registry.into(),
            groups: groups.into(),
        })
    }
    pub(crate) fn len(&self) -> usize {
        self.head.len
    }
    pub(crate) fn count(&self) -> usize {
        self.head.count
    }
    pub(crate) fn allocated(&self) -> usize {
        self.head.len - HEADER - self.head.spare - 8 - usize::from(!self.groups.is_empty()) * 4
            + self.head.extra
            - self.head.saved
            + self.pages.len()
                * (size_of::<Body>()
                    + size_of::<Page>()
                    + 4 * size_of::<usize>()
                    + size_of::<(Id, Arc<Page>)>())
    }
    pub(crate) fn write(&self, out: &mut impl io::Write) -> io::Result<()> {
        let h = self.head;
        let mut header = stream_header(h.count, h.meta, 0)?;
        if !self.groups.is_empty() {
            header[1] = groups::TAG;
        }
        header[HEADER - 4..].copy_from_slice(&(h.spare as u32).to_le_bytes());
        out.write_all(&header)?;
        for p in self.pages.values() {
            out.write_all(&p.canonical()?.data)?;
        }
        for p in self.pages.values() {
            out.write_all(&p.canonical()?.layout)?;
        }
        out.write_all(&(h.layout as u32).to_le_bytes())?;
        out.write_all(&self.registry)?;
        out.write_all(&(self.registry.len() as u32).to_le_bytes())?;
        if h.spare != 0 {
            out.write_all(&[0; MAX_SPARE][..h.spare])?;
        }
        if !self.groups.is_empty() {
            out.write_all(&self.groups)?;
            out.write_all(&(self.groups.len() as u32).to_le_bytes())?;
        }
        Ok(())
    }
    pub(crate) fn patch(&self) -> Patch {
        Patch {
            prior: self.head,
            head: self.head,
            changed: Default::default(),
            groups: None,
            registry: None,
            log: Vec::new(),
        }
    }
    pub(crate) fn view<'a>(&'a self, patch: Option<&'a Patch>) -> StreamView<'a> {
        StreamView { base: self, patch }
    }
    pub(crate) fn publish(&mut self, p: &Patch) {
        self.head = p.head;
        if let Some(g) = &p.registry {
            self.registry = g.clone()
        }
        if let Some(g) = &p.groups {
            self.groups = g.clone()
        }
        for (k, v) in p.changed.range(..) {
            if let Some(page) = v {
                if let Some(mut tail) = self.pages.last_entry()
                    && tail.key() == k
                {
                    *tail.get_mut() = page.clone();
                } else {
                    self.pages.insert(*k, page.clone());
                }
            } else {
                self.pages.remove(k);
            }
        }
    }
}
impl<'a> StreamView<'a> {
    pub(crate) fn owned(self) -> Vec<u8> {
        let mut v = Vec::with_capacity(self.base.len());
        self.base.write(&mut v).unwrap();
        v
    }
    pub(super) fn registry(self) -> &'a [u8] {
        self.patch
            .and_then(|p| p.registry.as_deref())
            .unwrap_or(&self.base.registry)
    }
    pub(super) fn groups(self) -> &'a [u8] {
        self.patch
            .and_then(|p| p.groups.as_deref())
            .unwrap_or(&self.base.groups)
    }
    pub(super) fn meta(self) -> StreamMeta {
        self.header().meta
    }
    pub(super) fn after(self, id: Id) -> io::Result<Option<(Id, StreamFieldsRef<'a>)>> {
        let mut cursor = self.find(id, true).or_else(|| self.find(id, false));
        while let Some((k, page)) = cursor {
            let (mut rows, left) = page.seek(id)?;
            for _ in 0..left {
                let (x, value) = rows.next()?;
                if x > id {
                    return Ok(Some((x, stream_fields(value)?)));
                }
            }
            let Some(ix) = (((k.0 as u128) << 64) | k.1 as u128).checked_add(1) else {
                break;
            };
            cursor = self.find(((ix >> 64) as u64, ix as u64), false);
        }
        Ok(None)
    }
    fn header(self) -> Header {
        self.patch.map_or(self.base.head, |p| p.head)
    }
    pub(crate) fn count(self) -> usize {
        self.header().count
    }
    fn get(self, id: Id) -> Option<&'a Page> {
        if let Some(p) = self.patch.and_then(|p| p.changed.get(&id)) {
            p.as_deref()
        } else {
            self.base.pages.get(&id).map(AsRef::as_ref)
        }
    }
    // A directory lookup already owns a borrow of the selected page. Carry
    // it through the cursor instead of looking up the same physical ID again.
    fn find(self, id: Id, rev: bool) -> Option<(Id, &'a Page)> {
        let pages = &self.base.pages;
        let Some(patch) = self.patch.filter(|p| !p.changed.is_empty()) else {
            let (&k, page) = if rev {
                pages.range(..=id).next_back()
            } else {
                pages.range(id..).next()
            }?;
            return Some((k, page));
        };
        let changed = &patch.changed;
        let visible = |(&k, page): (&Id, &'a Arc<Page>)| {
            (changed.get(&k).is_none()).then_some((k, page.as_ref()))
        };
        let staged = |(&k, page): (&Id, &'a Option<Arc<Page>>)| page.as_deref().map(|p| (k, p));
        if rev {
            let a = pages.range(..=id).rev().find_map(visible);
            let b = changed.range(..=id).rev().find_map(staged);
            a.into_iter().chain(b).max_by_key(|x| x.0)
        } else {
            let a = pages.range(id..).find_map(visible);
            let b = changed.range(id..).find_map(staged);
            a.into_iter().chain(b).min_by_key(|x| x.0)
        }
    }
    pub(super) fn range(
        self,
        r: StreamRange,
        count: Option<usize>,
        rev: bool,
        mut f: impl FnMut(&[u8], StreamFieldsRef<'_>) -> io::Result<()>,
    ) -> io::Result<Option<usize>> {
        if count == Some(0) {
            return Ok(None);
        }
        // A closed point interval contains at most one record. It needs
        // neither a reverse buffer nor a walk to an adjacent page on a miss.
        if r.low.0 == r.high.0 {
            if !r.low.1
                && !r.high.1
                && let Some((_, page)) = self.find(r.low.0, true)
            {
                let (mut rows, left) = page.seek(r.low.0)?;
                for _ in 0..left {
                    let (id, fields) = rows.next()?;
                    if id > r.low.0 {
                        break;
                    }
                    if id == r.low.0 {
                        f(id_bytes(id, &mut [0; 41]), stream_fields(fields)?)?;
                        return Ok(Some(1));
                    }
                }
            }
            return Ok(Some(0));
        }
        let mut found = 0;
        let cap = count.unwrap_or(usize::MAX);
        // With no overlay the directory already provides an ordered cursor.
        // Whole forward reads need neither repeated seeks nor per-ID bounds.
        if !rev
            && r.low == ((0, 0), false)
            && r.high == ((u64::MAX, u64::MAX), false)
            && self.patch.is_none_or(|p| p.changed.is_empty())
        {
            for page in self.base.pages.values() {
                let mut rows = page.records();
                let take = page.live().min(cap - found);
                if let Some((base, width, prefix)) = rows.compact
                    && rows.mask == 0
                {
                    for row in rows.pack.data.chunks_exact(width).take(take) {
                        f(
                            id_bytes(short_id(base, row, prefix), &mut [0; 41]),
                            stream_fields(&row[prefix..])?,
                        )?;
                    }
                } else {
                    for _ in 0..take {
                        let (id, fields) = rows.next()?;
                        f(id_bytes(id, &mut [0; 41]), stream_fields(fields)?)?;
                    }
                }
                found += take;
                if found == cap {
                    break;
                }
            }
            return Ok(Some(found));
        }
        let mut cursor = if rev {
            self.find(r.high.0, true)
        } else {
            self.find(r.low.0, true)
                .or_else(|| self.find(r.low.0, false))
        };
        let mut back = smallvec::SmallVec::<[(Id, &[u8]); 32]>::new();
        while let Some((i, page)) = cursor {
            if i > r.high.0 {
                break;
            }
            let (mut pack, left) = page.seek(r.low.0)?;
            back.clear();
            for _ in 0..left {
                let (id, fields) = pack.next()?;
                if id < r.low.0 || id == r.low.0 && r.low.1 {
                    continue;
                }
                if id > r.high.0 || id == r.high.0 && r.high.1 {
                    break;
                }
                if rev {
                    back.push((id, fields));
                } else {
                    f(id_bytes(id, &mut [0; 41]), stream_fields(fields)?)?;
                    found += 1;
                    if found == cap {
                        return Ok(Some(found));
                    }
                }
            }
            for &(id, fields) in back.iter().rev() {
                f(id_bytes(id, &mut [0; 41]), stream_fields(fields)?)?;
                found += 1;
                if found == cap {
                    return Ok(Some(found));
                }
            }
            if rev && i <= r.low.0 {
                break;
            }
            let ix = ((i.0 as u128) << 64) | i.1 as u128;
            let next = if rev {
                ix.checked_sub(1)
            } else {
                ix.checked_add(1)
            };
            cursor = next.and_then(|n| self.find(((n >> 64) as u64, n as u64), rev));
        }
        Ok(Some(found))
    }
}

impl StreamView<'_> {
    pub(super) fn last(self) -> Id {
        self.header().meta.last
    }
}
pub(super) fn registry_log(out: &mut Vec<u8>, state: &idempotency::Registry<'_>) -> io::Result<()> {
    let mut record = Vec::new();
    state.encode(&mut record)?;
    let (raw, _) = record.split_last_chunk::<4>().ok_or_else(corrupt)?;
    out.push(4);
    append(out, raw)
}
pub(super) fn addition(
    next: Id,
    fields: &[(&[u8], &[u8])],
    config: StreamConfig,
) -> io::Result<Vec<u8>> {
    // Tag, node limits, ID, record length and field count, then length-prefixed pairs.
    let capacity = fields
        .iter()
        .try_fold(41usize, |n, (k, v)| {
            n.checked_add(8)?.checked_add(k.len())?.checked_add(v.len())
        })
        .filter(|&n| n - 37 <= u32::MAX as usize)
        .ok_or_else(|| invalid("stream record too large"))?;
    let mut out = Vec::with_capacity(capacity);
    out.push(1);
    out.extend(config.node_max_bytes.to_le_bytes());
    out.extend(config.node_max_entries.to_le_bytes());
    push_id(&mut out, next);
    out.extend([0; 4]);
    out.extend(
        u32::try_from(fields.len())
            .map_err(|_| invalid("stream record too large"))?
            .to_le_bytes(),
    );
    for &(k, v) in fields {
        append(&mut out, k)?;
        append(&mut out, v)?;
    }
    let size = u32::try_from(out.len() - 37).map_err(|_| invalid("stream record too large"))?;
    out[33..37].copy_from_slice(&size.to_le_bytes());
    Ok(out)
}
impl Patch {
    pub(crate) fn len(&self) -> usize {
        self.head.len
    }
    pub(crate) fn check(&self, base: &Pages) -> bool {
        self.prior == base.head
    }
    fn set(&mut self, base: &Pages, k: Id, next: Option<Page>) -> io::Result<()> {
        let prev = if self.changed.is_empty()
            && let Some((last, page)) = base.pages.last_key_value()
            && *last <= k
        {
            (*last == k).then_some(page.as_ref())
        } else {
            base.view(Some(self)).get(k)
        };
        let old = prev.map_or(0, Page::len);
        let layout = prev.map_or(0, Page::layout_len);
        let extra =
            self.head.extra - prev.map_or(0, Page::extra) + next.as_ref().map_or(0, Page::extra);
        let size = self.head.len - self.head.spare - old;
        let len = size
            .checked_add(next.as_ref().map_or(0, Page::len))
            .ok_or_else(corrupt)?;
        let layout = self.head.layout - layout + next.as_ref().map_or(0, Page::layout_len);
        if layout > u32::MAX as usize {
            return Err(invalid("stream node directory too large"));
        }
        self.head.saved =
            self.head.saved - prev.map_or(0, Page::saved) + next.as_ref().map_or(0, Page::saved);
        self.head.extra = extra;
        self.head.len = len;
        self.head.layout = layout;
        self.head.spare = 0;
        self.changed.insert(k, next.map(Arc::new));
        Ok(())
    }
    fn delete(&mut self, base: &Pages, id: Id) -> io::Result<()> {
        // Replay may only contain successful deletions.
        self.try_delete(base, id)?.then_some(()).ok_or_else(corrupt)
    }
    fn try_delete(&mut self, base: &Pages, id: Id) -> io::Result<bool> {
        let v = base.view(Some(self));
        let Some((k, p)) = v.find(id, true) else {
            return Ok(false);
        };
        let Some((slot, bytes, tail)) = p.position(id)? else {
            return Ok(false);
        };
        let next = if p.live() == 1 {
            None
        } else if p.records().pack.count <= 128 {
            let mut page = p.clone();
            page.mark(slot, bytes);
            Some(page)
        } else {
            // User-configured nodes can exceed the default 100 entries.
            let mut node = nodes::Node::decode(&mut &*p.body.layout)?;
            let pos = p.body.data.len() - tail - bytes;
            node.remove(&p.body.data[pos..pos + bytes])?;
            let mut layout = Vec::with_capacity(p.body.layout.len() + bytes);
            node.write(&mut layout)?;
            let mut data = Vec::with_capacity(node.body_bytes);
            data.extend_from_slice(&p.body.data[..pos]);
            data.extend_from_slice(&p.body.data[pos + bytes..]);
            Some(Page::new(
                node.live,
                data.into(),
                layout.into(),
                p.stride as usize,
            ))
        };
        self.set(base, k, next)?;
        self.head.count -= 1;
        self.head.meta.max_deleted = self.head.meta.max_deleted.max(id);
        Ok(true)
    }
    // Resolve approximate trim (including node boundaries, LIMIT and MINID)
    // exactly once. Replay consumes only the count of live records removed.
    fn trim_count(&self, base: &Pages, target: StreamTrim) -> io::Result<usize> {
        let view = base.view(Some(self));
        let mut cursor = (0, 0);
        let mut take = 0;
        while let Some((k, page)) = view.find(cursor, false) {
            let span = nodes::peek_forward(&page.body.layout, 0)?;
            let whole = match target.threshold {
                StreamThreshold::MaxLen(n) => {
                    self.head.count - take >= page.live().saturating_add(n)
                }
                StreamThreshold::MinId(ms, seq) => span.last < (ms, seq),
            };
            if let Some(limit) = target.approximate_limit
                && (!whole || limit != 0 && take + page.live() > limit)
            {
                break;
            }
            if !whole {
                let mut records = page.records();
                for _ in 0..page.live() {
                    let id = records.next()?.0;
                    if match target.threshold {
                        StreamThreshold::MaxLen(n) => self.head.count - take <= n,
                        StreamThreshold::MinId(ms, seq) => id >= (ms, seq),
                    } {
                        return Ok(take);
                    }
                    take += 1;
                }
            } else {
                take += page.live()
            }
            cursor = if let Some(seq) = k.1.checked_add(1) {
                (k.0, seq)
            } else if let Some(ms) = k.0.checked_add(1) {
                (ms, 0)
            } else {
                break;
            };
        }
        Ok(take)
    }
    fn trim_prefix(&mut self, base: &Pages, mut n: usize) -> io::Result<()> {
        if n == 0 || n > self.head.count {
            return Err(corrupt());
        }
        let saved = self.head.meta.max_deleted;
        let mut cursor = (0, 0);
        while n != 0 {
            let view = base.view(Some(self));
            let (key, page) = view.find(cursor, false).ok_or_else(corrupt)?;
            if n >= page.live() {
                let count = page.live();
                cursor = if key.1 == u64::MAX {
                    (key.0.saturating_add(1), 0)
                } else {
                    (key.0, key.1 + 1)
                };
                self.set(base, key, None)?;
                n -= count;
                self.head.count -= count;
            } else {
                let id = page.records().next()?.0;
                self.delete(base, id)?;
                n -= 1;
            }
        }
        self.head.meta.max_deleted = saved;
        Ok(())
    }
    fn add(&mut self, base: &Pages, id: Id, bytes: &[u8], config: StreamConfig) -> io::Result<()> {
        if id <= self.head.meta.last || self.head.count >= u32::MAX as usize {
            return Err(corrupt());
        }
        let fields =
            stream_fields(&bytes[20..])?.collect::<io::Result<smallvec::SmallVec<[_; 4]>>>()?;
        let payload = fields.iter().map(|(k, v)| k.len() + v.len()).sum();
        if payload > 1 << 30 {
            return Err(invalid("ERR Elements are too large to be stored"));
        }
        let v = base.view(Some(self));
        let tail = if self.changed.is_empty() {
            base.pages.last_key_value().map(|(_, p)| p.as_ref())
        } else {
            v.find(self.head.meta.last, true).map(|(_, p)| p)
        };
        let clean = tail
            .filter(|p| p.removed.is_some())
            .map(Page::canonical)
            .transpose()?;
        let dir = clean
            .as_deref()
            .or_else(|| tail.map(|p| p.body.as_ref()))
            .map_or(&[][..], |b| b.layout.as_ref());
        let mut out = Vec::with_capacity(dir.len() + 100);
        nodes::append_node(&mut out, dir, id, &fields, config, payload, bytes.len())?;
        let (_, mut layout) = nodes::split(&out)?;
        let mut previous = None;
        let current = loop {
            let span = nodes::peek_forward(layout, 0)?;
            let (row, rest) = layout.split_at(span.next_pos);
            layout = rest;
            if span.last == id {
                let page = if span.first == id {
                    Page::new(1, bytes.into(), row.into(), bytes.len())
                } else {
                    tail.ok_or_else(corrupt)?.appended(id, bytes, row.into())?
                };
                break (span.first, page);
            }
            let page = tail.ok_or_else(corrupt)?;
            if row != page.body.layout.as_ref() || page.removed.is_some() {
                let data = clean.as_deref().unwrap_or(&page.body).data.clone();
                previous = Some((
                    span.first,
                    Page::new(span.live, data, row.into(), page.stride as usize),
                ));
            }
        };
        let old = self.head;
        if let Some((k, page)) = previous {
            self.set(base, k, Some(page))?;
        }
        self.set(base, current.0, Some(current.1))?;
        // Preserve the byte API's append geometry, without allocating spare
        // bytes in memory until a raw image is explicitly requested.
        let body =
            old.len - HEADER - old.layout - old.spare - base.view(Some(self)).registry().len() - 8;
        if base.view(Some(self)).groups().is_empty() && body >= 4096 {
            self.head.spare = old
                .len
                .checked_sub(self.head.len)
                .unwrap_or_else(|| (body / 16).min(MAX_SPARE));
            self.head.len += self.head.spare;
        }
        self.head.count += 1;
        self.head.meta.last = id;
        self.head.meta.added = self.head.meta.added.saturating_add(1).min(i64::MAX as u64);
        Ok(())
    }
    pub(crate) fn apply(&mut self, base: &Pages, mut input: &[u8]) -> io::Result<()> {
        while let Some((&tag, rest)) = input.split_first() {
            input = rest;
            match tag {
                0 => self.delete(base, read_id(&mut input)?)?,
                4 => {
                    let n = u32::from_le_bytes(take_array(&mut input)?) as usize;
                    let (dir, rest) = input.split_at_checked(n).ok_or_else(corrupt)?;
                    idempotency::Registry::decode(dir)?;
                    let old = base.view(Some(self)).registry().len();
                    self.head.len = self.head.len - self.head.spare - old + n;
                    self.head.spare = 0;
                    self.registry = Some(dir.into());
                    input = rest;
                }
                3 => {
                    let n = u32::from_le_bytes(take_array(&mut input)?) as usize;
                    let (dir, rest) = input.split_at_checked(n).ok_or_else(corrupt)?;
                    groups::open_directory(dir)?;
                    let old = base.view(Some(self)).groups().len();
                    self.head.len =
                        self.head.len - self.head.spare - old - usize::from(old != 0) * 4
                            + n
                            + usize::from(n != 0) * 4;
                    self.head.spare = 0;
                    self.groups = Some(dir.into());
                    input = rest;
                }
                2 => {
                    self.trim_prefix(base, u32::from_le_bytes(take_array(&mut input)?) as usize)?
                }
                1 => {
                    let config = StreamConfig {
                        node_max_bytes: u64::from_le_bytes(take_array(&mut input)?),
                        node_max_entries: u64::from_le_bytes(take_array(&mut input)?),
                        ..Default::default()
                    };
                    config.validate()?;
                    let bytes = input;
                    let mut pack = Pack {
                        count: 1,
                        data: input,
                    };
                    let (id, _) = record(&mut pack)?;
                    input = pack.data;
                    self.add(base, id, &bytes[..bytes.len() - input.len()], config)?;
                }
                _ => return Err(corrupt()),
            }
        }
        Ok(())
    }
    pub(crate) fn edit(&mut self, base: &Pages, edit: &mut StreamEdit<'_>) -> io::Result<bool> {
        let mut bytes = match &mut edit.action {
            Action::Resolve(resolve) => {
                let bytes = resolve(base.view(Some(self)))?;
                self.apply(base, &bytes)?;
                bytes
            }
            Action::Delete(ids, removed) => {
                // Resolve and stage each sorted, unique target in one page walk.
                let mut bytes = Vec::new();
                for &id in ids.iter() {
                    if self.try_delete(base, id)? {
                        bytes.reserve(17);
                        bytes.push(0);
                        push_id(&mut bytes, id);
                    }
                }
                **removed = bytes.len() / 17;
                bytes
            }
        };
        // A duplicate IDMP token updates just its duplicate count. In
        // particular it must not re-execute the original trim policy.
        if bytes.first() != Some(&4)
            && let Some((target, removed)) = edit.trim.as_mut()
        {
            let n = self.trim_count(base, *target)?;
            if n != 0 {
                self.trim_prefix(base, n)?;
                bytes.push(2);
                bytes.extend((n as u32).to_le_bytes());
                **removed = n;
            }
        }
        if bytes.is_empty() {
            return Ok(false);
        }
        if self.log.is_empty() {
            self.log = bytes;
        } else {
            self.log.extend(bytes);
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incremental_ids_roundtrip_and_revert_to_plain_on_overflow() {
        for (ms, seq, width) in [
            (65536u64, 65535u64, 2),
            (65537, 1, 2),
            (130, 65536, 2),
            (130, 0, 3),
        ] {
            let mut records = Vec::new();
            let mut page = None;
            for id in (1..128).map(|x| (x, 0)).chain([(ms, seq)]) {
                let mut row = Vec::new();
                row.extend_from_slice(&id.0.to_le_bytes());
                row.extend_from_slice(&id.1.to_le_bytes());
                append(
                    &mut row,
                    if id == (ms, seq) && width == 3 {
                        b"abc"
                    } else {
                        b"ab"
                    },
                )
                .unwrap();
                records.extend_from_slice(&row);
                let next = match page.take() {
                    None => Page::new(1, row.into(), Box::default(), 22),
                    Some(ref prev) => Page::appended(prev, id, &row, Box::default()).unwrap(),
                };
                assert_eq!(next.canonical().unwrap().data.as_ref(), records);
                page = Some(next)
            }
            assert_eq!(page.unwrap().saved() != 0, ms == 65536);
        }
    }
    #[test]
    fn sealed_id_limits_preserve_exact_bytes_and_seek() {
        for (delta, seq, compact) in [
            (65535u64, 65535u64, true),
            (65536, 1, false),
            (1, 65536, false),
        ] {
            let mut data = Vec::new();
            for i in 0..8u64 {
                let ms = if i == 7 { 100 + delta } else { 100 };
                data.extend_from_slice(&ms.to_le_bytes());
                data.extend_from_slice(&(if i == 7 { seq } else { i }).to_le_bytes());
                append(&mut data, b"kv").unwrap();
            }
            let page = Page::new(8, data.clone().into(), Box::default(), 22).seal();
            assert_eq!(page.saved() != 0, compact);
            assert_eq!(page.canonical().unwrap().data.as_ref(), data);
            assert_eq!(page.position((100 + delta, seq)).unwrap(), Some((7, 22, 0)));
            assert_eq!(page.position((100, 5)).unwrap().unwrap().0, 5);
        }
    }
    #[test]
    fn point_reads_follow_staged_page_visibility_in_both_directions() {
        let db = crate::ByteStore::new(1);
        let api = crate::native::Native::new(&db);
        for i in 1..=320 {
            api.xadd(b"x", format!("{i}-0").as_bytes(), &[(b"k", b"v")])
                .unwrap();
        }
        let base = db.read(b"x", |v| Pages::load(v.unwrap()).unwrap());
        assert!(base.pages.len() > 1);
        assert!(base.head.saved > 0);
        let mut delta = base.patch();
        for i in 1..=150 {
            delta.delete(&base, (i, 0)).unwrap();
        }
        for rev in [false, true] {
            for i in [0, 1, 99, 150, 151, 199, 319, 320, 321] {
                let id = (i, 0);
                for (low, high) in [(false, false), (true, false), (false, true)] {
                    let bounds = StreamRange {
                        low: (id, low),
                        high: (id, high),
                    };
                    let mut seen = 0;
                    let count = base
                        .view(Some(&delta))
                        .range(bounds, Some(1), rev, |got, _| {
                            assert_eq!(got, format!("{i}-0").as_bytes());
                            seen += 1;
                            Ok(())
                        })
                        .unwrap();
                    assert_eq!(count, Some(seen));
                    assert_eq!(seen, usize::from(!low && !high && (151..=320).contains(&i)));
                }
            }
        }
    }
    #[test]
    fn direct_marks_match_staged_replay() {
        let db = crate::ByteStore::new(1);
        let api = crate::native::Native::new(&db);
        for i in 1..=320 {
            api.xadd(b"x", format!("{i}-0").as_bytes(), &[(b"k", b"v")])
                .unwrap();
        }
        let load = || db.read(b"x", |v| Pages::load(v.unwrap()).unwrap());
        let (mut live, mut other) = (load(), load());
        for i in (2..60).step_by(2) {
            let mut n = 0;
            let ids = [(i, 0)];
            let mut req = StreamEdit {
                action: Action::Delete(&ids, &mut n),
                trim: None,
            };
            let DeletePlan::Mark(mark) = live.plan(&mut req).unwrap() else {
                panic!()
            };
            let mut patch = other.patch();
            patch.apply(&other, &mark.log()).unwrap();
            other.publish(&patch);
            live.publish_mark(mark);
            assert!(matches!(live.plan(&mut req).unwrap(), DeletePlan::Missing));
            assert_eq!(n, 0);
            let mut a = Vec::new();
            live.write(&mut a).unwrap();
            let mut b = Vec::new();
            other.write(&mut b).unwrap();
            assert_eq!(a, b);
            assert_eq!(live.len(), a.len());
        }
    }
    #[test]
    fn only_live_deletes_enter_redo_and_replay_is_strict() {
        let db = crate::ByteStore::new(1);
        let api = crate::native::Native::new(&db);
        for id in [(1, 0), (3, 1), (u64::MAX, u64::MAX)] {
            let name = format!("{}-{}", id.0, id.1);
            assert_eq!(
                api.xadd(b"x", name.as_bytes(), &[(b"k", b"v")]).unwrap(),
                name.as_bytes()
            );
        }
        let base = db.read(b"x", |v| Pages::load(v.unwrap()).unwrap());
        let mut edit = base.patch();
        let mut count = 0;
        edit.edit(
            &base,
            &mut StreamEdit {
                action: Action::Delete(&[(0, 1), (1, 0), (2, 0), (3, 1), (3, 2)], &mut count),
                trim: None,
            },
        )
        .unwrap();
        assert_eq!(count, 2);
        let mut replay = base.patch();
        replay.apply(&base, &edit.log).unwrap();
        assert_eq!(base.view(Some(&replay)).count(), 1);
        assert!(replay.apply(&base, &edit.log).is_err());
        assert_eq!(api.xdel(b"x", &[b"3-1", b"2-0", b"3-1"]).unwrap(), 1);
    }
}
