//! The immutable image has a node-offset directory for graph traversal and a
//! sorted member directory for binary lookup without deserializing the set.
use super::{Embedding, Encoding, MAX_SET_BYTES, VECTOR, corrupt, invalid};
use crate::native::packed::{Pack, append, header, take_array};
use std::{
    borrow::Cow,
    cmp::Reverse,
    collections::{BinaryHeap, HashSet},
    io,
};

pub(super) fn u32_at(bytes: &[u8], i: usize) -> io::Result<usize> {
    bytes
        .get(i * 4..i * 4 + 4)
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes)
        .map(|v| v as usize)
        .ok_or_else(corrupt)
}
fn num(data: &mut &[u8]) -> io::Result<usize> {
    Ok(u32::from_le_bytes(take_array(data)?) as usize)
}
fn part<'a>(data: &mut &'a [u8], len: usize) -> io::Result<&'a [u8]> {
    let (a, b) = data.split_at_checked(len).ok_or_else(corrupt)?;
    *data = b;
    Ok(a)
}

#[derive(Clone, Copy)]
pub(super) struct Config {
    pub dim: usize,
    pub input_dim: usize,
    pub enc: Encoding,
    pub metric: super::GraphMetric,
    pub m: usize,
    pub uid: u64,
    pub serial: u64,
    pub entry: usize,
    pub max_level: usize,
    pub attrs: usize,
}

impl Config {
    pub(super) fn rank(self, a: &Embedding<'_>, b: &Embedding<'_>) -> u32 {
        match self.metric {
            super::GraphMetric::Cosine => {
                let score = -self.enc.distance(self.dim, a, b);
                let bits = score.to_bits();
                if score.is_sign_negative() {
                    !bits
                } else {
                    bits ^ (1 << 31)
                }
            }
            metric => {
                // FT graph vectors use FP32. Recover the coordinates for the
                // metric while preserving order for negative inner products.
                let raw = a
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(b.data.as_chunks::<4>().0)
                    .map(|(&x, &y)| (f32::from_le_bytes(x) * a.l2, f32::from_le_bytes(y) * b.l2));
                let score = if metric == super::GraphMetric::L2 {
                    -raw.map(|(x, y)| (x - y) * (x - y)).sum::<f32>()
                } else {
                    raw.map(|(x, y)| x * y).sum()
                };
                let bits = score.to_bits();
                if score.is_sign_negative() {
                    !bits
                } else {
                    bits ^ (1 << 31)
                }
            }
        }
    }
}

pub(super) struct View<'a> {
    pub config: Config,
    pub count: usize,
    pub projection: Option<&'a [u8]>,
    node_ids: &'a [u8],
    offsets: &'a [u8],
    sorted: &'a [u8],
    body: &'a [u8],
}

pub(super) struct Row<'a> {
    pub member: &'a [u8],
    pub attr: Option<&'a [u8]>,
    pub embedding: Embedding<'a>,
    pub level: usize,
    pub links: &'a [u8],
}
impl<'a> Row<'a> {
    pub fn neighbors(&self, level: usize) -> io::Result<&'a [[u8; 4]]> {
        let mut data = self.links;
        for layer in 0..=self.level {
            let n = num(&mut data)?;
            let bytes = part(&mut data, n * 4)?;
            if layer == level {
                return Ok(bytes.as_chunks::<4>().0);
            }
        }
        Err(corrupt())
    }
}

pub(super) struct SearchWork {
    pub visits: usize,
    pub units: usize,
    pub bytes: usize,
}
impl SearchWork {
    pub fn charge(&mut self, visits: usize, units: usize, bytes: usize) -> io::Result<()> {
        let error = || crate::resource_limit("vector search exceeds work budget");
        self.visits = self.visits.checked_sub(visits).ok_or_else(error)?;
        self.units = self.units.checked_sub(units).ok_or_else(error)?;
        self.bytes = self.bytes.checked_sub(bytes).ok_or_else(error)?;
        Ok(())
    }
}
impl<'a> View<'a> {
    pub fn open(value: &'a [u8]) -> io::Result<Self> {
        let pack = Pack::open(Some(value), VECTOR)?;
        let count = pack.count;
        let mut d = pack.data;
        let dim = num(&mut d)?;
        let input_dim = num(&mut d)?;
        let enc = Encoding::from_byte(take_array::<1>(&mut d)?[0])?;
        let format = take_array::<1>(&mut d)?[0];
        let metric = match format {
            0x80 => super::GraphMetric::Cosine,
            0x81 => super::GraphMetric::L2,
            0x82 => super::GraphMetric::Ip,
            _ => return Err(corrupt()),
        };
        let m = num(&mut d)?;
        let uid = u64::from_le_bytes(take_array(&mut d)?);
        let serial = u64::from_le_bytes(take_array(&mut d)?);
        let entry = num(&mut d)?;
        let max_level = num(&mut d)?;
        let attrs = num(&mut d)?;
        if (count != 0 && entry >= count)
            || (count == 0 && (entry != 0 || max_level != 0))
            || !(1..=super::MAX_VECTOR_DIMENSIONS).contains(&dim)
            || max_level > 31
            || !(4..=4096).contains(&m)
            || value.len() > MAX_SET_BYTES
        {
            return Err(corrupt());
        }
        let (projection, node_ids) = {
            let size = num(&mut d)?;
            let projection = part(&mut d, size)?;
            if size != 0
                && (input_dim == 0
                    || input_dim > super::MAX_VECTOR_DIMENSIONS
                    || dim > input_dim
                    || input_dim.checked_mul(dim).and_then(|n| n.checked_mul(4)) != Some(size))
            {
                return Err(corrupt());
            }
            (
                (!projection.is_empty()).then_some(projection),
                part(&mut d, count.checked_mul(8).ok_or_else(corrupt)?)?,
            )
        };
        let offsets = part(&mut d, count * 4)?;
        let sorted = part(&mut d, count * 4)?;
        Ok(Self {
            config: Config {
                dim,
                input_dim,
                enc,
                metric,
                m,
                uid,
                serial,
                entry,
                max_level,
                attrs,
            },
            count,
            projection,
            node_ids,
            offsets,
            sorted,
            body: d,
        })
    }

    pub fn node_id(&self, id: usize) -> io::Result<u64> {
        if id >= self.count {
            return Err(corrupt());
        }
        Ok(u64::from_le_bytes(
            self.node_ids[id * 8..id * 8 + 8].try_into().unwrap(),
        ))
    }

    pub fn project(&self, values: &[f32]) -> Vec<f32> {
        super::encoding::project_with(values, self.config.dim, self.projection)
    }

    fn raw_row(&self, id: usize) -> io::Result<&'a [u8]> {
        if id >= self.count {
            return Err(corrupt());
        }
        let start = u32_at(self.offsets, id)?;
        let end = if id + 1 == self.count {
            self.body.len()
        } else {
            u32_at(self.offsets, id + 1)?
        };
        self.body.get(start..end).ok_or_else(corrupt)
    }

    pub fn row(&self, id: usize) -> io::Result<Row<'a>> {
        let mut d = self.raw_row(id)?;
        let size = num(&mut d)?;
        let member = part(&mut d, size)?;
        let attr_size = num(&mut d)?;
        let attr = if attr_size == u32::MAX as usize {
            None
        } else {
            Some(part(&mut d, attr_size)?)
        };
        let l2 = f32::from_le_bytes(take_array(&mut d)?);
        let range = f32::from_le_bytes(take_array(&mut d)?);
        let coords = part(&mut d, self.config.enc.bytes(self.config.dim))?;
        let level = take_array::<1>(&mut d)?[0] as usize;
        if level > self.config.max_level {
            return Err(corrupt());
        }
        Ok(Row {
            member,
            attr,
            embedding: Embedding {
                l2,
                range,
                data: Cow::Borrowed(coords),
            },
            level,
            links: d,
        })
    }

    pub fn sorted_id(&self, i: usize) -> io::Result<usize> {
        u32_at(self.sorted, i)
    }

    pub fn find(&self, member: &[u8]) -> io::Result<Option<usize>> {
        let (mut a, mut b) = (0, self.count);
        while a < b {
            let mid = a + (b - a) / 2;
            let id = self.sorted_id(mid)?;
            match self.row(id)?.member.cmp(member) {
                std::cmp::Ordering::Equal => return Ok(Some(id)),
                std::cmp::Ordering::Greater => b = mid,
                std::cmp::Ordering::Less => a = mid + 1,
            }
        }
        Ok(None)
    }

    fn score(&self, id: usize, query: &Embedding<'_>) -> io::Result<u32> {
        let row = self.row(id)?;
        Ok(self.config.rank(query, &row.embedding))
    }

    /// Best-first search inside one HNSW layer. The rank kernel maps
    /// each metric into an unsigned, higher-is-better ordering.
    pub fn search(
        &self,
        query: &Embedding<'_>,
        entry: usize,
        level: usize,
        ef: usize,
    ) -> io::Result<Vec<(u32, usize)>> {
        self.search_layer(query, entry, level, ef, None, |_| Ok(true))
    }

    /// A filtered search can expand a rejected node to find an accepted
    /// neighbor. FILTER-EF counts expanded candidates, including the seed.
    pub fn search_layer(
        &self,
        query: &Embedding<'_>,
        entry: usize,
        level: usize,
        ef: usize,
        effort: Option<usize>,
        mut accept: impl FnMut(usize) -> io::Result<bool>,
    ) -> io::Result<Vec<(u32, usize)>> {
        self.search_layer_impl::<false>(
            query,
            entry,
            level,
            (ef, effort),
            |id, _| accept(id),
            &mut SearchWork {
                visits: 0,
                units: 0,
                bytes: 0,
            },
        )
    }
    pub fn search_layer_impl<const BOUNDED: bool>(
        &self,
        query: &Embedding<'_>,
        entry: usize,
        level: usize,
        (ef, effort): (usize, Option<usize>),
        mut accept: impl FnMut(usize, &mut SearchWork) -> io::Result<bool>,
        work: &mut SearchWork,
    ) -> io::Result<Vec<(u32, usize)>> {
        if BOUNDED {
            work.charge(1, self.config.dim, 0)?;
        }
        let seed = (self.score(entry, query)?, entry);
        let mut frontier = BinaryHeap::from([seed]);
        let mut best = BinaryHeap::new();
        if accept(entry, work)? {
            best.push(Reverse(seed));
        }
        let mut seen = HashSet::from([entry]);
        let mut evaluated = 1;
        while let Some((score, id)) = frontier.pop() {
            if effort.is_some_and(|n| evaluated >= n)
                || (best.len() == ef && score < best.peek().unwrap().0.0)
            {
                break;
            }
            evaluated += 1;
            for link in self.row(id)?.neighbors(level)? {
                if BOUNDED {
                    work.charge(0, 1, 0)?;
                }
                let neighbor = u32::from_le_bytes(*link) as usize;
                if !seen.insert(neighbor) {
                    continue;
                }
                if BOUNDED {
                    work.charge(1, self.config.dim, 0)?;
                }
                let next = (self.score(neighbor, query)?, neighbor);
                let better = best.peek().is_none_or(|worst| next > worst.0);
                if better
                    || if effort.is_some() {
                        frontier.len() < ef
                    } else {
                        best.len() < ef
                    }
                {
                    frontier.push(next);
                }
                if (best.len() < ef || better) && accept(neighbor, work)? {
                    best.push(Reverse(next));
                    if best.len() > ef {
                        best.pop();
                    }
                }
            }
        }
        Ok(best
            .into_sorted_vec()
            .into_iter()
            .map(|Reverse(x)| x)
            .collect())
    }

    pub fn descend(&self, query: &Embedding<'_>, bottom: usize) -> io::Result<usize> {
        self.descend_impl::<false>(
            query,
            bottom,
            &mut SearchWork {
                visits: 0,
                units: 0,
                bytes: 0,
            },
        )
    }
    pub fn descend_impl<const BOUNDED: bool>(
        &self,
        query: &Embedding<'_>,
        bottom: usize,
        work: &mut SearchWork,
    ) -> io::Result<usize> {
        let mut entry = self.config.entry;
        for level in ((bottom + 1)..=self.config.max_level).rev() {
            entry = self.search_layer_impl::<BOUNDED>(
                query,
                entry,
                level,
                (1, None),
                |_, _| Ok(true),
                work,
            )?[0]
                .1;
        }
        Ok(entry)
    }

    fn node(&self, i: usize) -> io::Result<Node<'a>> {
        let row = self.row(i)?;
        let mut links = Vec::with_capacity(row.level + 1);
        for level in 0..=row.level {
            let mut neighbors = Vec::new();
            for &word in row.neighbors(level)? {
                let id = u32::from_le_bytes(word) as usize;
                if id == i || id >= self.count {
                    return Err(corrupt());
                }
                neighbors.push(id);
            }
            links.push(neighbors);
        }
        Ok(Node {
            member: row.member,
            attr: row.attr,
            embedding: row.embedding,
            links,
        })
    }

    pub fn nodes(&self) -> io::Result<Vec<Node<'a>>> {
        (0..self.count).map(|id| self.node(id)).collect()
    }
}

pub(super) struct Node<'a> {
    pub member: &'a [u8],
    pub attr: Option<&'a [u8]>,
    pub embedding: Embedding<'a>,
    pub links: Vec<Vec<usize>>,
}

fn directory(c: Config, count: usize, projection: Option<&[u8]>) -> io::Result<Vec<u8>> {
    let mut out = header(VECTOR, count)?;
    out.extend((c.dim as u32).to_le_bytes());
    out.extend((c.input_dim as u32).to_le_bytes());
    out.push(c.enc as u8);
    // The high bit extends the original image without changing its row layout.
    // Node identities and an optional imported projection survive graph edits.
    out.push(c.metric as u8 | 0x80);
    out.extend((c.m as u32).to_le_bytes());
    out.extend(c.uid.to_le_bytes());
    out.extend(c.serial.to_le_bytes());
    out.extend((c.entry as u32).to_le_bytes());
    out.extend((c.max_level as u32).to_le_bytes());
    out.extend((c.attrs as u32).to_le_bytes());
    append(&mut out, projection.unwrap_or_default())?;
    Ok(out)
}

fn write_node(out: &mut Vec<u8>, node: &Node<'_>) -> io::Result<()> {
    append(out, node.member)?;
    if let Some(attr) = node.attr {
        append(out, attr)?;
    } else {
        out.extend(u32::MAX.to_le_bytes());
    }
    out.extend(node.embedding.l2.to_le_bytes());
    out.extend(node.embedding.range.to_le_bytes());
    out.extend_from_slice(&node.embedding.data);
    out.push((node.links.len() - 1) as u8);
    for layer in &node.links {
        out.extend((layer.len() as u32).to_le_bytes());
        for &n in layer {
            out.extend((n as u32).to_le_bytes());
        }
    }
    if out.len() > MAX_SET_BYTES {
        return Err(invalid("ERR vector set limit exceeded"));
    }
    Ok(())
}

pub(super) fn pack(c: Config, nodes: &[Node<'_>]) -> io::Result<Vec<u8>> {
    let ids: Vec<_> = (1..=nodes.len() as u64).collect();
    pack_snapshot(c, nodes, None, &ids, false)
}

pub(super) fn pack_snapshot(
    mut c: Config,
    nodes: &[Node<'_>],
    projection: Option<&[u8]>,
    ids: &[u64],
    preserve_entry: bool,
) -> io::Result<Vec<u8>> {
    let count = nodes.len();
    if ids.len() != count {
        return Err(corrupt());
    }
    if !preserve_entry {
        c.entry = nodes
            .iter()
            .enumerate()
            .max_by_key(|(_, n)| n.links.len())
            .map_or(0, |(id, _)| id);
    }
    c.attrs = nodes.iter().filter(|n| n.attr.is_some()).count();
    c.max_level = if count == 0 {
        0
    } else {
        nodes[c.entry].links.len() - 1
    };
    let mut out = directory(c, count, projection)?;
    for id in ids {
        out.extend(id.to_le_bytes());
    }
    let offsets = out.len();
    out.resize(offsets + count * 4, 0);
    let mut sorted: Vec<usize> = (0..count).collect();
    sorted.sort_unstable_by(|&a, &b| nodes[a].member.cmp(nodes[b].member));
    for id in sorted {
        out.extend((id as u32).to_le_bytes());
    }
    let start = out.len();
    for (id, node) in nodes.iter().enumerate() {
        let offset = (out.len() - start) as u32;
        out[offsets + id * 4..offsets + id * 4 + 4].copy_from_slice(&offset.to_le_bytes());
        write_node(&mut out, node)?;
    }
    Ok(out)
}

/// Only nodes whose links change are decoded. All other rows (including
/// their adjacency lists) are copied as contiguous spans when publishing.
pub(super) struct Update<'a> {
    original: View<'a>,
    nodes: std::collections::BTreeMap<usize, Node<'a>>,
    new_identity: Option<(usize, u64)>,
}
impl<'a> Update<'a> {
    pub fn new(original: View<'a>) -> Self {
        Self {
            original,
            nodes: Default::default(),
            new_identity: None,
        }
    }
    fn node(&mut self, id: usize) -> io::Result<&mut Node<'a>> {
        match self.nodes.entry(id) {
            std::collections::btree_map::Entry::Occupied(e) => Ok(e.into_mut()),
            std::collections::btree_map::Entry::Vacant(e) => Ok(e.insert(self.original.node(id)?)),
        }
    }
    fn prune(&mut self, id: usize, layer: usize) -> io::Result<()> {
        let c = self.original.config;
        let limit = c.m * if layer == 0 { 2 } else { 1 };
        let node = self.node(id)?;
        if node.links.get(layer).ok_or_else(corrupt)?.len() <= limit {
            return Ok(());
        }
        let links = std::mem::take(&mut node.links[layer]);
        let source = &self.nodes[&id].embedding;
        let mut ranked = Vec::with_capacity(links.len());
        for n in links {
            let rank = if let Some(node) = self.nodes.get(&n) {
                c.rank(source, &node.embedding)
            } else {
                c.rank(source, &self.original.row(n)?.embedding)
            };
            ranked.push((Reverse((layer == 0 && n.abs_diff(id) == 1, rank)), n));
        }
        ranked.sort_unstable();
        for (_, n) in ranked.drain(limit..) {
            self.node(n)?
                .links
                .get_mut(layer)
                .ok_or_else(corrupt)?
                .retain(|&v| v != id);
        }
        self.node(id)?.links[layer] = ranked.into_iter().map(|(_, n)| n).collect();
        Ok(())
    }

    pub fn put(mut self, id: usize, mut node: Node<'a>) -> io::Result<Vec<u8>> {
        let mut c = self.original.config;
        let old_count = self.original.count;
        let count = old_count + usize::from(id == old_count);
        if id < old_count {
            let old = self.original.node(id)?;
            c.attrs -= usize::from(old.attr.is_some());
            for (layer, links) in old.links.iter().enumerate() {
                for &n in links {
                    self.node(n)?
                        .links
                        .get_mut(layer)
                        .ok_or_else(corrupt)?
                        .retain(|&other| other != id);
                }
            }
        }
        c.attrs += usize::from(node.attr.is_some());
        c.serial = c.serial.checked_add(1).ok_or_else(corrupt)?;
        self.new_identity = Some((id, c.serial));
        if node.links.len() > c.max_level + 1 {
            c.entry = id;
            c.max_level = node.links.len() - 1;
        }
        for n in [id.checked_sub(1), (id + 1 < count).then_some(id + 1)]
            .into_iter()
            .flatten()
        {
            if !node.links[0].contains(&n) {
                node.links[0].push(n);
            }
        }
        let connections = node.links.clone();
        self.nodes.insert(id, node);
        for (level, links) in connections.into_iter().enumerate() {
            for n in links {
                self.node(n)?
                    .links
                    .get_mut(level)
                    .ok_or_else(corrupt)?
                    .push(id);
                self.prune(n, level)?;
            }
            self.prune(id, level)?;
        }
        self.finish(c, count)
    }

    pub fn set_attr(mut self, id: usize, attr: Option<&'a [u8]>) -> io::Result<Vec<u8>> {
        let mut c = self.original.config;
        let count = self.original.count;
        let node = self.node(id)?;
        c.attrs = c.attrs - usize::from(node.attr.is_some()) + usize::from(attr.is_some());
        node.attr = attr;
        self.finish(c, count)
    }

    fn finish(self, c: Config, count: usize) -> io::Result<Vec<u8>> {
        let old = &self.original;
        let mut out = directory(c, count, old.projection)?;
        for id in 0..count {
            let uid = if let Some((changed, uid)) = self.new_identity
                && changed == id
            {
                uid
            } else {
                old.node_id(id)?
            };
            out.extend(uid.to_le_bytes());
        }
        let offsets = out.len();
        out.resize(offsets + count * 4, 0);
        if count == old.count {
            out.extend_from_slice(old.sorted);
        } else {
            let new = self.nodes.get(&old.count).ok_or_else(corrupt)?.member;
            let (mut lo, mut hi) = (0, old.count);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if old.row(old.sorted_id(mid)?)?.member < new {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            out.extend_from_slice(&old.sorted[..lo * 4]);
            out.extend((old.count as u32).to_le_bytes());
            out.extend_from_slice(&old.sorted[lo * 4..]);
        }
        let start = out.len();
        out.reserve(old.body.len());
        let mut copied = 0;
        let copy_rows = |out: &mut Vec<u8>, range: std::ops::Range<usize>| -> io::Result<()> {
            if range.is_empty() {
                return Ok(());
            }
            let begin = u32_at(old.offsets, range.start)?;
            let end = if range.end == old.count {
                old.body.len()
            } else {
                u32_at(old.offsets, range.end)?
            };
            let cursor = out.len() - start;
            for i in range {
                let offset = u32_at(old.offsets, i)?;
                let delta = offset
                    .checked_sub(begin)
                    .filter(|delta| *delta < end.saturating_sub(begin))
                    .ok_or_else(corrupt)?;
                let pos = (cursor + delta) as u32;
                out[offsets + i * 4..offsets + i * 4 + 4].copy_from_slice(&pos.to_le_bytes());
            }
            out.extend_from_slice(old.body.get(begin..end).ok_or_else(corrupt)?);
            Ok(())
        };
        for (id, node) in self.nodes {
            copy_rows(&mut out, copied..id)?;
            let pos = (out.len() - start) as u32;
            out[offsets + id * 4..offsets + id * 4 + 4].copy_from_slice(&pos.to_le_bytes());
            write_node(&mut out, &node)?;
            copied = id + 1;
        }
        copy_rows(&mut out, copied..count)?;
        if out.len() > MAX_SET_BYTES {
            return Err(invalid("ERR vector set limit exceeded"));
        }
        Ok(out)
    }
}
