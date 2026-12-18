//! Optional consumer-group directory. The journal commits the stream and its
//! groups as one value. Ordinary stream operations do not decode this trailer.
use super::*;

pub(in crate::native) const TAG: u8 = b'Y';

pub(super) type Groups = std::collections::BTreeMap<Vec<u8>, Group>;
pub(super) type Queue = std::collections::BTreeMap<Id, Pending>;

#[derive(Default)]
pub(super) struct Group {
    pub(super) last: Id,
    pub(super) entries_read: Option<u64>,
    pub(super) consumers: std::collections::BTreeMap<Vec<u8>, Consumer>,
    pub(super) pending: Queue,
    pub(super) next_order: u64,
}

#[derive(Clone, Copy)]
pub(super) struct Consumer {
    pub(super) seen: u64,
    pub(super) active: Option<u64>,
}

pub(super) struct Pending {
    pub(super) consumer: Option<Vec<u8>>,
    pub(super) order: u64,
    pub(super) deliveries: u64,
    pub(super) at_ms: u64,
}

pub struct StreamDelivery<'a> {
    pub group: &'a [u8],
    pub consumer: &'a [u8],
    pub after: &'a [u8],
    pub count: usize,
    pub no_ack: bool,
}

fn argument(raw: &[u8]) -> String {
    let bytes = raw.split(|&b| b == 0).next().unwrap_or_default();
    String::from_utf8_lossy(bytes).replace(['\r', '\n'], " ")
}
pub(super) fn missing(key: &[u8], group: &[u8], action: &str) -> io::Error {
    let key = argument(key);
    let group = argument(group);
    let reason = if action == "XGROUP" {
        format!("NOGROUP No such consumer group '{group}' for key name '{key}'")
    } else {
        let suffix = if action == "XREADGROUP" {
            " in XREADGROUP with GROUP option"
        } else {
            ""
        };
        format!("NOGROUP No such key '{key}' or consumer group '{group}'{suffix}")
    };
    io::Error::new(io::ErrorKind::InvalidInput, reason)
}
fn group_key() -> io::Error {
    invalid(
        "ERR The XGROUP subcommand requires the key to exist. Note that for CREATE you may want to use the MKSTREAM option to create an empty stream automatically.",
    )
}
pub(super) fn split(value: Option<&[u8]>) -> io::Result<(Option<&[u8]>, &[u8])> {
    let Some(bytes) = value else {
        return Ok((None, &[]));
    };
    if !bytes.starts_with(&[super::super::ESC, TAG]) {
        return Ok((Some(bytes), &[]));
    }
    let (value, size) = bytes.split_last_chunk::<4>().ok_or_else(corrupt)?;
    let n = u32::from_le_bytes(*size) as usize;
    if n == 0 || value.len() < super::HEADER + n {
        return Err(corrupt());
    }
    let (base, groups) = value.split_at(value.len() - n);
    Ok((Some(base), groups))
}

pub(super) fn suffix(out: &mut Vec<u8>, groups: &[u8]) {
    if groups.is_empty() {
        return;
    }
    out[1] = TAG;
    out.extend_from_slice(groups);
    out.extend((groups.len() as u32).to_le_bytes());
}

pub(super) fn decode_count(data: &mut &[u8]) -> io::Result<usize> {
    Ok(u32::from_le_bytes(take_array(data)?) as usize)
}
fn name(data: &mut &[u8]) -> io::Result<Vec<u8>> {
    let len = decode_count(data)?;
    let (head, tail) = data.split_at_checked(len).ok_or_else(corrupt)?;
    *data = tail;
    Ok(head.to_vec())
}
fn decode_optional(data: &mut &[u8]) -> io::Result<Option<u64>> {
    let n = u64::from_le_bytes(take_array(data)?);
    Ok((n != u64::MAX).then_some(n))
}

pub(super) fn open_directory(mut data: &[u8]) -> io::Result<Groups> {
    let mut groups = Groups::new();
    if data.is_empty() {
        return Ok(groups);
    }
    let n = decode_count(&mut data)?;
    if n == 0 {
        return Err(corrupt());
    }
    for _ in 0..n {
        let group = name(&mut data)?;
        let last = read_id(&mut data)?;
        let entries_read = decode_optional(&mut data)?;
        let mut consumers = std::collections::BTreeMap::new();
        for _ in 0..decode_count(&mut data)? {
            let name = name(&mut data)?;
            let seen = u64::from_le_bytes(take_array(&mut data)?);
            let active = decode_optional(&mut data)?;
            if consumers.insert(name, Consumer { seen, active }).is_some() {
                return Err(corrupt());
            }
        }
        let mut pending = Queue::new();
        let mut next_order = 0;
        for _ in 0..decode_count(&mut data)? {
            let id = read_id(&mut data)?;
            let consumer = if data.starts_with(&u32::MAX.to_le_bytes()) {
                data = &data[4..];
                None
            } else {
                Some(name(&mut data)?)
            };
            let order = u64::from_le_bytes(take_array(&mut data)?);
            next_order = next_order.max(order.checked_add(1).ok_or_else(corrupt)?);
            let at_ms = u64::from_le_bytes(take_array(&mut data)?);
            let deliveries = u64::from_le_bytes(take_array(&mut data)?);
            if consumer
                .as_ref()
                .is_some_and(|name| !consumers.contains_key(name))
                || (consumer.is_none() && at_ms != 0)
                || pending
                    .insert(
                        id,
                        Pending {
                            consumer,
                            order,
                            at_ms,
                            deliveries,
                        },
                    )
                    .is_some()
            {
                return Err(corrupt());
            }
        }
        if groups
            .insert(
                group,
                Group {
                    last,
                    entries_read,
                    consumers,
                    pending,
                    next_order,
                },
            )
            .is_some()
        {
            return Err(corrupt());
        }
    }
    if !data.is_empty() {
        return Err(corrupt());
    }
    Ok(groups)
}

pub(super) fn estimate_entries_with_first(
    meta: StreamMeta,
    len: usize,
    first: Id,
    id: Id,
) -> Option<u64> {
    if meta.added == 0 {
        return Some(0);
    }
    if (len == 0 && id <= meta.last) || id == meta.last {
        return Some(meta.added);
    }
    if id > meta.last || len == 0 || (id != (0, 0) && id < meta.max_deleted) {
        return None;
    }
    (meta.max_deleted < first && id <= first)
        .then(|| meta.added - len as u64 + u64::from(id == first))
}

pub(super) fn encode_directory(groups: &Groups) -> io::Result<Vec<u8>> {
    let mut dir = Vec::new();
    if !groups.is_empty() {
        dir.extend((groups.len() as u32).to_le_bytes());
        for (group, state) in groups {
            append(&mut dir, group)?;
            push_id(&mut dir, state.last);
            dir.extend(state.entries_read.unwrap_or(u64::MAX).to_le_bytes());
            dir.extend((state.consumers.len() as u32).to_le_bytes());
            for (name, consumer) in &state.consumers {
                append(&mut dir, name)?;
                dir.extend(consumer.seen.to_le_bytes());
                dir.extend(consumer.active.unwrap_or(u64::MAX).to_le_bytes());
            }
            dir.extend((state.pending.len() as u32).to_le_bytes());
            for (id, pending) in &state.pending {
                push_id(&mut dir, *id);
                if let Some(owner) = &pending.consumer {
                    append(&mut dir, owner)?;
                } else {
                    dir.extend(u32::MAX.to_le_bytes());
                }
                dir.extend(pending.order.to_le_bytes());
                dir.extend(pending.at_ms.to_le_bytes());
                dir.extend(pending.deliveries.to_le_bytes());
            }
        }
    }
    Ok(dir)
}

fn encode(last: StreamMeta, records: Pack<'_>, groups: &Groups) -> io::Result<Vec<u8>> {
    let dir = encode_directory(groups)?;
    let mut out = stream_header(records.count, last, records.data.len() + dir.len() + 4)?;
    out.extend_from_slice(records.data);
    suffix(&mut out, &dir);
    Ok(out)
}

fn admit(state: &mut Group, name: &[u8], now: u64) -> bool {
    if state.consumers.contains_key(name) {
        return false;
    }
    state.consumers.insert(
        name.to_vec(),
        Consumer {
            seen: now,
            active: None,
        },
    );
    true
}

fn record_activity(g: &mut Group, consumer: &[u8], now: u64, delivered: bool) -> bool {
    let c = g.consumers.get_mut(consumer).expect("admitted consumer");
    let changed = c.seen != now || delivered && c.active != Some(now);
    c.seen = now;
    if delivered {
        c.active = Some(now);
    }
    changed
}

pub struct PendingSummary {
    pub count: usize,
    pub first: Option<Vec<u8>>,
    pub last: Option<Vec<u8>>,
    pub consumers: Vec<(Vec<u8>, usize)>,
}

pub struct PendingEntry {
    pub id: Vec<u8>,
    pub consumer: Vec<u8>,
    pub idle_ms: i64,
    pub deliveries: u64,
}

pub struct PendingRange<'a> {
    pub start: &'a [u8],
    pub end: &'a [u8],
    pub count: usize,
    pub consumer: Option<&'a [u8]>,
    pub min_idle_ms: u64,
}

#[derive(Clone, Copy, Default)]
pub enum StreamDeletePolicy {
    #[default]
    KeepReferences,
    DeleteReferences,
    Acked,
}

#[derive(Clone, Copy)]
pub enum StreamNackMode {
    Silent,
    Fail,
    Fatal,
}

pub struct StreamClaim<'a> {
    pub group: &'a [u8],
    pub consumer: &'a [u8],
    pub min_idle_ms: u64,
    pub ids: &'a [&'a [u8]],
    pub options: StreamClaimOptions<'a>,
}

#[derive(Default)]
pub struct StreamClaimOptions<'a> {
    pub just_id: bool,
    pub force: bool,
    pub time: Option<StreamClaimTime>,
    pub retry_count: Option<i64>,
    pub last_id: Option<&'a [u8]>,
}

pub enum StreamClaimTime {
    Idle(i64),
    UnixMillis(i64),
}

impl StreamClaimTime {
    fn delivery_at(&self, now: u64) -> u64 {
        let at = match self {
            Self::Idle(ms) => i128::from(now) - i128::from(*ms),
            Self::UnixMillis(ms) => i128::from(*ms),
        };
        u64::try_from(at)
            .ok()
            .filter(|at| *at <= now)
            .unwrap_or(now)
    }
}

pub struct StreamAutoClaim<'a> {
    pub group: &'a [u8],
    pub consumer: &'a [u8],
    pub min_idle_ms: u64,
    pub start: &'a [u8],
    pub count: usize,
    pub just_id: bool,
}

pub struct StreamClaimPage<'a> {
    pub next: Vec<u8>,
    pub entries: Vec<(Vec<u8>, StreamFieldsRef<'a>)>,
    pub deleted: Vec<Vec<u8>>,
}

impl Pending {
    fn claim(&mut self, consumer: &[u8], now: u64, just_id: bool, order: u64) {
        self.order = order;
        self.at_ms = now;
        if self.consumer.as_deref() != Some(consumer) {
            self.consumer = Some(consumer.to_vec());
        }
        if !just_id {
            self.deliveries = self.deliveries.saturating_add(1).min(i64::MAX as u64);
        }
    }
}

#[derive(Clone, Copy)]
enum Records<'a> {
    Compact(Pack<'a>),
    Pages(pages::StreamView<'a>),
}
impl<'a> Records<'a> {
    fn count(self) -> usize {
        match self {
            Self::Compact(p) => p.count,
            Self::Pages(p) => p.count(),
        }
    }
    fn first(self) -> io::Result<Id> {
        match self {
            Self::Compact(p) => first_id(p),
            Self::Pages(p) => Ok(p.after((0, 0))?.map_or((0, 0), |x| x.0)),
        }
    }
    fn fields(&mut self, id: Id) -> io::Result<Option<StreamFieldsRef<'a>>> {
        match self {
            Self::Compact(p) => fields_at(p, id),
            Self::Pages(p) => {
                let Some(prev) = (((id.0 as u128) << 64) | id.1 as u128).checked_sub(1) else {
                    return Ok(None);
                };
                Ok(p.after(((prev >> 64) as u64, prev as u64))?
                    .filter(|x| x.0 == id)
                    .map(|x| x.1))
            }
        }
    }
    fn after(&mut self, id: Id) -> io::Result<Option<(Id, StreamFieldsRef<'a>)>> {
        match self {
            Self::Compact(p) => {
                while p.count != 0 {
                    let item = next_fields(p)?;
                    if item.0 > id {
                        return Ok(Some(item));
                    }
                }
                Ok(None)
            }
            Self::Pages(p) => p.after(id),
        }
    }
}
impl<B: NativeBackend> Native<B> {
    fn read_groups<R>(
        &self,
        key: &[u8],
        mut read: impl FnMut(Groups) -> io::Result<R>,
    ) -> io::Result<R> {
        self.0.native_set_read(key, |row| {
            let dir = match row {
                super::super::SetView::Bytes(raw) => {
                    open(raw)?;
                    split(raw)?.1
                }
                super::super::SetView::Stream(s) => s.groups(),
                _ => return Err(super::super::wrong_type()),
            };
            read(open_directory(dir)?)
        })
    }
    // The same consumer state machine handles retained pages and compact
    // streams. A directory change never rewrites the stream record prefix.
    fn change_groups<R>(
        &self,
        key: &[u8],
        create: Option<bool>,
        run: impl FnOnce(StreamMeta, Records<'_>, &mut Groups) -> io::Result<(bool, R)>,
    ) -> io::Result<R> {
        let mut run = Some(run);
        let mut result = None;
        if let Some(store) = self.0.native_set_store()
            && let Some(done) = store.edit_stream(
                key,
                &mut pages::StreamEdit {
                    trim: None,
                    action: pages::Action::Resolve(&mut |view| {
                        let mut all = open_directory(view.groups())?;
                        let (changed, r) = run.take().ok_or_else(corrupt)?(
                            view.meta(),
                            Records::Pages(view),
                            &mut all,
                        )?;
                        result = Some(r);
                        let mut log = Vec::new();
                        if changed {
                            log.push(3);
                            append(&mut log, &encode_directory(&all)?)?
                        }
                        Ok(log)
                    }),
                },
            )
        {
            done?;
            return result.ok_or_else(corrupt);
        }
        self.edit(key, |v| {
            if v.is_none() && create == Some(false) {
                return Err(group_key());
            }
            let initial = (v.is_none() && create == Some(true))
                .then(|| empty_stream(self.0.native_stream_config()))
                .transpose()?;
            let (meta, records) = open(v.or(initial.as_deref()))?;
            let mut all = open_directory(split(v)?.1)?;
            let (changed, r) = run.ok_or_else(corrupt)?(meta, Records::Compact(records), &mut all)?;
            Ok((
                if changed {
                    Change::set(encode(meta, records, &all)?)
                } else {
                    Change::Keep
                },
                r,
            ))
        })
    }

    pub fn xgroup_create(
        &self,
        key: &[u8],
        group: &[u8],
        start: &[u8],
        mkstream: bool,
    ) -> io::Result<()> {
        self.xgroup_create_with_entries(key, group, start, mkstream, None)
    }

    pub fn xgroup_create_with_entries(
        &self,
        key: &[u8],
        group: &[u8],
        start: &[u8],
        mkstream: bool,
        entries_read: Option<u64>,
    ) -> io::Result<()> {
        self.change_groups(key, Some(mkstream), |last, _, groups| {
            if groups.contains_key(group) {
                return Err(invalid("BUSYGROUP Consumer Group name already exists"));
            }
            let at = if start == b"$" {
                last.last
            } else {
                parse(start, 0)?
            };
            groups.insert(
                group.to_vec(),
                Group {
                    last: at,
                    entries_read: entries_read.map(|count| count.min(last.added)),
                    ..Default::default()
                },
            );
            Ok((true, ()))
        })
    }

    /// Move the delivery watermark without touching the pending-entry list.
    pub fn xgroup_setid(
        &self,
        key: &[u8],
        group: &[u8],
        id: &[u8],
        entries_read: Option<u64>,
    ) -> io::Result<()> {
        self.change_groups(key, Some(false), |meta, _, groups| {
            let state = groups
                .get_mut(group)
                .ok_or_else(|| missing(key, group, "XGROUP"))?;
            state.last = if id == b"$" { meta.last } else { parse(id, 0)? };
            state.entries_read = entries_read.map(|count| count.min(meta.added));
            Ok((true, ()))
        })
    }

    pub fn xgroup_destroy(&self, key: &[u8], group: &[u8]) -> io::Result<bool> {
        self.change_groups(key, Some(false), |_, _, groups| {
            if groups.remove(group).is_none() {
                return Ok((false, false));
            }
            Ok((true, true))
        })
    }

    pub fn xgroup_consumer(
        &self,
        key: &[u8],
        group: &[u8],
        consumer: &[u8],
        remove: bool,
    ) -> io::Result<usize> {
        self.change_groups(key, Some(false), |_, _, groups| {
            let g = groups
                .get_mut(group)
                .ok_or_else(|| missing(key, group, "XGROUP"))?;
            let result = if remove {
                if g.consumers.remove(consumer).is_none() {
                    return Ok((false, 0));
                }
                let before = g.pending.len();
                g.pending
                    .retain(|_, p| p.consumer.as_deref() != Some(consumer));
                before - g.pending.len()
            } else {
                if !admit(g, consumer, self.0.native_time_millis()) {
                    return Ok((false, 0));
                }
                1
            };
            Ok((true, result))
        })
    }

    pub fn xack(&self, key: &[u8], group: &[u8], ids: &[&[u8]]) -> io::Result<usize> {
        let ids = ids
            .iter()
            .map(|id| parse(id, 0))
            .collect::<io::Result<Vec<_>>>()?;
        self.change_groups(key, None, |_, _, groups| {
            let Some(g) = groups.get_mut(group) else {
                return Ok((false, 0));
            };
            let n = ids
                .into_iter()
                .filter(|id| g.pending.remove(id).is_some())
                .count();
            if n == 0 {
                return Ok((false, 0));
            }
            Ok((true, n))
        })
    }

    pub fn xnack(
        &self,
        key: &[u8],
        group: &[u8],
        mode: StreamNackMode,
        ids: &[&[u8]],
        retry_count: Option<u64>,
        force: bool,
    ) -> io::Result<usize> {
        self.change_groups(key, None, |_, records, groups| {
            let g = groups
                .get_mut(group)
                .ok_or_else(|| missing(key, group, ""))?;
            let ids = ids
                .iter()
                .map(|id| parse(id, 0))
                .collect::<io::Result<Vec<_>>>()?;
            let mut existing = BTreeSet::new();
            if force {
                let wanted: BTreeSet<_> = ids
                    .iter()
                    .copied()
                    .filter(|id| !g.pending.contains_key(id))
                    .collect();
                let mut raw = records;
                for id in wanted {
                    if raw.fields(id)?.is_some() {
                        existing.insert(id);
                    }
                }
            }
            let mut changed = 0;
            for id in ids {
                let p = match g.pending.entry(id) {
                    std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::btree_map::Entry::Vacant(e) if existing.contains(&id) => e
                        .insert(Pending {
                            consumer: None,
                            deliveries: 0,
                            at_ms: 0,
                            order: 0,
                        }),
                    _ => continue,
                };
                p.consumer = None;
                p.order = g.next_order;
                g.next_order += 1;
                p.at_ms = 0;
                p.deliveries = retry_count.unwrap_or_else(|| match mode {
                    StreamNackMode::Silent => p.deliveries.saturating_sub(1),
                    StreamNackMode::Fail => p.deliveries,
                    StreamNackMode::Fatal => i64::MAX as u64,
                });
                changed += 1;
            }
            Ok((changed != 0, changed))
        })
    }

    /// ACK a group's pending entries, then apply the requested reference
    /// policy and delete eligible bodies in the same native update.
    pub fn xackdel(
        &self,
        key: &[u8],
        group: &[u8],
        ids: &[&[u8]],
        policy: StreamDeletePolicy,
    ) -> io::Result<Vec<i8>> {
        self.delete_entries(key, Some(group), ids, policy)
    }

    pub fn xdelex(
        &self,
        key: &[u8],
        ids: &[&[u8]],
        policy: StreamDeletePolicy,
    ) -> io::Result<Vec<i8>> {
        self.delete_entries(key, None, ids, policy)
    }

    fn delete_entries(
        &self,
        key: &[u8],
        group: Option<&[u8]>,
        ids: &[&[u8]],
        policy: StreamDeletePolicy,
    ) -> io::Result<Vec<i8>> {
        use std::collections::BTreeMap;

        if ids.is_empty() {
            return Err(invalid("ERR numids must be a positive integer"));
        }
        self.edit(key, |v| {
            let (meta, records) = open(v)?;
            let mut groups = open_directory(split(v)?.1)?;
            let mut result = vec![-1; ids.len()];
            if v.is_none() || group.is_some_and(|g| !groups.contains_key(g)) {
                return Ok((Change::Keep, result));
            }
            // Validate the whole request before changing any group metadata.
            let ids = ids
                .iter()
                .map(|id| parse(id, 0))
                .collect::<io::Result<Vec<_>>>()?;
            let mut changed = false;
            let mut deletion = BTreeMap::new();
            for (position, id) in ids.into_iter().enumerate() {
                if let Some(group) = group {
                    if groups
                        .get_mut(group)
                        .expect("checked group")
                        .pending
                        .remove(&id)
                        .is_none()
                    {
                        continue;
                    }
                    changed = true;
                }
                match policy {
                    StreamDeletePolicy::Acked
                        if groups
                            .values()
                            .any(|g| g.last < id || g.pending.contains_key(&id)) =>
                    {
                        result[position] = 2;
                        continue;
                    }
                    StreamDeletePolicy::DeleteReferences => {
                        for g in groups.values_mut() {
                            changed |= g.pending.remove(&id).is_some();
                        }
                    }
                    _ => {}
                }
                // ACKDEL succeeds on a PEL record even when its body was
                // already removed. DELEX succeeds only on an existing body,
                // and only its first occurrence in the request can delete it.
                if group.is_some() {
                    result[position] = 1;
                }
                deletion.entry(id).or_insert(position);
            }
            let (removed, _) = if deletion.is_empty() {
                (None, 0)
            } else {
                remove_records(meta, records, true, |id, _node| {
                    if let Some(&position) = deletion.get(&id) {
                        result[position] = 1;
                        true
                    } else {
                        false
                    }
                })?
            };
            let change = if let Some(mut out) = removed {
                suffix(&mut out, &encode_directory(&groups)?);
                Change::set(out)
            } else if changed {
                Change::set(encode(meta, records, &groups)?)
            } else {
                Change::Keep
            };
            Ok((change, result))
        })
    }

    /// Validate a group's existence without touching consumer or pending state.
    pub fn check_stream_group(&self, key: &[u8], group: &[u8]) -> io::Result<()> {
        self.read_groups(key, |groups| {
            groups
                .get(group)
                .ok_or_else(|| missing(key, group, ""))
                .map(|_| ())
        })
    }

    pub fn xpending(&self, key: &[u8], group: &[u8]) -> io::Result<PendingSummary> {
        self.read_groups(key, |groups| {
            let g = groups.get(group).ok_or_else(|| missing(key, group, ""))?;
            let mut counts = std::collections::BTreeMap::new();
            for p in g.pending.values() {
                if let Some(owner) = &p.consumer {
                    *counts.entry(owner.clone()).or_insert(0) += 1;
                }
            }
            Ok(PendingSummary {
                count: g.pending.len(),
                first: g.pending.first_key_value().map(|(&id, _)| display(id)),
                last: g.pending.last_key_value().map(|(&id, _)| display(id)),
                consumers: counts.into_iter().collect(),
            })
        })
    }

    pub fn xpending_range(
        &self,
        key: &[u8],
        group: &[u8],
        range: PendingRange<'_>,
    ) -> io::Result<Vec<PendingEntry>> {
        let (lo, exclude_lo) = bound(range.start, 0)?;
        let (hi, exclude_hi) = bound(range.end, u64::MAX)?;
        self.read_groups(key, |groups| {
            let g = groups.get(group).ok_or_else(|| missing(key, group, ""))?;
            let now = self.0.native_time_millis();
            Ok(g.pending
                .range(lo..)
                .take_while(|(id, _)| **id <= hi)
                .filter_map(|(&id, p)| {
                    let idle_ms = now.saturating_sub(p.at_ms);
                    (!(exclude_lo && id == lo || exclude_hi && id == hi)
                        && (p.consumer.is_none() || idle_ms >= range.min_idle_ms)
                        && range
                            .consumer
                            .is_none_or(|c| Some(c) == p.consumer.as_deref()))
                    .then(|| PendingEntry {
                        id: display(id),
                        consumer: p.consumer.clone().unwrap_or_default(),
                        idle_ms: if p.consumer.is_none() {
                            -1
                        } else {
                            idle_ms.min(i64::MAX as u64) as i64
                        },
                        deliveries: p.deliveries,
                    })
                })
                .take(range.count)
                .collect())
        })
    }

    /// Transfer eligible pending entries (or create them with FORCE); deleted messages retire
    /// their pending records. Reply validation is part of the same edit.
    pub fn visit_xclaim(
        &self,
        key: &[u8],
        request: StreamClaim<'_>,
        mut visit: impl FnMut(&[u8], StreamFieldsRef<'_>) -> io::Result<()>,
    ) -> io::Result<usize> {
        let options = request.options;
        let last_id = options.last_id.map(|id| parse(id, 0)).transpose()?;
        let mut ids = request
            .ids
            .iter()
            .enumerate()
            .map(|(i, s)| parse(s, 0).map(|id| (id, i)))
            .collect::<io::Result<Vec<_>>>()?;
        ids.sort_unstable();
        self.change_groups(key, None, |_, records, all| {
            let g = all
                .get_mut(request.group)
                .ok_or_else(|| missing(key, request.group, ""))?;
            let now = self.0.native_time_millis();
            let delivery = options.time.as_ref().map_or(now, |t| t.delivery_at(now));
            let count = options.retry_count.and_then(|v| u64::try_from(v).ok());
            let mut changed = admit(g, request.consumer, now);
            if let Some(id) = last_id.filter(|id| *id > g.last) {
                g.last = id;
                changed = true;
            }
            // Look up bodies in storage order, but apply claims in request
            // order. Repeated IDs may change eligibility and delivery count.
            let mut raw = records;
            let mut previous = None;
            let mut ordered = vec![(Id::default(), None); ids.len()];
            for (id, pos) in ids {
                let fields = match previous {
                    Some((prev, fields)) if prev == id => fields,
                    _ if options.force || g.pending.contains_key(&id) => raw.fields(id)?,
                    _ => None,
                };
                previous = Some((id, fields));
                ordered[pos] = (id, fields);
            }
            let mut n = 0;
            for (id, fields) in ordered {
                let Some(fields) = fields else {
                    changed |= g.pending.remove(&id).is_some();
                    continue;
                };
                let p = match g.pending.entry(id) {
                    std::collections::btree_map::Entry::Occupied(e)
                        if e.get().consumer.is_none()
                            || now.saturating_sub(e.get().at_ms) >= request.min_idle_ms =>
                    {
                        e.into_mut()
                    }
                    std::collections::btree_map::Entry::Vacant(e) if options.force => {
                        e.insert(Pending {
                            consumer: None,
                            order: 0,
                            at_ms: delivery,
                            deliveries: 1,
                        })
                    }
                    _ => continue,
                };
                p.claim(
                    request.consumer,
                    delivery,
                    options.just_id || count.is_some(),
                    g.next_order,
                );
                g.next_order += 1;
                if let Some(count) = count {
                    p.deliveries = count;
                }
                visit(id_bytes(id, &mut [0; 41]), fields)?;
                changed = true;
                n += 1;
            }
            changed |= record_activity(g, request.consumer, now, n != 0);
            if !changed {
                return Ok((false, 0));
            }
            Ok((true, n))
        })
    }

    /// Transfer idle pending work from an inclusive cursor, with a bounded
    /// number of examined PEL entries. Deleted bodies consume reply budget,
    /// are reported separately, and are removed in the same commit.
    pub fn visit_xautoclaim(
        &self,
        key: &[u8],
        request: StreamAutoClaim<'_>,
        visit: impl FnOnce(StreamClaimPage<'_>) -> io::Result<()>,
    ) -> io::Result<()> {
        use std::ops::Bound::{Excluded, Included, Unbounded};
        if request.count == 0 {
            return Err(invalid("ERR COUNT must be > 0"));
        }
        let (start, exclusive) = bound(request.start, 0)?;
        if exclusive && start == (u64::MAX, u64::MAX) {
            return Err(bad_id());
        }
        let lower = if exclusive {
            Excluded(start)
        } else {
            Included(start)
        };
        self.change_groups(key, None, |_, records, all| {
            let g = all
                .get_mut(request.group)
                .ok_or_else(|| missing(key, request.group, ""))?;
            let now = self.0.native_time_millis();
            let created = admit(g, request.consumer, now);
            let mut raw = records;
            let mut entries = Vec::new();
            let mut deleted = Vec::new();
            let mut pending = g.pending.range_mut((lower, Unbounded));
            for _ in 0..request.count.saturating_mul(10) {
                if entries.len() + deleted.len() == request.count {
                    break;
                }
                let Some((&id, p)) = pending.next() else {
                    break;
                };
                match raw.fields(id)? {
                    None => deleted.push(id),
                    Some(fields)
                        if p.consumer.is_none()
                            || now.saturating_sub(p.at_ms) >= request.min_idle_ms =>
                    {
                        p.claim(request.consumer, now, request.just_id, g.next_order);
                        g.next_order += 1;
                        entries.push((display(id), fields));
                    }
                    _ => {}
                }
            }
            let next = pending.next().map_or((0, 0), |(&id, _)| id);
            for id in &deleted {
                g.pending.remove(id);
            }
            let activity = record_activity(g, request.consumer, now, !entries.is_empty());
            let changed = created || activity || !entries.is_empty() || !deleted.is_empty();
            visit(StreamClaimPage {
                next: display(next),
                entries,
                deleted: deleted.into_iter().map(display).collect(),
            })?;
            Ok((changed, ()))
        })
    }

    /// Visit one consumer's new or pending messages. An error in the visitor
    /// aborts delivery; no pending entries or watermark changes are published.
    pub fn visit_xreadgroup(
        &self,
        key: &[u8],
        request: StreamDelivery<'_>,
        visit: impl FnMut(&[u8], Option<StreamFieldsRef<'_>>) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.visit_xreadgroup_attempt(key, request, true, visit)
    }

    /// A reactor retry isn't a new request. If it delivers nothing, it must
    /// not rewrite the stream's seen time or wake its own readiness watch.
    pub fn visit_xreadgroup_attempt(
        &self,
        key: &[u8],
        request: StreamDelivery<'_>,
        record_empty_attempt: bool,
        mut visit: impl FnMut(&[u8], Option<StreamFieldsRef<'_>>) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.visit_xreadgroup_claim(key, request, record_empty_attempt, None, |id, fields, _| {
            visit(id, fields)
        })
        .map(|(count, _)| count)
    }

    /// Claim idle messages in delivery order before consuming new entries.
    /// The optional delay is the next live pending entry's eligibility time.
    pub fn visit_xreadgroup_claim(
        &self,
        key: &[u8],
        request: StreamDelivery<'_>,
        record_empty_attempt: bool,
        min_idle: Option<u64>,
        mut visit: impl FnMut(&[u8], Option<StreamFieldsRef<'_>>, Option<(u64, u64)>) -> io::Result<()>,
    ) -> io::Result<(usize, Option<u64>)> {
        self.visit_xreadgroup_bounded(
            key,
            request,
            record_empty_attempt,
            min_idle,
            |id, fields, claim| {
                visit(id, fields, claim)?;
                Ok(true)
            },
        )
    }
    /// The visitor may decline the next entry without advancing its group's
    /// delivery cursor or adding it to the pending list.
    pub fn visit_xreadgroup_bounded(
        &self,
        key: &[u8],
        request: StreamDelivery<'_>,
        record_empty_attempt: bool,
        min_idle: Option<u64>,
        mut visit: impl FnMut(
            &[u8],
            Option<StreamFieldsRef<'_>>,
            Option<(u64, u64)>,
        ) -> io::Result<bool>,
    ) -> io::Result<(usize, Option<u64>)> {
        let count = match request.count {
            0 => usize::MAX,
            n => n,
        };
        self.change_groups(key,None,|last,records,all|{
            let g = all.get_mut(request.group).ok_or_else(||missing(key,request.group,"XREADGROUP"))?;
            let after = match request.after {
                b">" => None,
                b"$" | b"+" => {
                    let sym = char::from(request.after[0]);
                    return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("ERR The {sym} ID is meaningless in the context of XREADGROUP: you want to read the history of this consumer by specifying a proper ID, or use the > ID to get new messages. The {sym} ID would just return an empty result set.")));
                }
                id => Some(parse(id,0)?),
            };

            let mut n = 0;
            let at = self.0.native_time_millis();
            let created = admit(g, request.consumer, at);
            let mut next_delay = None;
            let mut stopped = false;
            if let Some(min_idle) = min_idle.filter(|_| after.is_none()) {
                // Look up bodies once in physical ID order. Only the candidates
                // returned to the caller are reordered by PEL time and FIFO.
                let mut raw = records;
                let mut ready = Vec::new();
                for (&id, p) in &g.pending {
                    let Some(fields) = raw.fields(id)? else {
                        continue;
                    };
                    let idle = at.saturating_sub(p.at_ms);
                    if idle >= min_idle {
                        ready.push((p.consumer.is_some(), p.at_ms, p.order, id, fields));
                    } else {
                        let delay = min_idle - idle;
                        next_delay = Some(next_delay.map_or(delay, |old: u64| old.min(delay)));
                    }
                }
                ready.sort_unstable_by_key(|&(owned, time, order, _, _)| (owned, time, order));
                for (_, time, _, id, fields) in ready.into_iter().take(count) {
                    let p = g.pending.get_mut(&id).expect("borrowed PEL candidate");
                    if !visit(
                        id_bytes(id, &mut [0; 41]),
                        Some(fields),
                        Some((at.saturating_sub(time), p.deliveries)),
                    )? {
                        stopped = true;
                        break;
                    }
                    p.claim(request.consumer, at, false, g.next_order);
                    g.next_order += 1;
                    n += 1;
                }
            }
            if let Some(after) = after {
                use std::ops::Bound::{Excluded, Unbounded};
                let mut raw = records;
                for (&id, pending) in g.pending.range_mut((Excluded(after), Unbounded)) {
                    if pending.consumer.as_deref() != Some(request.consumer) {
                        continue;
                    }
                    let fields = raw.fields(id)?;
                    if !visit(id_bytes(id, &mut [0; 41]), fields, None)? {
                        break;
                    }
                    pending.deliveries = pending.deliveries.saturating_add(1).min(i64::MAX as u64);
                    pending.order = g.next_order;
                    g.next_order += 1;
                    pending.at_ms = at;
                    n += 1;
                    if n == count {
                        break;
                    }
                }
            } else if !stopped && g.last < last.last {
                let first = records.first()?;
                let mut raw = records;
                while n<count {
                    let Some((id,fields))=raw.after(g.last)? else{break};
                    if !visit(id_bytes(id, &mut [0; 41]), Some(fields), min_idle.map(|_| (0, 0)))? {
                        break;
                    }
                    if !request.no_ack {
                        g.pending.insert(
                            id,
                            Pending {
                                consumer: Some(request.consumer.to_vec()),
                                order: g.next_order,
                                at_ms: at,
                                deliveries: 1,
                            },
                        );
                    }
                    g.next_order += 1;
                    g.entries_read = match g.entries_read {
                        Some(read) if g.last >= first && g.last >= last.max_deleted => read.checked_add(1),
                        _ => estimate_entries_with_first(last,records.count(),first,id),
                    };
                    g.last = id;
                    n += 1;
                }
            }
            let activity = (n != 0 || record_empty_attempt)
                && record_activity(g, request.consumer, at, n != 0);
            if n == 0 && !created && !activity {
                return Ok((false, (0, next_delay)));
            }
            Ok((true, (n, next_delay)))
        })
    }
}

// Advance one borrowed length-prefixed record without copying any field.
pub(super) fn next_fields<'a>(raw: &mut Pack<'a>) -> io::Result<(Id, StreamFieldsRef<'a>)> {
    let id = read_id(&mut raw.data)?;
    let mut data = raw.one()?;
    raw.count -= 1;
    let count = u32::from_le_bytes(take_array(&mut data)?) as usize;
    if count == 0 || count > data.len() / 8 {
        return Err(corrupt());
    }
    Ok((
        id,
        StreamFieldsRef {
            record: Pack { count, data },
        },
    ))
}
pub(super) fn fields_at<'a>(
    raw: &mut Pack<'a>,
    want: Id,
) -> io::Result<Option<StreamFieldsRef<'a>>> {
    while raw.count != 0 {
        let mut next = raw.data;
        let id = read_id(&mut next)?;
        if id > want {
            break;
        }
        let (_, fields) = next_fields(raw)?;
        if id == want {
            return Ok(Some(fields));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_reactor_retry_does_not_publish_activity() {
        let store = crate::ByteStore::new(1);
        let db = Native::new(&store);
        db.xgroup_create(b"s", b"g", b"0", true).unwrap();
        db.xgroup_consumer(b"s", b"g", b"c", false).unwrap();
        db.edit(b"s", |value| {
            let (meta, records) = open(value)?;
            let mut groups = open_directory(split(value)?.1)?;
            groups
                .get_mut(b"g".as_slice())
                .unwrap()
                .consumers
                .get_mut(b"c".as_slice())
                .unwrap()
                .seen = 1;
            Ok((Change::set(encode(meta, records, &groups)?), ()))
        })
        .unwrap();
        let request = || StreamDelivery {
            group: b"g",
            consumer: b"c",
            after: b">",
            count: 1,
            no_ack: false,
        };
        let seen = || {
            db.0.native_read(b"s", |v| {
                let directory = open_directory(split(v)?.1)?;
                Ok::<_, io::Error>(directory[b"g".as_slice()].consumers[b"c".as_slice()].seen)
            })
            .unwrap()
            .unwrap()
        };
        assert_eq!(
            db.visit_xreadgroup_attempt(b"s", request(), false, |_, _| unreachable!())
                .unwrap(),
            0
        );
        assert_eq!(seen(), 1);
        assert_eq!(
            db.visit_xreadgroup(b"s", request(), |_, _| unreachable!())
                .unwrap(),
            0
        );
        assert!(seen() > 1);
    }

    #[test]
    fn autoclaim_bounds_its_scan_and_rolls_back_reply_failure() {
        let store = crate::ByteStore::new(1);
        let db = Native::new(&store);
        db.xgroup_create(b"s", b"g", b"0", true).unwrap();
        for i in 1..=13 {
            let id = format!("{i}-0");
            db.xadd(b"s", id.as_bytes(), &[(b"f", b"v")]).unwrap();
        }
        db.visit_xreadgroup(
            b"s",
            StreamDelivery {
                group: b"g",
                consumer: b"old",
                after: b">",
                count: 0,
                no_ack: false,
            },
            |_, _| Ok(()),
        )
        .unwrap();
        let request = |min_idle_ms| StreamAutoClaim {
            group: b"g",
            consumer: b"other",
            min_idle_ms,
            start: b"0-0",
            count: 1,
            just_id: false,
        };
        db.visit_xautoclaim(b"s", request(u64::MAX), |page| {
            assert_eq!(page.next, b"11-0");
            assert!(page.entries.is_empty());
            Ok(())
        })
        .unwrap();
        assert!(
            db.visit_xautoclaim(b"s", request(0), |page| {
                assert_eq!(page.entries[0].0, b"1-0");
                Err(invalid("reply rejected"))
            })
            .is_err()
        );
        let pending = db
            .xpending_range(
                b"s",
                b"g",
                PendingRange {
                    start: b"1-0",
                    end: b"1-0",
                    count: 1,
                    consumer: Some(b"old"),
                    min_idle_ms: 0,
                },
            )
            .unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].deliveries, 1);
    }

    #[test]
    fn reply_failure_is_non_mutating_and_groups_preserve_entry_order_and_ttl() {
        let store = crate::ByteStore::new(2);
        let db = Native::new(&store);
        let future = std::time::Instant::now() + std::time::Duration::from_secs(60);
        db.xadd(b"s", b"1-0", &[(b"field", b"1")]).unwrap();
        db.xadd(b"s", b"2-0", &[(b"field", b"2")]).unwrap();
        store.expire(b"s", Some(future)).unwrap();
        db.xgroup_create(b"s", b"g", b"0", false).unwrap();
        let read = || StreamDelivery {
            group: b"g",
            consumer: b"one",
            after: b">",
            count: 2,
            no_ack: false,
        };
        assert!(
            db.visit_xreadgroup(b"s", read(), |_, _| Err(invalid("reply too large")))
                .is_err()
        );
        assert_eq!(db.xpending(b"s", b"g").unwrap().count, 0);
        let mut seen = Vec::new();
        assert_eq!(
            db.visit_xreadgroup(b"s", read(), |id, _| {
                seen.push(id.to_vec());
                Ok(())
            })
            .unwrap(),
            2
        );
        assert_eq!(seen, [b"1-0", b"2-0"]);
        assert_eq!(store.expiration(b"s"), Some(Some(future)));
        let rows = db
            .xpending_range(
                b"s",
                b"g",
                PendingRange {
                    start: b"(1-0",
                    end: b"+",
                    count: 2,
                    consumer: Some(b"one"),
                    min_idle_ms: 0,
                },
            )
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, b"2-0");
        let claim = StreamClaim {
            group: b"g",
            consumer: b"two",
            min_idle_ms: 0,
            ids: &[b"2-0", b"1-0"],
            options: StreamClaimOptions::default(),
        };
        let mut claimed = Vec::new();
        assert_eq!(
            db.visit_xclaim(b"s", claim, |id, _| {
                claimed.push(id.to_vec());
                Ok(())
            })
            .unwrap(),
            2
        );
        assert_eq!(claimed, [b"2-0", b"1-0"]);
        let rows = db
            .xpending_range(
                b"s",
                b"g",
                PendingRange {
                    start: b"-",
                    end: b"+",
                    count: 2,
                    consumer: Some(b"two"),
                    min_idle_ms: 0,
                },
            )
            .unwrap();
        assert!(rows.iter().all(|row| row.deliveries == 2));
        assert_eq!(db.xgroup_consumer(b"s", b"g", b"two", true).unwrap(), 2);
        assert_eq!(db.xpending(b"s", b"g").unwrap().count, 0);
        assert_eq!(db.xlen(b"s").unwrap(), 2);
    }
}
