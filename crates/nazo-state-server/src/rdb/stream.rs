//! Redis Stream listpacks, consumer groups, ordered NACKs and producer IDs.
use super::{len, length, listpack_typed, string, string_out, take};
use nazo_state::{
    Codec, DecimalI64,
    native::stream_snapshot::{
        self, Consumer, Entry, Group, Image, Node, Pending, Producer, StreamId,
    },
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io,
};

fn now() -> u64 {
    crate::engine::clock()
        .sample_at(crate::command_clock::now())
        .and_then(|(wall, _)| wall.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

fn raw_id(s: &mut &[u8]) -> Result<StreamId, String> {
    let bytes = take(s, 16)?;
    Ok((
        u64::from_be_bytes(bytes[..8].try_into().unwrap()),
        u64::from_be_bytes(bytes[8..].try_into().unwrap()),
    ))
}
fn id(s: &mut &[u8]) -> Result<StreamId, String> {
    Ok((length(s)? as u64, length(s)? as u64))
}
fn time(s: &mut &[u8]) -> Result<u64, String> {
    Ok(u64::from_le_bytes(take(s, 8)?.try_into().unwrap()))
}

struct Listpack<const BOUNDED: bool> {
    bytes: Vec<u8>,
    count: usize,
    max: usize,
}
impl<const BOUNDED: bool> Listpack<BOUNDED> {
    fn new(max: usize) -> io::Result<Self> {
        if BOUNDED && max < 7 {
            return Err(dump_budget());
        }
        Ok(Self {
            bytes: vec![0; 6],
            count: 0,
            max,
        })
    }
    fn back_size(size: usize) -> usize {
        match size {
            0..=127 => 1,
            128..=16382 => 2,
            16383..=2097150 => 3,
            2097151..=268435454 => 4,
            _ => 5,
        }
    }
    fn room(&self, payload: usize) -> io::Result<()> {
        if BOUNDED
            && self
                .bytes
                .len()
                .saturating_add(payload)
                .saturating_add(Self::back_size(payload))
                .saturating_add(1)
                > self.max
        {
            return Err(dump_budget());
        }
        Ok(())
    }
    fn back(&mut self, start: usize) {
        let size = self.bytes.len() - start;
        let count = Self::back_size(size);
        for position in (0..count).rev() {
            let part = ((size >> (position * 7)) & 127) as u8;
            self.bytes
                .push(part | if position == count - 1 { 0 } else { 128 });
        }
        self.count += 1;
    }
    fn integer(&mut self, value: i64) -> io::Result<()> {
        if BOUNDED {
            let size = match value {
                0..=127 => 1,
                -4096..=4095 => 2,
                -32768..=32767 => 3,
                -8388608..=8388607 => 4,
                -2147483648..=2147483647 => 5,
                _ => 9,
            };
            self.room(size)?;
        }
        let start = self.bytes.len();
        match value {
            0..=127 => self.bytes.push(value as u8),
            -4096..=4095 => {
                self.bytes.push(0xc0 | (((value as u16) >> 8) as u8 & 31));
                self.bytes.push(value as u8);
            }
            -32768..=32767 => {
                self.bytes.push(0xf1);
                self.bytes.extend_from_slice(&(value as i16).to_le_bytes());
            }
            -8388608..=8388607 => {
                self.bytes.push(0xf2);
                self.bytes
                    .extend_from_slice(&(value as i32).to_le_bytes()[..3]);
            }
            -2147483648..=2147483647 => {
                self.bytes.push(0xf3);
                self.bytes.extend_from_slice(&(value as i32).to_le_bytes());
            }
            _ => {
                self.bytes.push(0xf4);
                self.bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        self.back(start);
        Ok(())
    }
    fn value(&mut self, value: &[u8]) -> io::Result<()> {
        if let Ok(number) = DecimalI64::decode(value) {
            return self.integer(number);
        }
        if BOUNDED {
            let prefix = match value.len() {
                0..=63 => 1,
                64..=4095 => 2,
                _ => 5,
            };
            self.room(value.len().saturating_add(prefix))?;
        }
        let start = self.bytes.len();
        match value.len() {
            0..=63 => self.bytes.push(0x80 | value.len() as u8),
            64..=4095 => {
                self.bytes.push(0xe0 | (value.len() >> 8) as u8);
                self.bytes.push(value.len() as u8);
            }
            _ => {
                self.bytes.push(0xf0);
                self.bytes.extend_from_slice(
                    &u32::try_from(value.len())
                        .map_err(io::Error::other)?
                        .to_le_bytes(),
                );
            }
        }
        self.bytes.extend_from_slice(value);
        self.back(start);
        Ok(())
    }
    fn finish(mut self) -> io::Result<Vec<u8>> {
        self.bytes.push(255);
        let size = u32::try_from(self.bytes.len()).map_err(io::Error::other)?;
        self.bytes[..4].copy_from_slice(&size.to_le_bytes());
        self.bytes[4..6].copy_from_slice(&(self.count.min(u16::MAX as usize) as u16).to_le_bytes());
        Ok(self.bytes)
    }
}

fn node_out<const BOUNDED: bool>(node: &Node<'_>, max: usize) -> io::Result<Vec<u8>> {
    let mut output = Listpack::<BOUNDED>::new(max)?;
    let live = node.entries.iter().filter(|entry| !entry.deleted).count();
    output.integer(live as i64)?;
    output.integer((node.entries.len() - live) as i64)?;
    output.integer(node.names.len() as i64)?;
    for name in &node.names {
        output.value(name)?;
    }
    output.integer(0)?;
    for entry in &node.entries {
        let same = entry.fields.len() == node.names.len()
            && entry
                .fields
                .iter()
                .zip(&node.names)
                .all(|((name, _), master)| name == master);
        output.integer(i64::from(entry.deleted) | if same { 2 } else { 0 })?;
        output.integer(entry.id.0.wrapping_sub(node.master.0) as i64)?;
        output.integer(entry.id.1.wrapping_sub(node.master.1) as i64)?;
        if !same {
            output.integer(entry.fields.len() as i64)?;
        }
        for (name, value) in &entry.fields {
            if !same {
                output.value(name)?;
            }
            output.value(value)?;
        }
        output.integer(
            (if same {
                3 + entry.fields.len()
            } else {
                4 + 2 * entry.fields.len()
            }) as i64,
        )?;
    }
    output.finish()
}

fn dump_budget() -> io::Error {
    io::Error::other("script dump exceeds reply budget")
}
fn prefix_bytes(n: u64) -> usize {
    if n < 64 {
        1
    } else if n < 16384 {
        2
    } else if n <= u64::from(u32::MAX) {
        5
    } else {
        9
    }
}
struct Output<'a, const BOUNDED: bool> {
    bytes: &'a mut Vec<u8>,
    max: usize,
}
impl<const BOUNDED: bool> Output<'_, BOUNDED> {
    fn room(&self, n: usize) -> io::Result<()> {
        if BOUNDED && n > self.max.saturating_sub(self.bytes.len()) {
            return Err(dump_budget());
        }
        Ok(())
    }
    fn raw(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.room(bytes.len())?;
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
    fn len(&mut self, n: u64) -> io::Result<()> {
        self.room(prefix_bytes(n))?;
        len(self.bytes, n);
        Ok(())
    }
    fn string(&mut self, value: &[u8]) -> io::Result<()> {
        self.room(prefix_bytes(value.len() as u64).saturating_add(value.len()))?;
        string_out(self.bytes, value);
        Ok(())
    }
    fn id(&mut self, id: StreamId) -> io::Result<()> {
        self.len(id.0)?;
        self.len(id.1)
    }
    fn raw_id(&mut self, id: StreamId) -> io::Result<()> {
        self.raw(&id.0.to_be_bytes())?;
        self.raw(&id.1.to_be_bytes())
    }
}
pub(super) fn encode(
    value: &[u8],
    out: &mut Vec<u8>,
    budget: super::ObjectBudget,
) -> io::Result<()> {
    if budget.output == usize::MAX {
        encode_impl::<false>(value, out, budget)
    } else {
        encode_impl::<true>(value, out, budget)
    }
}
fn encode_impl<const BOUNDED: bool>(
    value: &[u8],
    bytes: &mut Vec<u8>,
    budget: super::ObjectBudget,
) -> io::Result<()> {
    let image = stream_snapshot::read_with_work(value, now(), budget.work)?;
    let mut out = Output::<BOUNDED> {
        bytes,
        max: budget.output,
    };
    out.raw(&[27])?;
    out.len(image.nodes.len() as u64)?;
    let mut length = 0;
    let mut first = None;
    for node in &image.nodes {
        let mut master = [0u8; 16];
        master[..8].copy_from_slice(&node.master.0.to_be_bytes());
        master[8..].copy_from_slice(&node.master.1.to_be_bytes());
        out.string(&master)?;
        let remaining = out.max.saturating_sub(out.bytes.len());
        out.string(&node_out::<BOUNDED>(node, remaining)?)?;
        for entry in &node.entries {
            if !entry.deleted {
                length += 1;
                first.get_or_insert(entry.id);
            }
        }
    }
    out.len(length)?;
    out.id(image.last)?;
    out.id(first.unwrap_or((0, 0)))?;
    out.id(image.max_deleted)?;
    out.len(image.entries_added)?;
    out.len(image.groups.len() as u64)?;
    for group in &image.groups {
        out.string(&group.name)?;
        out.id(group.last)?;
        out.len(group.entries_read.unwrap_or(u64::MAX))?;
        out.len(group.pending.len() as u64)?;
        for pending in &group.pending {
            out.raw_id(pending.id)?;
            out.raw(&pending.delivered_at.to_le_bytes())?;
            out.len(pending.deliveries)?;
        }
        let mut owners = BTreeMap::<&[u8], Vec<StreamId>>::new();
        for pending in &group.pending {
            if let Some(owner) = pending.owner.as_deref() {
                owners.entry(owner).or_default().push(pending.id);
            }
        }
        out.len(group.consumers.len() as u64)?;
        for consumer in &group.consumers {
            out.string(&consumer.name)?;
            out.raw(&consumer.seen_at.to_le_bytes())?;
            out.raw(&consumer.active_at.unwrap_or(u64::MAX).to_le_bytes())?;
            let owned = owners
                .get(consumer.name.as_slice())
                .map_or(&[][..], Vec::as_slice);
            out.len(owned.len() as u64)?;
            for id in owned {
                out.raw_id(*id)?;
            }
        }
        let mut nacked: Vec<_> = group
            .pending
            .iter()
            .filter(|pending| pending.owner.is_none())
            .collect();
        nacked.sort_unstable_by_key(|pending| pending.order);
        out.len(nacked.len() as u64)?;
        for pending in nacked {
            out.raw_id(pending.id)?;
        }
    }
    out.len(image.duration)?;
    out.len(image.max_size as u64)?;
    out.len(image.producers.len() as u64)?;
    for producer in &image.producers {
        out.string(&producer.name)?;
        out.len(producer.entries.len() as u64)?;
        for (token, id) in &producer.entries {
            out.string(token)?;
            out.id(*id)?;
        }
    }
    out.len(image.iids_added)?;
    out.len(image.iids_duplicates)?;
    Ok(())
}

struct Entries(std::vec::IntoIter<(Vec<u8>, bool)>);
impl Entries {
    fn integer(&mut self) -> Result<i64, String> {
        let (value, is_integer) = self.0.next().ok_or("truncated stream listpack")?;
        if !is_integer {
            return Err("noninteger stream listpack metadata".into());
        }
        DecimalI64::decode(&value).map_err(|error| error.to_string())
    }
    fn count(&mut self) -> Result<usize, String> {
        usize::try_from(self.integer()?).map_err(|_| "negative stream listpack count".into())
    }
    fn value(&mut self) -> Result<Cow<'static, [u8]>, String> {
        self.0
            .next()
            .map(|(value, _)| Cow::Owned(value))
            .ok_or_else(|| "truncated stream listpack field".into())
    }
}

fn node(master: StreamId, bytes: &[u8], version: u16) -> Result<Node<'static>, String> {
    let packed = listpack_typed(bytes, version)?;
    let encoded_bytes = packed.canonical_bytes;
    let mut values = Entries(packed.entries.into_iter());
    let live = values.count()?;
    let deleted = values.count()?;
    if live == 0 {
        return Err("empty stream listpack".into());
    }
    let fields = values.count()?;
    let mut names = Vec::new();
    for _ in 0..fields {
        names.push(values.value()?);
    }
    if values.integer()? != 0 {
        return Err("invalid stream master terminator".into());
    }
    let mut entries = Vec::new();
    let mut deleted_found = 0;
    while values.0.len() != 0 {
        let flags = values.integer()?;
        if !(0..=3).contains(&flags) {
            return Err("invalid stream entry flags".into());
        }
        let id = (
            master.0.wrapping_add(values.integer()? as u64),
            master.1.wrapping_add(values.integer()? as u64),
        );
        let same = flags & 2 != 0;
        let count = if same { names.len() } else { values.count()? };
        let mut fields = Vec::new();
        if same {
            for name in &names {
                fields.push((name.clone(), values.value()?));
            }
        } else {
            for _ in 0..count {
                fields.push((values.value()?, values.value()?));
            }
        }
        let expected = if same { 3 + count } else { 4 + 2 * count };
        if values.count()? != expected {
            return Err("invalid stream listpack entry length".into());
        }
        let deleted = flags & 1 != 0;
        deleted_found += usize::from(deleted);
        entries.push(Entry {
            id,
            fields,
            deleted,
        });
    }
    if deleted_found != deleted || entries.len() - deleted_found != live {
        return Err("stream listpack count mismatch".into());
    }
    Ok(Node {
        master,
        names,
        entries,
        encoded_bytes,
    })
}

fn estimated_entries(
    image: &Image<'_>,
    length: usize,
    last: StreamId,
    first: Option<StreamId>,
) -> Option<u64> {
    if image.entries_added == 0 || length == 0 && last <= image.last {
        return Some(image.entries_added);
    }
    if last == image.last {
        return Some(image.entries_added);
    }
    if last > image.last || length == 0 {
        return None;
    }
    let first = first?;
    if last > first {
        return None;
    }
    Some(image.entries_added.checked_sub(length as u64)? + u64::from(last == first))
}

fn group(
    op: u8,
    s: &mut &[u8],
    budget: &mut usize,
    image: &Image<'_>,
    nodes: &stream_snapshot::PackedNodes,
) -> Result<Group, String> {
    let name = string(s, budget)?;
    let last = id(s)?;
    let entries_read = if op >= 19 {
        let read = length(s)? as u64;
        (read != u64::MAX).then_some(read)
    } else {
        estimated_entries(image, nodes.live_count(), last, nodes.first_live())
    };
    let mut pending = Vec::new();
    let mut positions = BTreeMap::new();
    for _ in 0..length(s)? {
        let id = raw_id(s)?;
        let delivered_at = time(s)?;
        let deliveries = length(s)? as u64;
        if positions.insert(id, pending.len()).is_some() {
            return Err("duplicate stream pending entry".into());
        }
        pending.push(Pending {
            id,
            delivered_at,
            deliveries,
            owner: None,
            order: 0,
        });
    }
    let mut consumers = Vec::new();
    for _ in 0..length(s)? {
        let name = string(s, budget)?;
        let seen_at = time(s)?;
        let active = if op >= 21 { time(s)? } else { seen_at };
        for _ in 0..length(s)? {
            let id = raw_id(s)?;
            let position = *positions.get(&id).ok_or("unknown consumer pending ID")?;
            let pending = &mut pending[position];
            if pending.owner.replace(name.clone()).is_some() {
                return Err("multiple owners of stream pending entry".into());
            }
        }
        consumers.push(Consumer {
            name,
            seen_at,
            active_at: (active != u64::MAX).then_some(active),
        });
    }
    let mut nacked = BTreeSet::new();
    let mut next = 0;
    if op >= 27 {
        for _ in 0..length(s)? {
            let id = raw_id(s)?;
            let position = *positions.get(&id).ok_or("unknown NACK-zone ID")?;
            let entry = &mut pending[position];
            if entry.owner.is_some() || !nacked.insert(id) {
                return Err("invalid NACK-zone entry".into());
            }
            entry.delivered_at = 0;
            entry.order = next;
            next += 1;
        }
    }
    let mut ordered: Vec<_> = pending
        .iter_mut()
        .filter(|entry| entry.owner.is_some())
        .collect();
    ordered.sort_unstable_by_key(|entry| (entry.delivered_at, entry.id));
    for entry in ordered {
        entry.order = next;
        next += 1;
    }
    if pending
        .iter()
        .any(|entry| entry.owner.is_none() && !nacked.contains(&entry.id))
    {
        return Err("unowned pending entry outside the NACK zone".into());
    }
    pending.sort_unstable_by_key(|entry| entry.id);
    Ok(Group {
        name,
        last,
        entries_read,
        pending,
        consumers,
    })
}

pub(super) fn decode(
    op: u8,
    s: &mut &[u8],
    budget: &mut usize,
    version: u16,
    config: nazo_state::native::StreamConfig,
) -> Result<Vec<u8>, String> {
    let mut image = Image {
        duration: config.idmp_duration,
        max_size: config.idmp_max_size,
        ..Image::default()
    };
    let count = length(s)?;
    let nodes = stream_snapshot::pack_nodes(
        (0..count)
            .map(|_| -> Result<_, String> {
                let master = string(s, budget)?;
                if master.len() != 16 {
                    return Err("invalid stream master ID length".into());
                }
                let master = raw_id(&mut master.as_slice())?;
                let bytes = string(s, budget)?;
                node(master, &bytes, version)
            })
            .map(|row| row.map_err(io::Error::other)),
    )
    .map_err(|e| e.to_string())?;
    let length_ = length(s)?;
    image.last = id(s)?;
    if op >= 19 {
        id(s)?;
        image.max_deleted = id(s)?;
        image.entries_added = length(s)? as u64;
    } else {
        image.entries_added = length_ as u64;
    }
    if nodes.live_count() != length_ {
        return Err("stream live entry count mismatch".into());
    }
    for _ in 0..length(s)? {
        image.groups.push(group(op, s, budget, &image, &nodes)?);
    }
    if op >= 26 {
        image.duration = length(s)? as u64;
        image.max_size = length(s)?;
        for _ in 0..length(s)? {
            let name = Cow::Owned(string(s, budget)?);
            let mut entries = Vec::new();
            for _ in 0..length(s)? {
                entries.push((Cow::Owned(string(s, budget)?), id(s)?));
            }
            image.producers.push(Producer { name, entries });
        }
        image.iids_added = length(s)? as u64;
        image.iids_duplicates = length(s)? as u64;
    }
    nodes
        .with_metadata(&image, now())
        .map_err(|error| error.to_string())
}
