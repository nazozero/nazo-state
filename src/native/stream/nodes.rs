//! Logical node boundaries used by approximate stream trimming. Stream fields
//! stay in the native packed records. Only the metadata needed to reproduce
//! Redis's default listpack split decisions is stored here.
use super::*;

const NODE_ENTRIES: u8 = 100;
const NODE_BYTES: usize = 4096;

#[derive(Clone, Copy)]
pub(super) struct Node<'a> {
    first: Id,
    leaf: u8,
    pub last: Id,
    total: u8,
    pub live: u8,
    bytes: u32,
    names: &'a [u8],
}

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
    fn decode(input: &mut &'a [u8]) -> io::Result<Self> {
        let size = u32::from_le_bytes(take_array(input)?);
        let (mut body, rest) = input.split_at_checked(size as usize).ok_or_else(corrupt)?;
        *input = rest;
        if u32::from_le_bytes(take_array(input)?) != size {
            return Err(corrupt());
        }
        let first = read_id(&mut body)?;
        let last = read_id(&mut body)?;
        let [total, live, leaf] = take_array(&mut body)?;
        if leaf > 15 || live == 0 || live > total || total > NODE_ENTRIES || first > last {
            return Err(corrupt());
        }
        Ok(Self {
            first,
            last,
            total,
            live,
            leaf,
            bytes: u32::from_le_bytes(take_array(&mut body)?),
            names: body,
        })
    }
    fn write(self, out: &mut Vec<u8>) -> io::Result<()> {
        let size =
            u32::try_from(39 + self.names.len()).map_err(|_| invalid("stream node too large"))?;
        out.extend(size.to_le_bytes());
        push_id(out, self.first);
        push_id(out, self.last);
        out.extend([self.total, self.live, self.leaf]);
        out.extend(self.bytes.to_le_bytes());
        out.extend_from_slice(self.names);
        out.extend(size.to_le_bytes());
        Ok(())
    }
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
) -> io::Result<()> {
    let start = out.len();
    let payload: usize = fields.iter().map(|(k, v)| k.len() + v.len()).sum();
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
        if tail.total < NODE_ENTRIES && tail.bytes as usize + payload < NODE_BYTES {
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
    let mut names = Vec::new();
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
                bytes: u32::try_from(header).map_err(|_| invalid("stream node too large"))?,
                names: &names,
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
    node.bytes =
        u32::try_from(node.bytes as usize + width).map_err(|_| invalid("stream node too large"))?;
    node.total += 1;
    node.live += 1;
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
