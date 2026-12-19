//! Stream node boundaries and deleted records preserve approximate trimming and
//! RDB append geometry. Live fields stay in the native packed record sequence.
use super::{Id, Pack, StreamConfig, append, corrupt, invalid, io, push_id, read_id, take_array};
use std::borrow::Cow;

pub(super) struct Node<'a> {
    pub first: Id,
    pub leaf: u8,
    pub last: Id,
    pub total: usize,
    pub live: usize,
    pub bytes: usize,
    pub body_bytes: usize,
    pub names: &'a [u8],
    pub tombstones: Cow<'a, [u8]>,
    pub removed: smallvec::SmallVec<[&'a [u8]; 2]>,
}

#[derive(Clone, Copy)]
pub(super) struct NodeSpan {
    pub pos: usize,
    pub next_pos: usize,
    pub first: Id,
    pub last: Id,
    pub live: usize,
    pub body_bytes: usize,
}

const NODE_HEADER_BYTES: usize = 69;

fn int_width(value: i64) -> usize {
    match value {
        0..=127 => 2,
        -4096..=4095 => 3,
        -32768..=32767 => 4,
        -8388608..=8388607 => 5,
        -2147483648..=2147483647 => 6,
        _ => 10,
    }
}

fn packed_width(bytes: &[u8]) -> usize {
    // listpack converts only canonical signed decimal strings to integers.
    if bytes.len() <= 20
        && let Ok(s) = std::str::from_utf8(bytes)
        && let Ok(v) = s.parse::<i64>()
        && !s.starts_with('+')
        && (s == "0" || !s.starts_with('0') && !s.starts_with("-0"))
    {
        return int_width(v);
    }
    let size = bytes.len()
        + if bytes.len() < 64 {
            1
        } else if bytes.len() < 4096 {
            2
        } else {
            5
        };
    size + match size {
        0..=127 => 1,
        128..=16382 => 2,
        16383..=2097150 => 3,
        2097151..=268435454 => 4,
        _ => 5,
    }
}

pub(super) fn split(data: &[u8]) -> io::Result<(&[u8], &[u8])> {
    if data.is_empty() {
        return Ok((&[], &[]));
    }
    let (data, len) = data.split_last_chunk::<4>().ok_or_else(corrupt)?;
    let offset = data
        .len()
        .checked_sub(u32::from_le_bytes(*len) as usize)
        .ok_or_else(corrupt)?;
    Ok(data.split_at(offset))
}

impl<'a> Node<'a> {
    pub(super) fn decode(input: &mut &'a [u8]) -> io::Result<Self> {
        let size = u32::from_le_bytes(take_array(input)?);
        let (mut body, rest) = input.split_at_checked(size as usize).ok_or_else(corrupt)?;
        *input = rest;
        if u32::from_le_bytes(take_array(input)?) != size {
            return Err(corrupt());
        }
        let first = read_id(&mut body)?;
        let last = read_id(&mut body)?;
        let total =
            usize::try_from(u64::from_le_bytes(take_array(&mut body)?)).map_err(|_| corrupt())?;
        let live =
            usize::try_from(u64::from_le_bytes(take_array(&mut body)?)).map_err(|_| corrupt())?;
        let [leaf] = take_array(&mut body)?;
        let bytes =
            usize::try_from(u64::from_le_bytes(take_array(&mut body)?)).map_err(|_| corrupt())?;
        let body_bytes =
            usize::try_from(u64::from_le_bytes(take_array(&mut body)?)).map_err(|_| corrupt())?;
        let name_bytes = u32::from_le_bytes(take_array(&mut body)?) as usize;
        let (names, tombstones) = body.split_at_checked(name_bytes).ok_or_else(corrupt)?;
        if leaf > 15
            || live == 0
            || live > total
            || first > last
            || total - live > tombstones.len() / 24
        {
            return Err(corrupt());
        }
        Ok(Self {
            first,
            last,
            total,
            live,
            leaf,
            bytes,
            body_bytes,
            names,
            tombstones: Cow::Borrowed(tombstones),
            removed: Default::default(),
        })
    }
    pub(super) fn write(&self, out: &mut Vec<u8>) -> io::Result<()> {
        let removed_bytes = self
            .removed
            .iter()
            .map(|record| record.len())
            .sum::<usize>();
        let size = u32::try_from(
            NODE_HEADER_BYTES + self.names.len() + self.tombstones.len() + removed_bytes,
        )
        .map_err(|_| invalid("stream node too large"))?;
        let name_bytes =
            u32::try_from(self.names.len()).map_err(|_| invalid("stream node too large"))?;
        out.extend(size.to_le_bytes());
        push_id(out, self.first);
        push_id(out, self.last);
        out.extend((self.total as u64).to_le_bytes());
        out.extend((self.live as u64).to_le_bytes());
        out.push(self.leaf);
        out.extend((self.bytes as u64).to_le_bytes());
        out.extend((self.body_bytes as u64).to_le_bytes());
        out.extend(name_bytes.to_le_bytes());
        out.extend_from_slice(self.names);
        out.extend_from_slice(&self.tombstones);
        for record in &self.removed {
            out.extend_from_slice(record);
        }
        out.extend(size.to_le_bytes());
        Ok(())
    }

    pub(super) fn remove(&mut self, record: &'a [u8]) -> io::Result<()> {
        let before = int_width(self.live as i64) + int_width((self.total - self.live) as i64);
        self.live = self.live.checked_sub(1).ok_or_else(corrupt)?;
        self.body_bytes = self
            .body_bytes
            .checked_sub(record.len())
            .ok_or_else(corrupt)?;
        let after = int_width(self.live as i64) + int_width((self.total - self.live) as i64);
        self.bytes = self
            .bytes
            .checked_sub(before)
            .and_then(|n| n.checked_add(after))
            .ok_or_else(corrupt)?;
        self.removed.push(record);
        Ok(())
    }
}

#[inline]
fn read_span_at(layout: &[u8], pos: usize, size: usize) -> io::Result<NodeSpan> {
    if size < NODE_HEADER_BYTES {
        return Err(corrupt());
    }
    let next_pos = pos
        .checked_add(8)
        .and_then(|n| n.checked_add(size))
        .filter(|&end| end <= layout.len())
        .ok_or_else(corrupt)?;
    let trailer = u32::from_le_bytes(layout[next_pos - 4..next_pos].try_into().unwrap()) as usize;
    if trailer != size {
        return Err(corrupt());
    }
    let first = (
        u64::from_le_bytes(layout[pos + 4..pos + 12].try_into().unwrap()),
        u64::from_le_bytes(layout[pos + 12..pos + 20].try_into().unwrap()),
    );
    let last = (
        u64::from_le_bytes(layout[pos + 20..pos + 28].try_into().unwrap()),
        u64::from_le_bytes(layout[pos + 28..pos + 36].try_into().unwrap()),
    );
    let live = usize::try_from(u64::from_le_bytes(
        layout[pos + 44..pos + 52].try_into().unwrap(),
    ))
    .map_err(|_| corrupt())?;
    let body_bytes = usize::try_from(u64::from_le_bytes(
        layout[pos + 61..pos + 69].try_into().unwrap(),
    ))
    .map_err(|_| corrupt())?;
    if live == 0 || first > last {
        return Err(corrupt());
    }
    Ok(NodeSpan {
        pos,
        next_pos,
        first,
        last,
        live,
        body_bytes,
    })
}

#[inline]
pub(super) fn peek_forward(layout: &[u8], pos: usize) -> io::Result<NodeSpan> {
    let size_bytes: [u8; 4] = layout
        .get(pos..pos + 4)
        .ok_or_else(corrupt)?
        .try_into()
        .unwrap();
    let size = u32::from_le_bytes(size_bytes) as usize;
    read_span_at(layout, pos, size)
}

#[inline]
pub(super) fn peek_backward(layout: &[u8], end: usize) -> io::Result<NodeSpan> {
    if end < 8 || end > layout.len() {
        return Err(corrupt());
    }
    let size = u32::from_le_bytes(layout[end - 4..end].try_into().unwrap()) as usize;
    let pos = end
        .checked_sub(size.checked_add(8).ok_or_else(corrupt)?)
        .ok_or_else(corrupt)?;
    let lead = u32::from_le_bytes(layout[pos..pos + 4].try_into().unwrap()) as usize;
    if lead != size {
        return Err(corrupt());
    }
    read_span_at(layout, pos, size)
}

#[inline]
pub(super) fn peek_last(layout: &[u8]) -> io::Result<Option<NodeSpan>> {
    if layout.is_empty() {
        return Ok(None);
    }
    peek_backward(layout, layout.len()).map(Some)
}

/// Skip all leading nodes whose `last` is strictly before `(lo, exclude)`.
/// Returns `(body_byte_offset, skipped_live_entries)`.
pub(super) fn seek_offset(
    layout: &[u8],
    body_len: usize,
    lo: Id,
    exclude: bool,
) -> io::Result<(usize, usize)> {
    let mut pos = 0;
    let mut body_offset = 0usize;
    let mut skipped = 0usize;
    while pos < layout.len() {
        let span = peek_forward(layout, pos)?;
        if span.last < lo || (exclude && span.last == lo) {
            body_offset = body_offset
                .checked_add(span.body_bytes)
                .filter(|&off| off <= body_len)
                .ok_or_else(corrupt)?;
            skipped = skipped.checked_add(span.live).ok_or_else(corrupt)?;
            pos = span.next_pos;
        } else {
            break;
        }
    }
    Ok((body_offset, skipped))
}

pub(super) fn decode(mut bytes: &[u8]) -> io::Result<Vec<Node<'_>>> {
    let mut nodes = Vec::new();
    while !bytes.is_empty() {
        nodes.push(Node::decode(&mut bytes)?);
    }
    Ok(nodes)
}

pub(super) fn finish(out: &mut Vec<u8>, start: usize) -> io::Result<()> {
    let size =
        u32::try_from(out.len() - start).map_err(|_| invalid("stream node directory too large"))?;
    out.extend(size.to_le_bytes());
    Ok(())
}

pub(super) fn append_node(
    out: &mut Vec<u8>,
    directory: &[u8],
    id: Id,
    fields: &[(&[u8], &[u8])],
    config: StreamConfig,
    payload: usize,
    record_bytes: usize,
) -> io::Result<()> {
    let start = out.len();
    let max_bytes = match config.node_max_bytes {
        0 => 1 << 30,
        bytes => bytes.min(1 << 30) as usize,
    };
    let mut names = Vec::new();
    let mut prior = directory;
    let mut node = None;
    let mut prior_tail = None;
    let mut leaf = 0;
    if !directory.is_empty() {
        let (_, tail) = directory.split_last_chunk::<4>().ok_or_else(corrupt)?;
        let offset = directory
            .len()
            .checked_sub(u32::from_le_bytes(*tail) as usize + 8)
            .ok_or_else(corrupt)?;
        let mut encoded = &directory[offset..];
        let mut tail = Node::decode(&mut encoded)?;
        if !encoded.is_empty() {
            return Err(corrupt());
        }
        if (config.node_max_entries == 0 || (tail.total as u64) < config.node_max_entries)
            && tail.bytes.saturating_add(payload) < max_bytes
        {
            node = Some(tail);
            prior = &directory[..offset];
        } else {
            let common = (id.0 ^ tail.first.0).leading_zeros();
            let bits = if common == 64 {
                64 + (id.1 ^ tail.first.1).leading_zeros()
            } else {
                common
            };
            let branch = (bits / 8).min(15) as u8;
            leaf = branch.saturating_add(1).min(15);
            if branch >= tail.leaf && tail.leaf != leaf {
                tail.leaf = leaf;
                prior_tail = Some(tail);
                prior = &directory[..offset];
            }
        }
    }
    out.extend_from_slice(prior);
    if let Some(t) = prior_tail {
        t.write(out)?;
    }
    let (mut node, same) = if let Some(node) = node {
        let mut packed = Pack {
            count: fields.len(),
            data: node.names,
        };
        let mut same = true;
        for (name, _) in fields {
            if packed.data.is_empty() || packed.one()? != *name {
                same = false;
                break;
            }
        }
        (node, same && packed.data.is_empty())
    } else {
        let mut header =
            7 + int_width(1) + int_width(0) + int_width(fields.len() as i64) + int_width(0);
        for (name, _) in fields {
            append(&mut names, name)?;
            header += packed_width(name);
        }
        (
            Node {
                first: id,
                last: id,
                total: 0,
                live: 0,
                leaf,
                bytes: header,
                body_bytes: 0,
                names: &names,
                tombstones: Cow::Borrowed(&[]),
                removed: Default::default(),
            },
            true,
        )
    };
    let mut width = int_width(0)
        + int_width(id.0.wrapping_sub(node.first.0) as i64)
        + int_width(id.1.wrapping_sub(node.first.1) as i64);
    if !same {
        width += int_width(fields.len() as i64);
    }
    for (k, v) in fields {
        if !same {
            width += packed_width(k);
        }
        width += packed_width(v);
    }
    width += int_width((3 + fields.len() + if same { 0 } else { fields.len() + 1 }) as i64);
    node.bytes = node
        .bytes
        .checked_add(width)
        .and_then(|n| n.checked_add(int_width((node.live + 1) as i64)))
        .and_then(|n| n.checked_sub(int_width(node.live as i64)))
        .ok_or_else(|| invalid("stream node too large"))?;
    node.total += 1;
    node.live += 1;
    node.body_bytes = node
        .body_bytes
        .checked_add(record_bytes)
        .ok_or_else(|| invalid("stream node too large"))?;
    node.last = id;
    node.write(out)?;
    finish(out, start)
}

pub(super) fn write_live(out: &mut Vec<u8>, nodes: &[Node<'_>]) -> io::Result<()> {
    let start = out.len();
    for node in nodes.iter().filter(|n| n.live != 0) {
        node.write(out)?;
    }
    finish(out, start)
}

pub(super) fn stats(directory: &[u8]) -> io::Result<(usize, usize)> {
    let keys: Vec<_> = decode(directory)?
        .into_iter()
        .map(|n| {
            let mut key = [0u8; 16];
            key[..8].copy_from_slice(&n.first.0.to_be_bytes());
            key[8..].copy_from_slice(&n.first.1.to_be_bytes());
            (key, usize::from(n.leaf))
        })
        .collect();
    fn count(keys: &[([u8; 16], usize)], at: usize) -> usize {
        if keys.is_empty() {
            return 1;
        }
        if keys.len() == 1 {
            return 1 + usize::from(at < keys[0].1);
        }
        let end = (at..16)
            .find(|&i| keys[0].0[i] != keys[keys.len() - 1].0[i])
            .unwrap_or(15);
        if end != at {
            return 1 + count(keys, end);
        }
        if at == 15 {
            return 1;
        }
        1 + keys
            .chunk_by(|a, b| a.0[at] == b.0[at])
            .map(|group| count(group, at + 1))
            .sum::<usize>()
    }
    Ok((keys.len(), count(&keys, 0)))
}
