use super::{
    Id, Native, NativeBackend, StreamFieldsRef, StreamMeta, StreamProducerInfo, StreamRecords,
    display, first_id,
    groups::{
        Group, Pending, decode_count, estimate_entries_with_first, missing, open_directory,
        open_directory_with_remaining, open_directory_with_work, split,
    },
    idempotency, invalid, io, nodes, open,
};

pub struct StreamInfo<'a> {
    pub nodes: (usize, usize),
    pub producer: StreamProducerInfo,
    pub length: usize,
    pub entries_added: u64,
    pub last_generated: Vec<u8>,
    pub max_deleted: Vec<u8>,
    pub first: Option<(Vec<u8>, StreamFieldsRef<'a>)>,
    pub last: Option<(Vec<u8>, StreamFieldsRef<'a>)>,
    pub groups: usize,
}

pub struct StreamGroupInfo<'a> {
    pub name: &'a [u8],
    pub last_delivered: Vec<u8>,
    pub consumers: usize,
    pub pending: usize,
    pub entries_read: Option<u64>,
    pub lag: Option<i128>,
}

pub struct StreamConsumerInfo<'a> {
    pub name: &'a [u8],
    pub pending: usize,
    pub idle_ms: u64,
    pub inactive_ms: Option<u64>,
}

impl<B: NativeBackend> Native<B> {
    pub fn visit_xinfo_stream<T>(
        &self,
        key: &[u8],
        render: impl FnOnce(StreamInfo<'_>) -> io::Result<T>,
    ) -> io::Result<T> {
        self.visit_xinfo_stream_with_budget(key, None, render)
    }

    pub fn visit_xinfo_stream_with_budget<T>(
        &self,
        key: &[u8],
        work: Option<usize>,
        render: impl FnOnce(StreamInfo<'_>) -> io::Result<T>,
    ) -> io::Result<T> {
        self.0.native_read(key, |v| {
            let (meta, records) = open(Some(v.ok_or_else(no_key)?))?;
            let remaining = info_work(work, records.count)?;
            let first = StreamRecords::seek(
                records,
                ((0, 0), false),
                ((u64::MAX, u64::MAX), false),
                Some(1),
            )?
            .next()
            .transpose()?;
            let last = StreamRecords::last(records)?.next().transpose()?;
            let mut dir = split(v)?.1;
            let groups = if dir.is_empty() {
                0
            } else {
                decode_count(&mut dir)?
            };
            let (base, registry) = nodes::split(records.data)?;
            let node_info = nodes::stats(nodes::split(base)?.1)?;
            let producer = producer_info(registry, remaining)?;
            render(StreamInfo {
                nodes: node_info,
                producer,
                length: records.count,
                entries_added: meta.added,
                last_generated: display(meta.last),
                max_deleted: display(meta.max_deleted),
                first,
                last,
                groups,
            })
        })?
    }

    pub fn visit_xinfo_groups(
        &self,
        key: &[u8],
        render: impl FnMut(StreamGroupInfo<'_>) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.visit_xinfo_groups_with_budget(key, None, render)
    }

    pub fn visit_xinfo_groups_with_budget(
        &self,
        key: &[u8],
        work: Option<usize>,
        mut render: impl FnMut(StreamGroupInfo<'_>) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.0.native_read(key, |v| {
            let (meta, records) = open(Some(v.ok_or_else(no_key)?))?;
            if work.is_some_and(|limit| records.count > limit) {
                return Err(crate::resource_limit("stream info work exceeds budget"));
            }
            let groups = open_directory_with_work(split(v)?.1, work)?;
            let first = first_id(records)?;
            for (name, state) in &groups {
                let lag =
                    lag_with_first(meta, records.count, first, state.last, state.entries_read);
                render(StreamGroupInfo {
                    name,
                    last_delivered: display(state.last),
                    consumers: state.consumers.len(),
                    pending: state.pending.len(),
                    entries_read: state.entries_read,
                    lag,
                })?;
            }
            Ok(groups.len())
        })?
    }

    pub fn visit_xinfo_consumers(
        &self,
        key: &[u8],
        group: &[u8],
        render: impl FnMut(StreamConsumerInfo<'_>) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.visit_xinfo_consumers_with_budget(key, group, None, render)
    }

    pub fn visit_xinfo_consumers_with_budget(
        &self,
        key: &[u8],
        group: &[u8],
        work: Option<usize>,
        mut render: impl FnMut(StreamConsumerInfo<'_>) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.0.native_read(key, |v| {
            open(Some(v.ok_or_else(no_key)?))?;
            let groups = open_directory_with_work(split(v)?.1, work)?;
            let state = groups
                .get(group)
                .ok_or_else(|| missing(key, group, "XGROUP"))?;
            let mut counts = std::collections::BTreeMap::new();
            for pending in state.pending.values() {
                if let Some(owner) = pending.consumer.as_deref() {
                    *counts.entry(owner).or_insert(0) += 1;
                }
            }
            let now = self.0.native_time_millis();
            for (name, consumer) in &state.consumers {
                render(StreamConsumerInfo {
                    name,
                    pending: counts.get(name.as_slice()).copied().unwrap_or(0),
                    idle_ms: now.saturating_sub(consumer.seen),
                    inactive_ms: consumer.active.map(|at| now.saturating_sub(at)),
                })?;
            }
            Ok(state.consumers.len())
        })?
    }
}

fn no_key() -> io::Error {
    invalid("ERR no such key")
}

// A live record belongs to exactly one nonempty node. Producer and group
// entries are independent of the live count; charge them from the same budget
// before their existing decoders allocate the corresponding containers.
fn info_work(work: Option<usize>, records: usize) -> io::Result<Option<usize>> {
    work.map(|limit| {
        limit
            .checked_sub(records)
            .ok_or_else(|| crate::resource_limit("stream info work exceeds budget"))
    })
    .transpose()
}

fn producer_info(raw: &[u8], work: Option<usize>) -> io::Result<StreamProducerInfo> {
    Ok(match work {
        Some(mut remaining) => idempotency::Registry::decode_with_remaining(raw, &mut remaining)?,
        None => idempotency::Registry::decode(raw)?,
    }
    .info())
}

pub struct StreamFullInfo<'a, 'g> {
    pub nodes: (usize, usize),
    pub producer: StreamProducerInfo,
    pub length: usize,
    pub entries_added: u64,
    pub last_generated: Vec<u8>,
    pub max_deleted: Vec<u8>,
    pub first_id: Vec<u8>,
    pub records: StreamRecords<'a>,
    pub groups: StreamFullGroups<'g>,
}

pub struct StreamFullGroups<'a> {
    iter: std::collections::btree_map::Iter<'a, Vec<u8>, Group>,
    meta: StreamMeta,
    length: usize,
    first: Id,
}

pub struct StreamFullGroup<'a> {
    pub name: &'a [u8],
    pub last_delivered: Vec<u8>,
    pub entries_read: Option<u64>,
    pub lag: Option<i128>,
    state: &'a Group,
}

pub struct StreamFullPending<'a> {
    pub id: Vec<u8>,
    pub consumer: &'a [u8],
    pub delivered_at_ms: u64,
    pub deliveries: u64,
}

pub struct StreamFullConsumer<'a> {
    pub name: &'a [u8],
    pub seen_ms: u64,
    pub active_ms: Option<u64>,
    state: &'a Group,
}

fn lag_with_first(
    meta: StreamMeta,
    len: usize,
    first: Id,
    last: Id,
    entries_read: Option<u64>,
) -> Option<i128> {
    if len == 0 {
        return Some(0);
    }
    if last < first && meta.max_deleted < first {
        return Some(len as i128);
    }
    entries_read
        .filter(|_| last >= meta.max_deleted)
        .or_else(|| estimate_entries_with_first(meta, len, first, last))
        .map(|read| i128::from(meta.added) - i128::from(read))
}

impl<'a> Iterator for StreamFullGroups<'a> {
    type Item = StreamFullGroup<'a>;
    fn next(&mut self) -> Option<Self::Item> {
        let (name, state) = self.iter.next()?;
        Some(StreamFullGroup {
            name,
            last_delivered: display(state.last),
            entries_read: state.entries_read,
            lag: lag_with_first(
                self.meta,
                self.length,
                self.first,
                state.last,
                state.entries_read,
            ),
            state,
        })
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}
impl ExactSizeIterator for StreamFullGroups<'_> {}
impl<'a> StreamFullGroup<'a> {
    pub fn nacked_count(&self) -> usize {
        self.state
            .pending
            .values()
            .filter(|p| p.consumer.is_none())
            .count()
    }
    pub fn pending(&self) -> impl ExactSizeIterator<Item = StreamFullPending<'a>> + use<'a> {
        self.state.pending.iter().map(pending_row)
    }
    pub fn consumers(&self) -> impl ExactSizeIterator<Item = StreamFullConsumer<'a>> + use<'a> {
        let state = self.state;
        state
            .consumers
            .iter()
            .map(move |(name, consumer)| StreamFullConsumer {
                name,
                seen_ms: consumer.seen,
                active_ms: consumer.active,
                state,
            })
    }
}
impl<'a> StreamFullConsumer<'a> {
    pub fn pending_count(&self) -> usize {
        self.state
            .pending
            .values()
            .filter(|p| p.consumer.as_deref() == Some(self.name))
            .count()
    }

    pub fn pending(&self) -> impl Iterator<Item = StreamFullPending<'a>> + use<'a> {
        let name = self.name;
        self.state
            .pending
            .iter()
            .filter(move |(_, p)| p.consumer.as_deref() == Some(name))
            .map(pending_row)
    }
}
fn pending_row<'a>((&id, p): (&Id, &'a Pending)) -> StreamFullPending<'a> {
    StreamFullPending {
        id: display(id),
        consumer: p.consumer.as_deref().unwrap_or_default(),
        delivered_at_ms: p.at_ms,
        deliveries: p.deliveries,
    }
}

impl<B: NativeBackend> Native<B> {
    pub fn visit_xinfo_stream_full<T>(
        &self,
        key: &[u8],
        count: usize,
        render: impl FnOnce(StreamFullInfo<'_, '_>) -> io::Result<T>,
    ) -> io::Result<T> {
        self.visit_xinfo_stream_full_with_budget(key, count, None, render)
    }

    pub fn visit_xinfo_stream_full_with_budget<T>(
        &self,
        key: &[u8],
        count: usize,
        work: Option<usize>,
        render: impl FnOnce(StreamFullInfo<'_, '_>) -> io::Result<T>,
    ) -> io::Result<T> {
        self.0.native_read(key, |v| {
            let (meta, records) = open(Some(v.ok_or_else(no_key)?))?;
            let mut remaining = info_work(work, records.count)?;
            let first = first_id(records)?;
            let raw_groups = split(v)?.1;
            let directory = match &mut remaining {
                Some(work) => open_directory_with_remaining(raw_groups, work)?,
                None => open_directory(raw_groups)?,
            };
            let view = StreamRecords::seek(
                records,
                ((0, 0), false),
                ((u64::MAX, u64::MAX), false),
                Some(count),
            )?;
            let (base, registry) = nodes::split(records.data)?;
            let node_info = nodes::stats(nodes::split(base)?.1)?;
            let producer = producer_info(registry, remaining)?;
            render(StreamFullInfo {
                nodes: node_info,
                producer,
                length: records.count,
                entries_added: meta.added,
                last_generated: display(meta.last),
                max_deleted: display(meta.max_deleted),
                first_id: display(first),
                records: view,
                groups: StreamFullGroups {
                    iter: directory.iter(),
                    meta,
                    length: records.count,
                    first,
                },
            })
        })?
    }
}
