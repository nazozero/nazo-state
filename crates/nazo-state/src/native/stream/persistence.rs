//! Portable Stream snapshot rows. Live records borrow the packed value during
//! export. Import builds a complete value before publication by the caller.
use super::{
    BTreeSet, HEADER, Pack, StreamMeta, VecDeque, append, corrupt, groups, idempotency, invalid,
    io, nodes, open, push_id, stream_header,
};
use std::{borrow::Cow, collections::BTreeMap};

pub type StreamId = (u64, u64);

pub type Fields<'a> = Vec<(Cow<'a, [u8]>, Cow<'a, [u8]>)>;

pub struct Entry<'a> {
    pub id: StreamId,
    pub fields: Fields<'a>,
    pub deleted: bool,
}

pub struct Node<'a> {
    pub master: StreamId,
    pub names: Vec<Cow<'a, [u8]>>,
    pub entries: Vec<Entry<'a>>,
    pub encoded_bytes: usize,
}

pub struct Pending {
    pub id: StreamId,
    pub owner: Option<Vec<u8>>,
    pub delivered_at: u64,
    pub deliveries: u64,
    pub order: u64,
}

pub struct Consumer {
    pub name: Vec<u8>,
    pub seen_at: u64,
    pub active_at: Option<u64>,
}

pub struct Group {
    pub name: Vec<u8>,
    pub last: StreamId,
    pub entries_read: Option<u64>,
    pub pending: Vec<Pending>,
    pub consumers: Vec<Consumer>,
}

pub struct Producer<'a> {
    pub name: Cow<'a, [u8]>,
    pub entries: Vec<(Cow<'a, [u8]>, StreamId)>,
}

pub struct Image<'a> {
    pub nodes: Vec<Node<'a>>,
    pub groups: Vec<Group>,
    pub last: StreamId,
    pub max_deleted: StreamId,
    pub entries_added: u64,
    pub duration: u64,
    pub max_size: usize,
    pub producers: Vec<Producer<'a>>,
    pub iids_added: u64,
    pub iids_duplicates: u64,
}

impl Default for Image<'_> {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            groups: Vec::new(),
            last: (0, 0),
            max_deleted: (0, 0),
            entries_added: 0,
            duration: 100,
            max_size: 100,
            producers: Vec::new(),
            iids_added: 0,
            iids_duplicates: 0,
        }
    }
}

fn charge<const BOUNDED: bool>(remaining: &mut usize, n: usize) -> io::Result<()> {
    if BOUNDED {
        *remaining = remaining
            .checked_sub(n)
            .ok_or_else(|| invalid("ERR script stream snapshot exceeds work budget"))?;
    }
    Ok(())
}
fn entry<'a, const BOUNDED: bool>(
    records: &mut Pack<'a>,
    deleted: bool,
    remaining: &mut usize,
) -> io::Result<Entry<'a>> {
    let (id, fields) = groups::next_fields(records)?;
    charge::<BOUNDED>(remaining, fields.len())?;
    let fields = fields
        .map(|pair| pair.map(|(name, value)| (Cow::Borrowed(name), Cow::Borrowed(value))))
        .collect::<io::Result<_>>()?;
    Ok(Entry {
        id,
        fields,
        deleted,
    })
}

pub fn read(value: &[u8], now: u64) -> io::Result<Image<'_>> {
    read_impl::<false>(value, now, &mut 0)
}
pub fn read_with_work(value: &[u8], now: u64, work: Option<usize>) -> io::Result<Image<'_>> {
    match work {
        None => read(value, now),
        Some(mut work) => read_impl::<true>(value, now, &mut work),
    }
}
fn read_impl<'a, const BOUNDED: bool>(
    value: &'a [u8],
    now: u64,
    remaining: &mut usize,
) -> io::Result<Image<'a>> {
    let (meta, mut records) = open(Some(value))?;
    let (base, registry) = nodes::split(records.data)?;
    let (body, mut layout) = nodes::split(base)?;
    records.data = body;
    let mut output = Image {
        last: meta.last,
        max_deleted: meta.max_deleted,
        entries_added: meta.added,
        ..Default::default()
    };
    while !layout.is_empty() {
        let node = nodes::Node::decode(&mut layout)?;
        charge::<BOUNDED>(remaining, node.total.saturating_add(1))?;
        let mut names = Pack {
            count: 0,
            data: node.names,
        };
        let mut master_names = Vec::new();
        while !names.data.is_empty() {
            charge::<BOUNDED>(remaining, 1)?;
            master_names.push(Cow::Borrowed(names.one()?));
        }
        let mut entries = Vec::new();
        for _ in 0..node.live {
            let row = entry::<BOUNDED>(&mut records, false, remaining)?;
            if row.id < node.first || row.id > node.last {
                return Err(corrupt());
            }
            entries.push(row);
        }
        let tombstones = match node.tombstones {
            Cow::Borrowed(bytes) => bytes,
            Cow::Owned(_) => unreachable!("decoded node borrows the native value"),
        };
        let mut deleted = Pack {
            count: node.total - node.live,
            data: tombstones,
        };
        while deleted.count != 0 {
            entries.push(entry::<BOUNDED>(&mut deleted, true, remaining)?);
        }
        deleted.done()?;
        entries.sort_unstable_by_key(|row| row.id);
        output.nodes.push(Node {
            master: node.first,
            names: master_names,
            entries,
            encoded_bytes: node.bytes,
        });
    }
    records.done()?;
    let dir = groups::split(Some(value))?.1;
    let directory = if BOUNDED {
        groups::open_directory_with_remaining(dir, remaining)?
    } else {
        groups::open_directory(dir)?
    };
    for (name, state) in directory {
        output.groups.push(Group {
            name,
            last: state.last,
            entries_read: state.entries_read,
            pending: state
                .pending
                .into_iter()
                .map(|(id, pending)| Pending {
                    id,
                    owner: pending.consumer,
                    delivered_at: pending.at_ms,
                    deliveries: pending.deliveries,
                    order: pending.order,
                })
                .collect(),
            consumers: state
                .consumers
                .into_iter()
                .map(|(name, consumer)| Consumer {
                    name,
                    seen_at: consumer.seen,
                    active_at: consumer.active,
                })
                .collect(),
        });
    }
    let mut registry = if BOUNDED {
        idempotency::Registry::decode_with_remaining(registry, remaining)?
    } else {
        idempotency::Registry::decode(registry)?
    };
    registry.expire(now);
    output.duration = registry.duration;
    output.max_size = registry.max_size;
    output.iids_added = registry.added;
    output.iids_duplicates = registry.duplicates;
    output.producers = registry
        .producers
        .into_iter()
        .map(|(name, entries)| Producer {
            name: Cow::Borrowed(name),
            entries: entries
                .into_iter()
                .map(|(iid, id)| (Cow::Borrowed(iid), id))
                .collect(),
        })
        .collect();
    Ok(output)
}

fn write_entry(out: &mut Vec<u8>, row: &Entry<'_>) -> io::Result<()> {
    if row.fields.is_empty() {
        return Err(corrupt());
    }
    push_id(out, row.id);
    let at = out.len();
    out.extend([0; 4]);
    let count = u32::try_from(row.fields.len()).map_err(|_| corrupt())?;
    out.extend(count.to_le_bytes());
    for (name, value) in &row.fields {
        append(out, name)?;
        append(out, value)?;
    }
    let size = u32::try_from(out.len() - at - 4).map_err(|_| corrupt())?;
    out[at..at + 4].copy_from_slice(&size.to_le_bytes());
    Ok(())
}

fn branch_depth(left: StreamId, right: StreamId) -> u8 {
    let common = (left.0 ^ right.0).leading_zeros();
    let bits = if common == 64 {
        64 + (left.1 ^ right.1).leading_zeros()
    } else {
        common
    };
    (bits / 8 + 1).min(15) as u8
}

/// Native records and node geometry, before the trailing RDB metadata is available.
pub struct PackedNodes {
    out: Vec<u8>,
    length: usize,
    first: Option<StreamId>,
    last: Option<StreamId>,
}

/// Consume nodes with one node of lookahead for radix-tree branch depth.
/// Importers can release decoded fields before reading the rest of the stream.
pub fn pack_nodes<'a, N: std::borrow::Borrow<Node<'a>>>(
    input: impl IntoIterator<Item = io::Result<N>>,
) -> io::Result<PackedNodes> {
    let mut out = vec![0; HEADER];
    let mut layout = Vec::new();
    let mut length = 0usize;
    let mut first = None;
    let mut master = None;
    let mut previous = None;
    let mut nodes = input.into_iter().peekable();
    while let Some(row) = nodes.next() {
        let row = row?;
        let source = row.borrow();
        let live = source.entries.iter().filter(|row| !row.deleted).count();
        if live == 0
            || source
                .entries
                .first()
                .is_none_or(|row| row.id < source.master)
            || source
                .entries
                .windows(2)
                .any(|pair| pair[0].id >= pair[1].id)
            || previous.is_some_and(|id| id >= source.master)
        {
            return Err(corrupt());
        }
        length = length.checked_add(live).ok_or_else(corrupt)?;
        if first.is_none() {
            first = source
                .entries
                .iter()
                .find(|row| !row.deleted)
                .map(|row| row.id);
        }
        let mut names = Vec::new();
        for name in &source.names {
            append(&mut names, name)?;
        }
        let mut tombstones = Vec::new();
        let body_before = out.len();
        for row in &source.entries {
            if row.deleted {
                write_entry(&mut tombstones, row)?;
            } else {
                write_entry(&mut out, row)?;
            }
        }
        let body_bytes = out.len() - body_before;
        let mut leaf = master.map_or(0, |prior| branch_depth(prior, source.master));
        if let Some(Ok(next)) = nodes.peek() {
            leaf = leaf.max(branch_depth(source.master, next.borrow().master));
        }
        master = Some(source.master);
        let last = source.entries.last().unwrap().id;
        nodes::Node {
            first: source.master,
            leaf,
            last,
            total: source.entries.len(),
            live,
            bytes: source.encoded_bytes,
            body_bytes,
            names: &names,
            tombstones: Cow::Owned(tombstones),
            removed: Default::default(),
        }
        .write(&mut layout)?;
        previous = Some(last);
    }
    let start = out.len();
    out.extend_from_slice(&layout);
    nodes::finish(&mut out, start)?;
    Ok(PackedNodes {
        out,
        length,
        first,
        last: previous,
    })
}

pub fn write(image: &Image<'_>, now: u64) -> io::Result<Vec<u8>> {
    pack_nodes(image.nodes.iter().map(Ok))?.finish(image, now)
}

impl PackedNodes {
    pub fn live_count(&self) -> usize {
        self.length
    }

    pub fn first_live(&self) -> Option<StreamId> {
        self.first
    }

    /// Complete a streamed import. The image supplies metadata only.
    pub fn with_metadata(self, image: &Image<'_>, now: u64) -> io::Result<Vec<u8>> {
        if !image.nodes.is_empty() {
            return Err(corrupt());
        }
        self.finish(image, now)
    }

    fn finish(self, image: &Image<'_>, now: u64) -> io::Result<Vec<u8>> {
        let Self {
            mut out,
            length,
            last,
            ..
        } = self;
        if last.is_some_and(|id| id > image.last) {
            return Err(corrupt());
        }
        if image.entries_added < length as u64
            || image.entries_added > i64::MAX as u64
            || image.max_deleted > image.last
            || !(1..=86400).contains(&image.duration)
            || !(1..=10000).contains(&image.max_size)
        {
            return Err(corrupt());
        }
        let meta = StreamMeta {
            last: image.last,
            max_deleted: image.max_deleted,
            added: image.entries_added,
        };
        out[..HEADER].copy_from_slice(&stream_header(length, meta, 0)?);
        let expired_before = now.saturating_sub(image.duration * 1000);
        let mut registry = idempotency::Registry {
            duration: image.duration,
            max_size: image.max_size,
            added: image.iids_added,
            duplicates: image.iids_duplicates,
            producers: BTreeMap::new(),
        };
        for producer in &image.producers {
            if producer.name.is_empty() {
                return Err(corrupt());
            }
            let mut seen = BTreeSet::new();
            let mut entries = VecDeque::new();
            for (iid, id) in &producer.entries {
                if iid.is_empty() {
                    return Err(corrupt());
                }
                if id.0 > expired_before && seen.insert(iid.as_ref()) {
                    entries.push_back((iid.as_ref(), *id));
                }
            }
            if !entries.is_empty()
                && registry
                    .producers
                    .insert(producer.name.as_ref(), entries)
                    .is_some()
            {
                return Err(corrupt());
            }
        }
        registry.encode(&mut out)?;
        let mut groups = groups::Groups::new();
        for source in &image.groups {
            let mut group = groups::Group {
                last: source.last,
                entries_read: source.entries_read,
                ..Default::default()
            };
            if source
                .entries_read
                .is_some_and(|read| read > image.entries_added)
            {
                return Err(corrupt());
            }
            for consumer in &source.consumers {
                if group
                    .consumers
                    .insert(
                        consumer.name.clone(),
                        groups::Consumer {
                            seen: consumer.seen_at,
                            active: consumer.active_at,
                        },
                    )
                    .is_some()
                {
                    return Err(corrupt());
                }
            }
            for pending in &source.pending {
                if pending
                    .owner
                    .as_ref()
                    .is_some_and(|owner| !group.consumers.contains_key(owner))
                    || pending.owner.is_none() && pending.delivered_at != 0
                {
                    return Err(corrupt());
                }
                group.next_order = group
                    .next_order
                    .max(pending.order.checked_add(1).ok_or_else(corrupt)?);
                if group
                    .pending
                    .insert(
                        pending.id,
                        groups::Pending {
                            consumer: pending.owner.clone(),
                            order: pending.order,
                            at_ms: pending.delivered_at,
                            deliveries: pending.deliveries,
                        },
                    )
                    .is_some()
                {
                    return Err(corrupt());
                }
            }
            if groups.insert(source.name.clone(), group).is_some() {
                return Err(corrupt());
            }
        }
        groups::suffix(&mut out, &groups::encode_directory(&groups)?);
        Ok(out)
    }
}
