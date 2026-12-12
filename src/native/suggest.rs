//! Persistent suggestion trie. Queries borrow its node and entry directories,
//! following matching prefixes without decoding unrelated words or payloads.
use super::{ESC, Native, NativeBackend, corrupt, invalid, wrong_type};
use crate::Change;
use std::{cmp::Ordering, io, ops::Range};
mod fold;

pub(super) const TAG: u8 = b'q';
const HEADER: usize = 15;
const NODE: usize = 20;
const ENTRY: usize = 28;
const ABSENT: u32 = u32::MAX;
// A deleted branching word retains its payload until its branch is collapsed.
// The flag shares the entry-id word, so every trie node remains twenty bytes.
const DELETED: u32 = 1 << 31;

#[derive(Clone, Copy)]
pub struct SuggestionQuery {
    pub limit: usize,
    pub fuzzy: bool,
    pub trim: bool,
}
impl Default for SuggestionQuery {
    fn default() -> Self {
        Self {
            limit: 5,
            fuzzy: false,
            trim: false,
        }
    }
}
pub struct Suggestion<'a> {
    pub text: &'a [u8],
    pub payload: Option<&'a [u8]>,
    pub score: f64,
}

fn fold(rune: u16) -> u16 {
    fold::first(u32::from(rune)) as u16
}
fn runes(text: &[u8], folded: bool) -> io::Result<Vec<u16>> {
    let mut text = text.split(|byte| *byte == 0).next().unwrap_or_default();
    let mut out = Vec::with_capacity(text.len().min(257));
    let convert = |rune| {
        if folded {
            fold::first(rune) as u16
        } else {
            rune as u16
        }
    };
    while !text.is_empty() && out.len() < 257 {
        let valid = match std::str::from_utf8(text) {
            Ok(valid) => {
                out.extend(
                    valid
                        .chars()
                        .take(257 - out.len())
                        .map(|ch| convert(ch as u32)),
                );
                break;
            }
            Err(error) => error.valid_up_to(),
        };
        out.extend(
            std::str::from_utf8(&text[..valid])
                .unwrap()
                .chars()
                .take(257 - out.len())
                .map(|ch| convert(ch as u32)),
        );
        if out.len() == 257 {
            break;
        }
        text = &text[valid..];
        // Valid supplementary-plane input can truncate to a surrogate in the
        // 16-bit trie. Accept its bounded three-byte encoding on round-trip;
        // every other malformed UTF-8 sequence remains an error.
        let [0xed, middle @ 0xa0..=0xbf, last @ 0x80..=0xbf, ..] = text else {
            return Err(invalid("Invalid query"));
        };
        out.push(convert(
            0xd000 | (u32::from(*middle & 63) << 6) | u32::from(*last & 63),
        ));
        text = &text[3..];
    }
    Ok(out)
}
fn word(runes: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(runes.len() * 3);
    for &rune in runes {
        if rune == 0 {
            break;
        } else if rune < 0x80 {
            out.push(rune as u8);
        } else if rune < 0x800 {
            out.extend([0xc0 | (rune >> 6) as u8, 0x80 | (rune & 63) as u8]);
        } else {
            out.extend([
                0xe0 | (rune >> 12) as u8,
                0x80 | ((rune >> 6) & 63) as u8,
                0x80 | (rune & 63) as u8,
            ]);
        }
    }
    out
}
fn number(raw: &[u8], at: usize) -> io::Result<u32> {
    let bytes = raw
        .get(at..at.checked_add(4).ok_or_else(corrupt)?)
        .ok_or_else(corrupt)?;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}
fn size(value: usize) -> io::Result<u32> {
    u32::try_from(value).map_err(|_| invalid("ERR suggestion dictionary too large"))
}

#[derive(Clone, Copy)]
struct Item<'a> {
    runes: &'a [u8],
    text: &'a [u8],
    payload: Option<&'a [u8]>,
    score: f32,
}
struct Node {
    rune: u16,
    folded: u16,
    children: Range<usize>,
    item: Option<usize>,
    deleted: bool,
    bound: f32,
}
#[derive(Clone, Copy)]
struct Trie<'a> {
    raw: &'a [u8],
    entries: usize,
    records: usize,
    nodes: usize,
}
impl<'a> Trie<'a> {
    fn open(raw: Option<&'a [u8]>) -> io::Result<Self> {
        let Some(raw) = raw else {
            return Ok(Self {
                raw: &[],
                entries: 0,
                records: 0,
                nodes: 0,
            });
        };
        if !raw.starts_with(&[ESC, TAG]) {
            return Err(wrong_type());
        }
        if raw.get(2) != Some(&1) {
            return Err(corrupt());
        }
        let entries = number(raw, 3)? as usize;
        let nodes = number(raw, 7)? as usize;
        let records = number(raw, 11)? as usize;
        let directory = nodes
            .checked_mul(NODE)
            .and_then(|n| records.checked_mul(ENTRY).and_then(|e| n.checked_add(e)))
            .and_then(|n| n.checked_add(HEADER))
            .ok_or_else(corrupt)?;
        if nodes == 0 || entries > records || records >= DELETED as usize || directory > raw.len() {
            return Err(corrupt());
        }
        Ok(Self {
            raw,
            entries,
            records,
            nodes,
        })
    }
    fn node(self, id: usize) -> io::Result<Node> {
        if id >= self.nodes {
            return Err(corrupt());
        }
        let raw = &self.raw[HEADER + id * NODE..][..NODE];
        let first = number(raw, 4)? as usize;
        let end = first
            .checked_add(number(raw, 8)? as usize)
            .filter(|end| *end <= self.nodes)
            .ok_or_else(corrupt)?;
        if first != end && first <= id {
            return Err(corrupt());
        }
        let item = number(raw, 12)?;
        if item != ABSENT && (item & !DELETED) as usize >= self.records {
            return Err(corrupt());
        }
        Ok(Node {
            rune: u16::from_le_bytes(raw[..2].try_into().unwrap()),
            folded: u16::from_le_bytes(raw[2..4].try_into().unwrap()),
            children: first..end,
            item: (item != ABSENT).then_some((item & !DELETED) as usize),
            deleted: item != ABSENT && item & DELETED != 0,
            bound: f32::from_bits(number(raw, 16)?),
        })
    }
    fn item(self, id: usize) -> io::Result<Item<'a>> {
        if id >= self.records {
            return Err(corrupt());
        }
        let raw = &self.raw[HEADER + self.nodes * NODE + id * ENTRY..][..ENTRY];
        let slice = |at| {
            let start = number(raw, at)? as usize;
            let len = number(raw, at + 4)? as usize;
            self.raw
                .get(start..start.checked_add(len).ok_or_else(corrupt)?)
                .ok_or_else(corrupt)
        };
        let runes = slice(0)?;
        if runes.len() % 2 != 0 || runes.len() >= 512 {
            return Err(corrupt());
        }
        let payload = slice(16)?;
        Ok(Item {
            runes,
            text: slice(8)?,
            payload: (!payload.is_empty()).then_some(payload),
            score: f32::from_bits(number(raw, 24)?),
        })
    }
    fn owned(self) -> io::Result<Edit<'a>> {
        if self.nodes == 0 {
            return Ok(Edit {
                nodes: vec![Branch {
                    rune: 0,
                    children: Vec::new(),
                    item: None,
                    deleted: false,
                    bound: 0.,
                }],
                items: Vec::new(),
            });
        }
        let nodes = (0..self.nodes)
            .map(|id| {
                let node = self.node(id)?;
                Ok(Branch {
                    rune: node.rune,
                    children: node.children.collect(),
                    item: node.item,
                    deleted: node.deleted,
                    bound: node.bound,
                })
            })
            .collect::<io::Result<_>>()?;
        let items = (0..self.records)
            .map(|id| self.item(id).map(Some))
            .collect::<io::Result<_>>()?;
        Ok(Edit { nodes, items })
    }
}
struct Branch {
    rune: u16,
    children: Vec<usize>,
    item: Option<usize>,
    deleted: bool,
    bound: f32,
}
struct Edit<'a> {
    nodes: Vec<Branch>,
    items: Vec<Option<Item<'a>>>,
}
impl<'a> Edit<'a> {
    fn cardinality(&self) -> usize {
        self.nodes
            .iter()
            .filter(|node| node.item.is_some() && !node.deleted)
            .count()
    }
    fn add(&mut self, runes: &[u16], mut item: Item<'a>, increment: bool) {
        let mut path = vec![0];
        for &rune in runes {
            let parent = *path.last().unwrap();
            let child = self.nodes[parent]
                .children
                .iter()
                .copied()
                .find(|child| self.nodes[*child].rune == rune)
                .unwrap_or_else(|| {
                    let id = self.nodes.len();
                    self.nodes.push(Branch {
                        rune,
                        children: Vec::new(),
                        item: None,
                        deleted: false,
                        bound: item.score,
                    });
                    self.nodes[parent].children.push(id);
                    id
                });
            path.push(child);
        }
        let last = *path.last().unwrap();
        if let Some(id) = self.nodes[last].item {
            let previous = self.items[id].unwrap();
            if increment {
                item.score += previous.score;
            }
            if item.payload.is_none() {
                item.payload = previous.payload;
            }
            self.items[id] = Some(item);
        } else {
            self.nodes[last].item = Some(self.items.len());
            self.items.push(Some(item));
        }
        self.nodes[last].deleted = false;
        for position in (0..path.len()).rev() {
            let node = path[position];
            let old = self.nodes[node].bound;
            self.nodes[node].bound = if old > item.score { old } else { item.score };
            if position > 0 {
                let parent = path[position - 1];
                let mut position = self.nodes[parent]
                    .children
                    .iter()
                    .position(|child| *child == node)
                    .unwrap();
                while position > 0 {
                    let before = self.nodes[parent].children[position - 1];
                    if self.nodes[before].bound >= self.nodes[node].bound
                        || self.nodes[node].bound.is_nan()
                    {
                        break;
                    }
                    self.nodes[parent].children.swap(position - 1, position);
                    position -= 1;
                }
            }
        }
    }
    fn delete(&mut self, runes: &[u16]) -> bool {
        let mut path = vec![0];
        for &rune in runes {
            let parent = *path.last().unwrap();
            let Some(child) = self.nodes[parent]
                .children
                .iter()
                .copied()
                .find(|child| self.nodes[*child].rune == rune)
            else {
                break;
            };
            path.push(child);
        }
        let last = *path.last().unwrap();
        let removed = if path.len() == runes.len() + 1 && !self.nodes[last].deleted {
            self.nodes[last].item
        } else {
            None
        };
        if let Some(id) = removed {
            self.nodes[last].deleted = true;
            self.items[id].as_mut().unwrap().score = 0.;
        }
        // A lookup ending inside a compressed edge still visits that edge's
        // endpoint. Recompute its bound too, including for an absent word;
        // stale bounds would otherwise change subsequent tied-score ordering.
        let mut endpoint = last;
        while endpoint != 0
            && self.nodes[endpoint].item.is_none()
            && self.nodes[endpoint].children.len() == 1
        {
            endpoint = self.nodes[endpoint].children[0];
            path.push(endpoint);
        }
        for &id in path.iter().rev() {
            let mut children = std::mem::take(&mut self.nodes[id].children);
            children.retain(|child| {
                self.nodes[*child].item.is_some() || !self.nodes[*child].children.is_empty()
            });
            children.sort_by(|&a, &b| {
                let a = &self.nodes[a];
                let b = &self.nodes[b];
                b.bound
                    .partial_cmp(&a.bound)
                    .unwrap_or(Ordering::Equal)
                    .then(a.rune.cmp(&b.rune))
            });
            // Redis's compressed trie discards a deleted word's payload when
            // its node disappears or merges into its only remaining child.
            if self.nodes[id].deleted && children.len() <= 1 {
                if let Some(item) = self.nodes[id].item.take() {
                    self.items[item] = None;
                }
                self.nodes[id].deleted = false;
            }
            let own = self.nodes[id]
                .item
                .map(|item| self.items[item].unwrap().score);
            let mut bound = own.unwrap_or_else(|| {
                if children.len() == 1 {
                    self.nodes[children[0]].bound
                } else {
                    0.
                }
            });
            for child in &children {
                let score = self.nodes[*child].bound;
                bound = if bound > score { bound } else { score };
            }
            self.nodes[id].bound = bound;
            self.nodes[id].children = children;
        }
        removed.is_some()
    }
    fn encode(&self) -> io::Result<Vec<u8>> {
        let mut order = vec![0];
        let mut starts = Vec::new();
        let mut next = 0;
        while next < order.len() {
            starts.push(order.len());
            if self.nodes[order[next]].children.len() > self.nodes.len() - order.len() {
                return Err(corrupt());
            }
            order.extend(&self.nodes[order[next]].children);
            next += 1;
        }
        let count = self.cardinality();
        let records = self.items.iter().filter(|item| item.is_some()).count();
        if records >= DELETED as usize {
            return Err(invalid("ERR suggestion dictionary too large"));
        }
        let directory = HEADER
            .checked_add(order.len().checked_mul(NODE).ok_or_else(corrupt)?)
            .and_then(|n| n.checked_add(records.checked_mul(ENTRY)?))
            .ok_or_else(corrupt)?;
        size(directory)?;
        let mut raw = Vec::new();
        raw.try_reserve_exact(directory).map_err(io::Error::other)?;
        raw.resize(directory, 0);
        raw[..3].copy_from_slice(&[ESC, TAG, 1]);
        raw[3..7].copy_from_slice(&size(count)?.to_le_bytes());
        raw[7..11].copy_from_slice(&size(order.len())?.to_le_bytes());
        raw[11..15].copy_from_slice(&size(records)?.to_le_bytes());
        let mut item_ids = vec![ABSENT; self.items.len()];
        let mut item_number = 0;
        for (id, item) in self.items.iter().enumerate() {
            let Some(item) = item else {
                continue;
            };
            item_ids[id] = size(item_number)?;
            let directory = HEADER + order.len() * NODE + item_number * ENTRY;
            for (field, value) in [item.runes, item.text, item.payload.unwrap_or_default()]
                .into_iter()
                .enumerate()
            {
                let offset = size(raw.len())?;
                size(raw.len().checked_add(value.len()).ok_or_else(corrupt)?)?;
                raw[directory + field * 8..][..4].copy_from_slice(&offset.to_le_bytes());
                raw[directory + field * 8 + 4..][..4]
                    .copy_from_slice(&size(value.len())?.to_le_bytes());
                raw.try_reserve(value.len()).map_err(io::Error::other)?;
                raw.extend_from_slice(value);
            }
            raw[directory + 24..][..4].copy_from_slice(&item.score.to_bits().to_le_bytes());
            item_number += 1;
        }
        for (at, &id) in order.iter().enumerate() {
            let branch = &self.nodes[id];
            let raw = &mut raw[HEADER + at * NODE..][..NODE];
            raw[..2].copy_from_slice(&branch.rune.to_le_bytes());
            raw[2..4].copy_from_slice(&fold(branch.rune).to_le_bytes());
            raw[4..8].copy_from_slice(&size(starts[at])?.to_le_bytes());
            raw[8..12].copy_from_slice(&size(branch.children.len())?.to_le_bytes());
            raw[12..16].copy_from_slice(
                &branch
                    .item
                    .map_or(ABSENT, |item| {
                        item_ids[item] | if branch.deleted { DELETED } else { 0 }
                    })
                    .to_le_bytes(),
            );
            raw[16..20].copy_from_slice(&branch.bound.to_bits().to_le_bytes());
        }
        Ok(raw)
    }
}

#[derive(Clone, Copy)]
struct Hit {
    item: usize,
    score: f32,
}
struct Best {
    values: Vec<Hit>,
    limit: usize,
}
impl Best {
    fn minimum(&self) -> f32 {
        if self.values.len() == self.limit {
            self.values[0].score
        } else {
            i32::MIN as f32
        }
    }
    fn push(&mut self, hit: Hit) {
        if self.values.len() == self.limit {
            if hit.score <= self.values[0].score {
                return;
            }
            self.pop();
        }
        self.values.push(hit);
        let mut at = self.values.len() - 1;
        while at > 0 {
            let parent = (at - 1) / 2;
            if self.values[at].score > self.values[parent].score {
                break;
            }
            self.values.swap(at, parent);
            at = parent;
        }
    }
    fn pop(&mut self) -> Hit {
        let result = self.values[0];
        let last = self.values.pop().unwrap();
        if !self.values.is_empty() {
            self.values[0] = last;
            let mut at = 0;
            while at < self.values.len() / 2 {
                let mut child = at * 2 + 1;
                if child + 1 < self.values.len()
                    && self.values[child + 1].score < self.values[child].score
                {
                    child += 1;
                }
                if self.values[at].score <= self.values[child].score {
                    break;
                }
                self.values.swap(at, child);
                at = child;
            }
        }
        result
    }
}
struct Walk {
    node: usize,
    row: [u16; 101],
    depth: usize,
    distance: u16,
    accepted: bool,
    frozen: bool,
}
fn query(trie: Trie<'_>, prefix: &[u8], options: SuggestionQuery) -> io::Result<Vec<Hit>> {
    let prefix_runes = runes(prefix, true)?;
    if prefix_runes.len() > 100 {
        return Err(invalid("Invalid query"));
    }
    let limit = options.limit.min(trie.entries).min(i32::MAX as usize);
    if limit == 0 {
        return Ok(Vec::new());
    }
    let mut best = Best {
        values: Vec::new(),
        limit,
    };
    best.values.try_reserve(limit).map_err(io::Error::other)?;
    let mut initial = [0; 101];
    for (i, cell) in initial.iter_mut().enumerate().take(prefix_runes.len() + 1) {
        *cell = i as u16;
    }
    let mut stack = vec![Walk {
        node: 0,
        row: initial,
        depth: 0,
        distance: if prefix_runes.is_empty() {
            u16::from(options.fuzzy)
        } else {
            2
        },
        accepted: prefix_runes.is_empty(),
        frozen: prefix_runes.is_empty(),
    }];
    let prefix_bytes: Vec<_> = prefix_runes
        .iter()
        .flat_map(|rune| rune.to_le_bytes())
        .collect();
    let mut visited = 0;
    while let Some(mut path) = stack.pop() {
        visited += 1;
        if visited > trie.nodes {
            return Err(corrupt());
        }
        let node = trie.node(path.node)?;
        if path.node != 0 {
            if node.bound < best.minimum() || node.bound.is_nan() {
                continue;
            }
            path.depth += 1;
            if path.depth > 255 {
                return Err(corrupt());
            }
            if options.fuzzy && !path.frozen {
                let previous = path.row;
                path.row[0] = path.depth as u16;
                for (i, &query) in prefix_runes.iter().enumerate() {
                    path.row[i + 1] = (previous[i + 1] + 1)
                        .min(path.row[i] + 1)
                        .min(previous[i] + u16::from(query != node.folded));
                }
                let previous_match = previous[prefix_runes.len()] <= 1;
                if let Some(cost) = path.row[..=prefix_runes.len()]
                    .iter()
                    .rev()
                    .find(|cost| **cost <= 1)
                {
                    path.accepted = previous_match || path.row[prefix_runes.len()] <= 1;
                    path.distance = path.distance.min(*cost);
                } else if previous_match {
                    path.frozen = true;
                    path.accepted = true;
                } else {
                    continue;
                }
            } else if !options.fuzzy && path.depth <= prefix_runes.len() {
                if node.folded != prefix_runes[path.depth - 1] {
                    continue;
                }
                if path.depth == prefix_runes.len() {
                    path.distance = 0;
                    path.accepted = true;
                }
            }
        }
        if let Some(id) = node.item
            && !node.deleted
            && path.accepted
        {
            let item = trie.item(id)?;
            let rune_count = item.runes.len() / 2;
            let mut score = if rune_count != 0
                && rune_count == prefix_runes.len()
                && item.runes[..rune_count] == prefix_bytes[..rune_count]
            {
                i32::MAX as f32
            } else {
                item.score
            };
            if options.fuzzy {
                score = (f64::from(score) * (-2. * f64::from(path.distance)).exp()) as f32;
            }
            score =
                (f64::from(score) / ((1 + rune_count.abs_diff(prefix.len())) as f64).sqrt()) as f32;
            best.push(Hit { item: id, score });
        }
        if node.children.len() > trie.nodes - stack.len() {
            return Err(corrupt());
        }
        for child in node.children.rev() {
            stack.push(Walk {
                node: child,
                row: path.row,
                depth: path.depth,
                distance: path.distance,
                accepted: path.accepted,
                frozen: path.frozen,
            });
        }
    }
    let mut results = Vec::with_capacity(best.values.len());
    while !best.values.is_empty() {
        results.push(best.pop());
    }
    results.reverse();
    if options.trim {
        let mut maximum = 0f32;
        let keep = results
            .iter()
            .take_while(|hit| {
                if maximum != 0. && f64::from(hit.score) < f64::from(maximum) / 10. {
                    return false;
                }
                maximum = maximum.max(hit.score);
                true
            })
            .count();
        results.truncate(keep);
    }
    Ok(results)
}

/// Borrow the stored scores and payloads in trie traversal order for snapshots.
pub fn visit_suggestions(
    raw: &[u8],
    mut emit: impl FnMut(Suggestion<'_>) -> io::Result<()>,
) -> io::Result<usize> {
    let trie = Trie::open(Some(raw))?;
    let mut stack = vec![0];
    let mut visited = 0;
    while let Some(id) = stack.pop() {
        visited += 1;
        if visited > trie.nodes {
            return Err(corrupt());
        }
        let node = trie.node(id)?;
        if let Some(item) = node.item
            && !node.deleted
        {
            let item = trie.item(item)?;
            emit(Suggestion {
                text: item.text,
                payload: item.payload,
                score: f64::from(item.score),
            })?;
        }
        if node.children.len() > trie.nodes - stack.len() {
            return Err(corrupt());
        }
        stack.extend(node.children.rev());
    }
    Ok(trie.entries)
}

pub fn encode_suggestions(entries: &[Suggestion<'_>]) -> io::Result<Vec<u8>> {
    let characters = entries
        .iter()
        .map(|entry| runes(entry.text, false))
        .collect::<io::Result<Vec<_>>>()?;
    let encoded: Vec<Vec<_>> = characters
        .iter()
        .map(|runes| runes.iter().flat_map(|rune| rune.to_le_bytes()).collect())
        .collect();
    let words: Vec<_> = characters.iter().map(|runes| word(runes)).collect();
    let mut edit = Trie::open(None)?.owned()?;
    for (i, entry) in entries.iter().enumerate() {
        if entry.text.len() <= 512 && !characters[i].is_empty() && characters[i].len() < 256 {
            edit.add(
                &characters[i],
                Item {
                    runes: &encoded[i],
                    text: &words[i],
                    payload: entry.payload,
                    score: entry.score as f32,
                },
                false,
            );
        }
    }
    edit.encode()
}

impl<B: NativeBackend> Native<B> {
    pub fn suggestion_add(
        &self,
        key: &[u8],
        text: &[u8],
        score: f64,
        increment: bool,
        payload: Option<&[u8]>,
    ) -> io::Result<usize> {
        // A module write-open invalidates WATCH even when type/score admission
        // fails or the requested mutation changes no stored bytes.
        self.invalidate_observers(key)?;
        self.edit(key, |raw| {
            let trie = Trie::open(raw)?;
            if score.is_nan() {
                return Err(invalid("ERR invalid score"));
            }
            let mut edit = trie.owned()?;
            if text.len() <= 512 {
                let characters = runes(text, false)?;
                if !characters.is_empty() && characters.len() < 256 {
                    let encoded: Vec<_> = characters
                        .iter()
                        .flat_map(|rune| rune.to_le_bytes())
                        .collect();
                    let text = word(&characters);
                    edit.add(
                        &characters,
                        Item {
                            runes: &encoded,
                            text: &text,
                            payload: payload.filter(|p| !p.is_empty()),
                            score: score as f32,
                        },
                        increment,
                    );
                    return Ok((Change::set(edit.encode()?), edit.cardinality()));
                }
            }
            Ok((
                if raw.is_none() {
                    Change::set(edit.encode()?)
                } else {
                    Change::Keep
                },
                edit.cardinality(),
            ))
        })
    }
    pub fn suggestion_delete(&self, key: &[u8], text: &[u8]) -> io::Result<bool> {
        self.invalidate_observers(key)?;
        self.edit(key, |raw| {
            let trie = Trie::open(raw)?;
            let mut edit = trie.owned()?;
            let characters = runes(text, false)?;
            let removed = characters.len() <= 256 && edit.delete(&characters);
            let change = if raw.is_some() && edit.cardinality() == 0 {
                Change::Delete
            } else if raw.is_some() {
                Change::set(edit.encode()?)
            } else {
                Change::Keep
            };
            Ok((change, removed))
        })
    }
    pub fn suggestion_len(&self, key: &[u8]) -> io::Result<usize> {
        self.0
            .native_read(key, |raw| Trie::open(raw).map(|trie| trie.entries))?
    }
    pub fn suggestion_query<R>(
        &self,
        key: &[u8],
        prefix: &[u8],
        options: SuggestionQuery,
        emit: impl FnOnce(&[Suggestion<'_>]) -> io::Result<R>,
    ) -> io::Result<R> {
        if prefix.len() > 200 {
            return Err(invalid("Invalid query length"));
        }
        self.0.native_read(key, |raw| {
            let trie = Trie::open(raw)?;
            if raw.is_none() {
                return emit(&[]);
            }
            let hits = query(trie, prefix, options)?;
            let values = hits
                .iter()
                .map(|hit| {
                    let item = trie.item(hit.item)?;
                    Ok(Suggestion {
                        text: item.text,
                        payload: item.payload,
                        score: f64::from(hit.score),
                    })
                })
                .collect::<io::Result<Vec<_>>>()?;
            emit(&values)
        })?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ByteStore;
    use std::time::{Duration, Instant};

    #[test]
    fn snapshots_preserve_payloads_folding_and_mutation_order() -> io::Result<()> {
        let db = Native::new(ByteStore::new(2));
        assert_eq!(
            db.suggestion_add(b"q", b"Hello", 2., false, Some(b"first"))?,
            1
        );
        assert_eq!(
            db.suggestion_add(b"q", b"help", 3., false, Some(b"p\0q"))?,
            2
        );
        assert_eq!(db.suggestion_add(b"q", b"Hello", 1., true, None)?, 2);
        assert_eq!(db.key_type(b"q")?, "trietype0");
        let query = SuggestionQuery {
            limit: 20,
            ..Default::default()
        };
        db.suggestion_query(b"q", b"HEL", query, |hits| {
            assert_eq!(hits.len(), 2);
            assert_eq!(hits[0].text, b"help");
            assert_eq!(hits[0].payload, Some(b"p\0q".as_slice()));
            assert_eq!(hits[1].text, b"Hello");
            assert_eq!(hits[1].payload, Some(b"first".as_slice()));
            Ok(())
        })?;
        db.backend()
            .native_expire(b"q", Some(Instant::now() + Duration::from_secs(60)))?;
        assert!(
            db.suggestion_add(b"q", b"bad", f64::NAN, false, None)
                .is_err()
        );
        assert_eq!(db.suggestion_len(b"q")?, 2);
        assert!(db.pttl(b"q")? > 50_000);
        assert!(!db.suggestion_delete(b"q", b"not-present")?);
        let raw = db
            .backend()
            .native_read(b"q", |raw| raw.unwrap().to_vec())?;
        let mut restored = Vec::new();
        visit_suggestions(&raw, |hit| {
            restored.push((
                hit.text.to_vec(),
                hit.payload.map(<[u8]>::to_vec),
                hit.score,
            ));
            Ok(())
        })?;
        let raw = encode_suggestions(
            &restored
                .iter()
                .map(|(text, payload, score)| Suggestion {
                    text,
                    payload: payload.as_deref(),
                    score: *score,
                })
                .collect::<Vec<_>>(),
        )?;
        db.backend().native_put(b"restored", &raw)?;
        for prefix in [b"".as_slice(), b"he", b"hep"] {
            let query = SuggestionQuery {
                fuzzy: true,
                ..query
            };
            let collect = |hits: &[Suggestion<'_>]| {
                Ok(hits
                    .iter()
                    .map(|h| (h.text.to_vec(), h.payload.map(<[u8]>::to_vec), h.score))
                    .collect::<Vec<_>>())
            };
            assert_eq!(
                db.suggestion_query(b"q", prefix, query, collect)?,
                db.suggestion_query(b"restored", prefix, query, collect)?
            );
        }
        assert!(db.suggestion_delete(b"q", b"Hello")?);
        assert!(db.suggestion_delete(b"q", b"help")?);
        assert!(!db.exists(b"q")?);
        Ok(())
    }

    #[test]
    fn unicode_fold_and_bounded_prefix_preserve_reference_behavior() -> io::Result<()> {
        let db = Native::new(ByteStore::new(1));
        for text in ["Straße", "STRASSE", "Σ", "σ", "ς", "İ", "𐐀"] {
            db.suggestion_add(b"q", text.as_bytes(), 1., false, None)?;
        }
        db.suggestion_query(b"q", "σ".as_bytes(), SuggestionQuery::default(), |hits| {
            assert_eq!(hits.len(), 3);
            Ok(())
        })?;
        db.suggestion_query(b"q", b"stras", SuggestionQuery::default(), |hits| {
            assert_eq!(hits.len(), 2);
            Ok(())
        })?;
        assert!(
            db.suggestion_query(b"q", &[b'x'; 101], SuggestionQuery::default(), |_| Ok(()))
                .is_err()
        );
        assert_eq!(db.suggestion_add(b"empty", b"", 1., false, None)?, 0);
        assert!(db.exists(b"empty")?);
        assert!(!db.suggestion_delete(b"empty", b"no")?);
        assert!(!db.exists(b"empty")?);
        db.set(b"string", b"original")?;
        assert!(
            db.suggestion_add(b"string", b"word", f64::NAN, false, None)
                .unwrap_err()
                .to_string()
                .starts_with("WRONGTYPE")
        );
        assert_eq!(db.get(b"string")?.as_deref(), Some(b"original".as_slice()));
        Ok(())
    }

    #[test]
    fn deleting_branching_words_retains_payload_until_branch_collapse() -> io::Result<()> {
        let db = Native::new(ByteStore::new(1));
        let payload = |key: &[u8]| {
            db.suggestion_query(key, b"he", SuggestionQuery::default(), |hits| {
                Ok(hits
                    .iter()
                    .find(|hit| hit.text == b"he")
                    .and_then(|hit| hit.payload.map(<[u8]>::to_vec)))
            })
        };
        for (key, collapse) in [(b"retained".as_slice(), false), (b"collapsed", true)] {
            db.suggestion_add(key, b"he", 20., false, Some(b"original"))?;
            db.suggestion_add(key, b"help", 1., false, None)?;
            db.suggestion_add(key, b"hero", 2., false, None)?;
            assert!(db.suggestion_delete(key, b"he")?);
            assert_eq!(db.suggestion_len(key)?, 2);
            assert_eq!(payload(key)?, None);
            assert!(!db.suggestion_delete(key, b"he")?);
            if collapse {
                assert!(db.suggestion_delete(key, b"hero")?);
            }
            db.suggestion_add(key, b"he", 3., true, None)?;
            assert_eq!(payload(key)?, (!collapse).then(|| b"original".to_vec()));
            // Query scoring boosts exact matches; snapshots expose the stored
            // score, which must start at zero when resurrecting a tombstone.
            db.backend().native_read(key, |raw| {
                visit_suggestions(raw.unwrap(), |hit| {
                    if hit.text == b"he" {
                        assert_eq!(hit.score, 3.);
                    }
                    Ok(())
                })
            })??;
        }
        Ok(())
    }

    #[test]
    fn absent_delete_recomputes_the_compressed_edge_endpoint() -> io::Result<()> {
        let db = Native::new(ByteStore::new(1));
        db.suggestion_add(b"q", b"HELLO", 8., false, None)?;
        db.suggestion_add(b"q", b"HELLO", 2., false, None)?;
        db.suggestion_add(b"q", b"he", -1., false, None)?;
        db.suggestion_add(b"q", b"ac", 2., false, None)?;
        assert!(!db.suggestion_delete(b"q", b"Hello")?);
        db.suggestion_add(b"q", b"HELLO", 2., true, None)?;
        db.suggestion_add(b"q", b"hero", 8., false, None)?;
        db.suggestion_query(
            b"q",
            "Í".as_bytes(),
            SuggestionQuery {
                limit: 20,
                fuzzy: true,
                trim: false,
            },
            |hits| {
                assert_eq!(
                    hits.iter().map(|hit| hit.text).collect::<Vec<_>>(),
                    [b"hero".as_slice(), b"HELLO", b"ac", b"he"]
                );
                Ok(())
            },
        )
    }

    #[test]
    fn supplementary_runes_round_trip_their_sixteen_bit_encoding() -> io::Result<()> {
        let db = Native::new(ByteStore::new(1));
        db.suggestion_add(
            b"surrogate",
            "\u{1d800}".as_bytes(),
            3.,
            false,
            Some(b"data"),
        )?;
        db.suggestion_query(b"surrogate", b"", SuggestionQuery::default(), |hits| {
            assert_eq!(hits[0].text, &[0xed, 0xa0, 0x80]);
            let restored = encode_suggestions(hits)?;
            visit_suggestions(&restored, |hit| {
                assert_eq!(hit.text, hits[0].text);
                assert_eq!(hit.payload, hits[0].payload);
                Ok(())
            })?;
            Ok(())
        })?;
        db.suggestion_add(b"zero", "\u{10000}".as_bytes(), 3., false, None)?;
        db.suggestion_query(b"zero", b"", SuggestionQuery::default(), |hits| {
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].text, b"");
            Ok(())
        })
    }
}
