//! Optional consumer-group directory. The journal commits the stream and its
//! groups as one value. Ordinary stream operations do not decode this trailer.
use super::*;

const GROUPS: usize = 32;
const CONSUMERS: usize = 256;
const PENDING: usize = 4096;
const NAME_BYTES: usize = 256;
const DIRECTORY_BYTES: usize = 4 * 1024 * 1024;
pub(super) const TAG: u8 = b'X';

type Groups = std::collections::BTreeMap<Vec<u8>, Group>;
type Queue = std::collections::BTreeMap<Id, Pending>;

#[derive(Default)]
struct Group {
    last: Id,
    consumers: BTreeSet<Vec<u8>>,
    pending: Queue,
}

struct Pending {
    consumer: Vec<u8>,
    deliveries: u64,
    at_ms: u64,
}

pub struct StreamDelivery<'a> {
    pub group: &'a [u8],
    pub consumer: &'a [u8],
    pub after: &'a [u8],
    pub count: usize,
    pub no_ack: bool,
}

const MAX_DELIVERY: usize = 256;

fn limit() -> io::Error {
    invalid("ERR stream consumer-group limit exceeded")
}
fn missing() -> io::Error {
    invalid("NOGROUP No such key or consumer group")
}
fn valid_name(name: &[u8]) -> io::Result<()> {
    if name.len() > NAME_BYTES {
        return Err(limit());
    }
    Ok(())
}
fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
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
    if n == 0 || n > DIRECTORY_BYTES || value.len() < 22 + n {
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

fn decode_count(data: &mut &[u8], limit: usize) -> io::Result<usize> {
    let n = u32::from_le_bytes(take_array(data)?) as usize;
    if n > limit {
        return Err(corrupt());
    }
    Ok(n)
}
fn name(data: &mut &[u8]) -> io::Result<Vec<u8>> {
    let len = decode_count(data, NAME_BYTES)?;
    let (head, tail) = data.split_at_checked(len).ok_or_else(corrupt)?;
    *data = tail;
    Ok(head.to_vec())
}
fn open_directory(mut data: &[u8]) -> io::Result<Groups> {
    let mut groups = Groups::new();
    if data.is_empty() {
        return Ok(groups);
    }
    let n = decode_count(&mut data, GROUPS)?;
    if n == 0 {
        return Err(corrupt());
    }
    for _ in 0..n {
        let group = name(&mut data)?;
        let last = read_id(&mut data)?;
        let mut consumers = BTreeSet::new();
        for _ in 0..decode_count(&mut data, CONSUMERS)? {
            if !consumers.insert(name(&mut data)?) {
                return Err(corrupt());
            }
        }
        let mut pending = Queue::new();
        for _ in 0..decode_count(&mut data, PENDING)? {
            let id = read_id(&mut data)?;
            let consumer = name(&mut data)?;
            let at_ms = u64::from_le_bytes(take_array(&mut data)?);
            let deliveries = u64::from_le_bytes(take_array(&mut data)?);
            if !consumers.contains(&consumer)
                || deliveries == 0
                || pending
                    .insert(
                        id,
                        Pending {
                            consumer,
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
                    consumers,
                    pending,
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

fn encode(last: Id, records: Pack<'_>, groups: &Groups) -> io::Result<Vec<u8>> {
    let mut dir = Vec::new();
    if !groups.is_empty() {
        dir.extend((groups.len() as u32).to_le_bytes());
        for (group, state) in groups {
            append(&mut dir, group)?;
            push_id(&mut dir, state.last);
            dir.extend((state.consumers.len() as u32).to_le_bytes());
            for consumer in &state.consumers {
                append(&mut dir, consumer)?;
            }
            dir.extend((state.pending.len() as u32).to_le_bytes());
            for (id, pending) in &state.pending {
                push_id(&mut dir, *id);
                append(&mut dir, &pending.consumer)?;
                dir.extend(pending.at_ms.to_le_bytes());
                dir.extend(pending.deliveries.to_le_bytes());
                if dir.len() > DIRECTORY_BYTES {
                    return Err(limit());
                }
            }
            if dir.len() > DIRECTORY_BYTES {
                return Err(limit());
            }
        }
    }
    let mut out = stream_header(records.count, last, records.data.len() + dir.len() + 4)?;
    out.extend_from_slice(records.data);
    suffix(&mut out, &dir);
    Ok(out)
}

fn admit(state: &mut Group, name: &[u8]) -> io::Result<bool> {
    if state.consumers.contains(name) {
        return Ok(false);
    }
    if state.consumers.len() == CONSUMERS {
        return Err(limit());
    }
    state.consumers.insert(name.to_vec());
    Ok(true)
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
    pub idle_ms: u64,
    pub deliveries: u64,
}

pub struct PendingRange<'a> {
    pub start: &'a [u8],
    pub end: &'a [u8],
    pub count: usize,
    pub consumer: Option<&'a [u8]>,
    pub min_idle_ms: u64,
}

pub struct StreamClaim<'a> {
    pub group: &'a [u8],
    pub consumer: &'a [u8],
    pub min_idle_ms: u64,
    pub ids: &'a [&'a [u8]],
    pub just_id: bool,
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
    fn claim(&mut self, consumer: &[u8], now: u64, just_id: bool) {
        self.at_ms = now;
        if self.consumer != consumer {
            self.consumer.clear();
            self.consumer.extend_from_slice(consumer);
        }
        if !just_id {
            self.deliveries = self.deliveries.saturating_add(1);
        }
    }
}

impl<B: NativeBackend> Native<B> {
    pub fn xgroup_create(
        &self,
        key: &[u8],
        group: &[u8],
        start: &[u8],
        mkstream: bool,
    ) -> io::Result<()> {
        valid_name(group)?;
        self.edit(key, |v| {
            if v.is_none() && !mkstream {
                return Err(invalid(
                    "ERR The XGROUP subcommand requires the key to exist",
                ));
            }
            let (last, records) = open(v)?;
            let mut groups = open_directory(split(v)?.1)?;
            if groups.contains_key(group) {
                return Err(invalid("BUSYGROUP Consumer Group name already exists"));
            }
            if groups.len() == GROUPS {
                return Err(limit());
            }
            let at = if start == b"$" {
                last
            } else {
                parse(start, 0)?
            };
            groups.insert(
                group.to_vec(),
                Group {
                    last: at,
                    ..Default::default()
                },
            );
            Ok((Change::set(encode(last, records, &groups)?), ()))
        })
    }

    pub fn xgroup_destroy(&self, key: &[u8], group: &[u8]) -> io::Result<bool> {
        self.edit(key, |v| {
            let (last, records) = open(v)?;
            let mut groups = open_directory(split(v)?.1)?;
            if groups.remove(group).is_none() {
                return Ok((Change::Keep, false));
            }
            Ok((Change::set(encode(last, records, &groups)?), true))
        })
    }

    pub fn xgroup_consumer(
        &self,
        key: &[u8],
        group: &[u8],
        consumer: &[u8],
        remove: bool,
    ) -> io::Result<usize> {
        valid_name(consumer)?;
        self.edit(key, |v| {
            let (last, records) = open(v)?;
            let mut groups = open_directory(split(v)?.1)?;
            let g = groups.get_mut(group).ok_or_else(missing)?;
            let result = if remove {
                if !g.consumers.remove(consumer) {
                    return Ok((Change::Keep, 0));
                }
                let before = g.pending.len();
                g.pending.retain(|_, p| p.consumer != consumer);
                before - g.pending.len()
            } else {
                if !admit(g, consumer)? {
                    return Ok((Change::Keep, 0));
                }
                1
            };
            Ok((Change::set(encode(last, records, &groups)?), result))
        })
    }

    pub fn xack(&self, key: &[u8], group: &[u8], ids: &[&[u8]]) -> io::Result<usize> {
        let ids = ids
            .iter()
            .map(|id| parse(id, 0))
            .collect::<io::Result<Vec<_>>>()?;
        self.edit(key, |v| {
            let (last, records) = open(v)?;
            let mut groups = open_directory(split(v)?.1)?;
            let Some(g) = groups.get_mut(group) else {
                return Ok((Change::Keep, 0));
            };
            let n = ids
                .into_iter()
                .filter(|id| g.pending.remove(id).is_some())
                .count();
            if n == 0 {
                return Ok((Change::Keep, 0));
            }
            Ok((Change::set(encode(last, records, &groups)?), n))
        })
    }

    /// Validate a group's existence without touching consumer or pending state.
    pub fn check_stream_group(&self, key: &[u8], group: &[u8]) -> io::Result<()> {
        self.0.native_read(key, |v| {
            open(v)?;
            let groups = open_directory(split(v)?.1)?;
            groups.get(group).ok_or_else(missing).map(|_| ())
        })?
    }

    pub fn xpending(&self, key: &[u8], group: &[u8]) -> io::Result<PendingSummary> {
        self.0.native_read(key, |v| {
            open(v)?;
            let groups = open_directory(split(v)?.1)?;
            let g = groups.get(group).ok_or_else(missing)?;
            let mut counts = std::collections::BTreeMap::new();
            for p in g.pending.values() {
                *counts.entry(p.consumer.clone()).or_insert(0) += 1;
            }
            Ok(PendingSummary {
                count: g.pending.len(),
                first: g.pending.first_key_value().map(|(&id, _)| display(id)),
                last: g.pending.last_key_value().map(|(&id, _)| display(id)),
                consumers: counts.into_iter().collect(),
            })
        })?
    }

    pub fn xpending_range(
        &self,
        key: &[u8],
        group: &[u8],
        range: PendingRange<'_>,
    ) -> io::Result<Vec<PendingEntry>> {
        let (lo, exclude_lo) = bound(range.start, 0)?;
        let (hi, exclude_hi) = bound(range.end, u64::MAX)?;
        self.0.native_read(key, |v| {
            open(v)?;
            let groups = open_directory(split(v)?.1)?;
            let g = groups.get(group).ok_or_else(missing)?;
            let now = timestamp();
            Ok(g.pending
                .range(lo..)
                .take_while(|(id, _)| **id <= hi)
                .filter_map(|(&id, p)| {
                    let idle_ms = now.saturating_sub(p.at_ms);
                    (!(exclude_lo && id == lo || exclude_hi && id == hi)
                        && idle_ms >= range.min_idle_ms
                        && range.consumer.is_none_or(|c| c == p.consumer))
                    .then(|| PendingEntry {
                        id: display(id),
                        consumer: p.consumer.clone(),
                        idle_ms,
                        deliveries: p.deliveries,
                    })
                })
                .take(range.count.min(MAX_DELIVERY))
                .collect())
        })?
    }

    /// Transfer eligible existing pending entries; deleted messages retire
    /// their pending records. Reply validation is part of the same edit.
    pub fn visit_xclaim(
        &self,
        key: &[u8],
        request: StreamClaim<'_>,
        mut visit: impl FnMut(&[u8], StreamFieldsRef<'_>) -> io::Result<()>,
    ) -> io::Result<usize> {
        valid_name(request.consumer)?;
        if request.ids.is_empty() || request.ids.len() > MAX_DELIVERY {
            return Err(limit());
        }
        let mut ids = request
            .ids
            .iter()
            .enumerate()
            .map(|(i, s)| parse(s, 0).map(|id| (id, i)))
            .collect::<io::Result<Vec<_>>>()?;
        ids.sort_unstable();
        ids.dedup_by_key(|(id, _)| *id);
        self.edit(key, |v| {
            let (last, records) = open(v)?;
            let mut all = open_directory(split(v)?.1)?;
            let g = all.get_mut(request.group).ok_or_else(missing)?;
            let now = timestamp();
            let mut raw = records;
            let mut found = Vec::new();
            let mut changed = false;
            for (id, pos) in ids {
                let Some(p) = g.pending.get(&id) else {
                    continue;
                };
                let Some(fields) = fields_at(&mut raw, id)? else {
                    g.pending.remove(&id);
                    changed = true;
                    continue;
                };
                if now.saturating_sub(p.at_ms) < request.min_idle_ms {
                    continue;
                }
                admit(g, request.consumer)?;
                let p = g
                    .pending
                    .get_mut(&id)
                    .expect("claim requires pending entry");
                p.claim(request.consumer, now, request.just_id);
                changed = true;
                found.push((pos, id, fields));
            }
            found.sort_unstable_by_key(|(pos, _, _)| *pos);
            let n = found.len();
            for (_, id, fields) in found {
                visit(&display(id), fields)?;
            }
            if !changed {
                return Ok((Change::Keep, 0));
            }
            Ok((Change::set(encode(last, records, &all)?), n))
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
        valid_name(request.consumer)?;
        if !(1..=MAX_DELIVERY).contains(&request.count) {
            return Err(invalid("ERR XAUTOCLAIM COUNT outside service range"));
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
        self.edit(key, |v| {
            let (last, records) = open(v)?;
            let mut all = open_directory(split(v)?.1)?;
            let g = all.get_mut(request.group).ok_or_else(missing)?;
            let created = admit(g, request.consumer)?;
            let now = timestamp();
            let mut raw = records;
            let mut entries = Vec::new();
            let mut deleted = Vec::new();
            let mut pending = g.pending.range_mut((lower, Unbounded));
            for _ in 0..request.count * 10 {
                if entries.len() + deleted.len() == request.count {
                    break;
                }
                let Some((&id, p)) = pending.next() else {
                    break;
                };
                match fields_at(&mut raw, id)? {
                    None => deleted.push(id),
                    Some(fields) if now.saturating_sub(p.at_ms) >= request.min_idle_ms => {
                        p.claim(request.consumer, now, request.just_id);
                        entries.push((display(id), fields));
                    }
                    _ => {}
                }
            }
            let next = pending.next().map_or((0, 0), |(&id, _)| id);
            for id in &deleted {
                g.pending.remove(id);
            }
            let changed = created || !entries.is_empty() || !deleted.is_empty();
            visit(StreamClaimPage {
                next: display(next),
                entries,
                deleted: deleted.into_iter().map(display).collect(),
            })?;
            let change = if changed {
                Change::set(encode(last, records, &all)?)
            } else {
                Change::Keep
            };
            Ok((change, ()))
        })
    }

    /// Visit one consumer's new or pending messages. An error in the visitor
    /// aborts delivery; no pending entries or watermark changes are published.
    pub fn visit_xreadgroup(
        &self,
        key: &[u8],
        request: StreamDelivery<'_>,
        mut visit: impl FnMut(&[u8], Option<StreamFieldsRef<'_>>) -> io::Result<()>,
    ) -> io::Result<usize> {
        valid_name(request.consumer)?;
        let after = if request.after == b">" {
            None
        } else {
            Some(parse(request.after, 0)?)
        };
        let count = match request.count {
            0 => MAX_DELIVERY,
            n => n.min(MAX_DELIVERY),
        };
        self.edit(key, |v| {
            let (last, records) = open(v)?;
            let mut all = open_directory(split(v)?.1)?;
            let g = all.get_mut(request.group).ok_or_else(missing)?;
            let mut n = 0;
            let at = timestamp();
            let created = admit(g, request.consumer)?;
            if let Some(after) = after {
                use std::ops::Bound::{Excluded, Unbounded};
                let mut raw = records;
                for (&id, pending) in g.pending.range_mut((Excluded(after), Unbounded)) {
                    if pending.consumer != request.consumer {
                        continue;
                    }
                    let fields = fields_at(&mut raw, id)?;
                    visit(&display(id), fields)?;
                    pending.deliveries = pending.deliveries.saturating_add(1);
                    pending.at_ms = at;
                    n += 1;
                    if n == count {
                        break;
                    }
                }
            } else if g.last < last {
                let mut raw = records;
                while raw.count != 0 && n < count {
                    let (id, fields) = next_fields(&mut raw)?;
                    if id <= g.last {
                        continue;
                    }
                    if !request.no_ack {
                        if g.pending.len() == PENDING {
                            return Err(limit());
                        }
                        g.pending.insert(
                            id,
                            Pending {
                                consumer: request.consumer.to_vec(),
                                at_ms: at,
                                deliveries: 1,
                            },
                        );
                    }
                    visit(&display(id), Some(fields))?;
                    g.last = id;
                    n += 1;
                }
            }
            if n == 0 && !created {
                return Ok((Change::Keep, 0));
            }
            Ok((Change::set(encode(last, records, &all)?), n))
        })
    }
}

// Advance one borrowed length-prefixed record without copying any field.
fn next_fields<'a>(raw: &mut Pack<'a>) -> io::Result<(Id, StreamFieldsRef<'a>)> {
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
fn fields_at<'a>(raw: &mut Pack<'a>, want: Id) -> io::Result<Option<StreamFieldsRef<'a>>> {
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
            just_id: false,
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
