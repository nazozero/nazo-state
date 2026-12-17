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
#[derive(Debug)]
struct Page {
    live: usize,
    body: Arc<Body>,
    removed: Option<Box<Removed>>,
}
struct Records<'a> {
    pack: Pack<'a>,
    mask: u128,
    pos: usize,
}
impl<'a> Records<'a> {
    fn next(&mut self) -> io::Result<(Id, &'a [u8])> {
        loop {
            let row = record(&mut self.pack)?;
            self.pos += 1;
            let skip = self.mask & 1 != 0;
            self.mask >>= 1;
            if !skip {
                return Ok(row);
            }
        }
    }
}
impl Page {
    fn new(live: usize, data: Box<[u8]>, layout: Box<[u8]>) -> Self {
        Self {
            live,
            body: Arc::new(Body { data, layout }),
            removed: None,
        }
    }
    fn len(&self) -> usize {
        self.body.data.len() + self.body.layout.len()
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
        Records {
            pack: Pack {
                count: self.live + self.removed.as_ref().map_or(0, |d| d.order.len()),
                data: &self.body.data,
            },
            mask: self.removed.as_ref().map_or(0, |d| d.mask),
            pos: 0,
        }
    }
    fn canonical(&self) -> io::Result<std::borrow::Cow<'_, Body>> {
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
}
pub(crate) struct Pages {
    head: Header,
    pages: BTreeMap<Id, Arc<Page>>,
    registry: Arc<[u8]>,
    groups: Arc<[u8]>,
}
#[derive(Debug)]
pub(crate) struct Patch {
    prior: Header,
    head: Header,
    changed: BTreeMap<Id, Option<Arc<Page>>>,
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
/// Only the stream evaluator constructs replay bytes. Callers cannot supply a
/// partially valid sequence of edits to an already staged transaction.
pub struct StreamEdit<'a> {
    pub(super) targets: &'a [Id],
    pub(super) trim: Option<(StreamTrim, &'a mut usize)>,
    pub(super) resolve: &'a mut Resolve<'a>,
}
impl StreamEdit<'_> {
    pub(crate) fn promote(&self, raw: &[u8], compact: bool) -> Option<bool> {
        let (_, pack) = open(Some(raw)).ok()?;
        // Keep short append-only streams packed on the memory path. Durable edits log
        // their logical result independently of the in-memory threshold.
        if compact && pack.count < 512 && raw.len() < 16384 {
            return None;
        }
        if let [id] = self.targets {
            // A negative probe must not build a directory for the whole stream.
            let mut r = StreamRecords::seek(pack, (*id, false), (*id, false), Some(1)).ok()?;
            if r.next().transpose().ok()?.is_none() {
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
impl Pages {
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
        let head = Header {
            meta,
            count: pack.count,
            layout: layout.len(),
            len: raw.len(),
            spare,
            extra: 0,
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
            for _ in 0..node.live {
                let (id, fields) = record(&mut records)?;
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
            pages.insert(
                node.first,
                Arc::new(Page::new(
                    node.live,
                    data.into(),
                    start[..start.len() - layout.len()].into(),
                )),
            );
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
        for (k, v) in &p.changed {
            if let Some(page) = v {
                self.pages.insert(*k, page.clone());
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
        while let Some(k) = cursor {
            let page = self.get(k).ok_or_else(corrupt)?;
            let mut rows = page.records();
            for _ in 0..page.live {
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
    fn find(self, id: Id, rev: bool) -> Option<Id> {
        let p = self.patch;
        let ok = |k: &Id| !p.is_some_and(|p| p.changed.contains_key(k));
        if rev {
            let a = self
                .base
                .pages
                .range(..=id)
                .rev()
                .find(|(k, _)| ok(k))
                .map(|(k, _)| *k);
            let b = p.and_then(|p| {
                p.changed
                    .range(..=id)
                    .rev()
                    .find(|(_, v)| v.is_some())
                    .map(|(k, _)| *k)
            });
            a.max(b)
        } else {
            let a = self
                .base
                .pages
                .range(id..)
                .find(|(k, _)| ok(k))
                .map(|(k, _)| *k);
            let b = p.and_then(|p| {
                p.changed
                    .range(id..)
                    .find(|(_, v)| v.is_some())
                    .map(|(k, _)| *k)
            });
            a.into_iter().chain(b).min()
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
        let mut found = 0;
        let cap = count.unwrap_or(usize::MAX);
        let mut cursor = if rev {
            self.find(r.high.0, true)
        } else {
            self.find(r.low.0, true)
                .or_else(|| self.find(r.low.0, false))
        };
        let mut back = smallvec::SmallVec::<[(Id, &[u8]); 32]>::new();
        while let Some(i) = cursor {
            if i > r.high.0 {
                break;
            }
            let page = self.get(i).unwrap();
            let mut pack = page.records();
            back.clear();
            for _ in 0..page.live {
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
                    f(&display(id), stream_fields(fields)?)?;
                    found += 1;
                    if found == cap {
                        return Ok(Some(found));
                    }
                }
            }
            for &(id, fields) in back.iter().rev() {
                f(&display(id), stream_fields(fields)?)?;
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
    pub(super) fn deletions(self, targets: &[Id]) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        for &id in targets {
            let Some(k) = self.find(id, true) else {
                continue;
            };
            let page = self.get(k).unwrap();
            let mut p = page.records();
            for _ in 0..page.live {
                let (x, _) = p.next()?;
                if x == id {
                    out.push(0);
                    push_id(&mut out, id);
                }
                if x >= id {
                    break;
                }
            }
        }
        Ok(out)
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
    let mut out = vec![1];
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
        let prev = base.view(Some(self)).get(k);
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
        self.head.extra = extra;
        self.head.len = len;
        self.head.layout = layout;
        self.head.spare = 0;
        self.changed.insert(k, next.map(Arc::new));
        Ok(())
    }
    fn delete(&mut self, base: &Pages, id: Id) -> io::Result<()> {
        let v = base.view(Some(self));
        let k = v.find(id, true).ok_or_else(corrupt)?;
        let p = v.get(k).unwrap();
        let mut rows = p.records();
        for _ in 0..p.live {
            let (got, fields) = rows.next()?;
            if got != id {
                continue;
            }
            let next = if p.live == 1 {
                None
            } else {
                let end = rows.pack.data;
                if p.records().pack.count <= 128 {
                    let mut removed = p.removed.clone().unwrap_or_default();
                    let pos = rows.pos - 1;
                    removed.mask |= 1 << pos;
                    removed.order.push(pos as u8);
                    removed.bytes += 20 + fields.len();
                    Some(Page {
                        body: p.body.clone(),
                        removed: Some(removed),
                        live: p.live - 1,
                    })
                } else {
                    // User-configured nodes can exceed the default 100 entries.
                    let mut node = nodes::Node::decode(&mut &*p.body.layout)?;
                    let pos = p.body.data.len() - end.len() - 20 - fields.len();
                    node.remove(&p.body.data[pos..pos + 20 + fields.len()])?;
                    let mut layout = Vec::with_capacity(p.body.layout.len() + 20 + fields.len());
                    node.write(&mut layout)?;
                    let mut data = Vec::with_capacity(node.body_bytes);
                    data.extend_from_slice(&p.body.data[..pos]);
                    data.extend_from_slice(end);
                    Some(Page::new(node.live, data.into(), layout.into()))
                }
            };
            self.set(base, k, next)?;
            self.head.count -= 1;
            self.head.meta.max_deleted = self.head.meta.max_deleted.max(id);
            return Ok(());
        }
        Err(corrupt())
    }
    // Resolve approximate trim (including node boundaries, LIMIT and MINID)
    // exactly once. Replay consumes only the count of live records removed.
    fn trim_count(&self, base: &Pages, target: StreamTrim) -> io::Result<usize> {
        let view = base.view(Some(self));
        let mut cursor = (0, 0);
        let mut take = 0;
        while let Some(k) = view.find(cursor, false) {
            let page = view.get(k).ok_or_else(corrupt)?;
            let span = nodes::peek_forward(&page.body.layout, 0)?;
            let whole = match target.threshold {
                StreamThreshold::MaxLen(n) => self.head.count - take >= page.live.saturating_add(n),
                StreamThreshold::MinId(ms, seq) => span.last < (ms, seq),
            };
            if let Some(limit) = target.approximate_limit
                && (!whole || limit != 0 && take + page.live > limit)
            {
                break;
            }
            if !whole {
                let mut records = page.records();
                for _ in 0..page.live {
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
                take += page.live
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
            let key = view.find(cursor, false).ok_or_else(corrupt)?;
            let page = view.get(key).ok_or_else(corrupt)?;
            if n >= page.live {
                let count = page.live;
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
        let tail = v.find(self.head.meta.last, true).and_then(|k| v.get(k));
        let tail = tail.map(Page::canonical).transpose()?;
        let tail = tail.as_deref();
        let dir = tail.map_or(&[][..], |p| p.layout.as_ref());
        let mut out = Vec::with_capacity(dir.len() + 100);
        nodes::append_node(&mut out, dir, id, &fields, config, payload, bytes.len())?;
        let (_, mut layout) = nodes::split(&out)?;
        let mut previous = None;
        let current = loop {
            let span = nodes::peek_forward(layout, 0)?;
            let (row, rest) = layout.split_at(span.next_pos);
            layout = rest;
            if span.last == id {
                let mut data = Vec::with_capacity(span.body_bytes);
                if span.first != id {
                    data.extend_from_slice(&tail.ok_or_else(corrupt)?.data);
                }
                data.extend_from_slice(bytes);
                break (span.first, Page::new(span.live, data.into(), row.into()));
            }
            if row != dir {
                previous = Some((
                    span.first,
                    Page::new(
                        span.live,
                        tail.ok_or_else(corrupt)?.data.clone(),
                        row.into(),
                    ),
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
        let mut bytes = (edit.resolve)(base.view(Some(self)))?;
        self.apply(base, &bytes)?;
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
