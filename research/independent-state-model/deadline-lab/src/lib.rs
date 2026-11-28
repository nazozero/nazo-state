//! Exact-deadline component experiment, not a state-store implementation.
//!
//! A fixed universe of stable slots is externally serialized. `NEVER` denotes an
//! inactive slot; finite ticks and cleanup times must be below it. Every index
//! must emit exactly the slots whose CURRENT deadlines are <= the cleanup time.
//! No hashing, concurrent borrowing, transactions, wall clock or persistence is
//! modeled here. Known controls and an unproven coverage specialization are
//! compared; see ../PRIOR_ART.md and ../COVERAGE_MODEL.md.
#![forbid(unsafe_code)]

mod active_heap;
use active_heap::ActiveHeap;

pub const NEVER: u64 = u64::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Scan,
    BlockScan,
    EagerTree,
    LazyTree,
    EagerHeap,
    LazyHeap,
    AdaptiveHeap,
    CoverageTree,
    BlockTree,
    ActiveHeap,
    OccupancyTree,
}

impl Kind {
    pub const ALL: [Self; 11] = [
        Self::Scan,
        Self::BlockScan,
        Self::EagerTree,
        Self::LazyTree,
        Self::EagerHeap,
        Self::LazyHeap,
        Self::AdaptiveHeap,
        Self::CoverageTree,
        Self::BlockTree,
        Self::ActiveHeap,
        Self::OccupancyTree,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Scan => "scan",
            Self::BlockScan => "block_scan",
            Self::EagerTree => "eager_tree",
            Self::LazyTree => "lazy_tree",
            Self::EagerHeap => "eager_heap",
            Self::LazyHeap => "lazy_heap",
            Self::AdaptiveHeap => "adaptive_heap",
            Self::CoverageTree => "coverage_tree",
            Self::BlockTree => "block_tree",
            Self::ActiveHeap => "active_heap",
            Self::OccupancyTree => "occupancy_tree",
        }
    }
}

/// Logical work counts, NOT hardware performance counters. Timed runs use
/// `Index::<false>` so these increments compile away.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Work {
    pub record_reads: u64,
    pub record_writes: u64,
    pub summary_reads: u64,
    pub summary_writes: u64,
    pub repairs: u64,
    pub expired: u64,
    pub rebuilds: u64,
    pub certifications: u64,
}

#[derive(Clone, Copy)]
struct Node {
    bound: u64,
    slot: usize,
}

struct Coverage {
    active: u64,
    seen: u64,
    minimum: u64,
}

enum Layout {
    Scan {
        bound: u64,
    },
    Blocks {
        bounds: Vec<u64>,
        width: usize,
    },
    Tree {
        bounds: Vec<u64>,
        leaves: usize,
    },
    Heap {
        nodes: Vec<Node>,
        positions: Vec<usize>,
    },
    Covered {
        bounds: Vec<u64>,
        leaves: usize,
        groups: Vec<Coverage>,
    },
    BlockTree {
        bounds: Vec<u64>,
        leaves: usize,
    },
    ActiveHeap(ActiveHeap),
    Occupied {
        bounds: Vec<u64>,
        leaves: usize,
        masks: Vec<u64>,
    },
}

/// Actual deadlines are common record storage. Layout metadata is additional.
pub struct Index<const COUNT: bool> {
    kind: Kind,
    actual: Vec<u64>,
    layout: Layout,
    work: Work,
}

impl<const COUNT: bool> Index<COUNT> {
    pub fn new(kind: Kind, deadlines: &[u64]) -> Self {
        let actual = deadlines.to_vec();
        let layout = match kind {
            Kind::Scan => Layout::Scan {
                bound: deadlines.iter().copied().min().unwrap_or(NEVER),
            },
            Kind::BlockScan => {
                let width = 64;
                let bounds = deadlines
                    .chunks(width)
                    .map(|chunk| chunk.iter().copied().min().unwrap_or(NEVER))
                    .collect();
                Layout::Blocks { bounds, width }
            }
            Kind::EagerTree | Kind::LazyTree => {
                let leaves = deadlines.len().max(1).next_power_of_two();
                let mut bounds = vec![NEVER; leaves * 2];
                bounds[leaves..leaves + deadlines.len()].copy_from_slice(deadlines);
                for node in (1..leaves).rev() {
                    bounds[node] = bounds[node * 2].min(bounds[node * 2 + 1]);
                }
                Layout::Tree { bounds, leaves }
            }
            Kind::EagerHeap | Kind::LazyHeap | Kind::AdaptiveHeap => {
                let mut nodes: Vec<_> = deadlines
                    .iter()
                    .enumerate()
                    .map(|(slot, &bound)| Node { bound, slot })
                    .collect();
                let mut positions: Vec<_> = (0..deadlines.len()).collect();
                let mut ignored = Work::default();
                for at in (0..nodes.len() / 2).rev() {
                    sift_down::<false>(&mut nodes, &mut positions, at, &mut ignored);
                }
                Layout::Heap { nodes, positions }
            }
            Kind::CoverageTree => {
                let groups: Vec<_> = deadlines
                    .chunks(64)
                    .map(|chunk| Coverage {
                        active: chunk
                            .iter()
                            .enumerate()
                            .fold(0, |mask, (i, &d)| mask | (u64::from(d != NEVER) << i)),
                        seen: 0,
                        minimum: NEVER,
                    })
                    .collect();
                let leaves = groups.len().max(1).next_power_of_two();
                let mut bounds = vec![NEVER; leaves * 2];
                for (group, chunk) in deadlines.chunks(64).enumerate() {
                    bounds[leaves + group] = chunk.iter().copied().min().unwrap_or(NEVER);
                }
                for node in (1..leaves).rev() {
                    bounds[node] = bounds[node * 2].min(bounds[node * 2 + 1]);
                }
                Layout::Covered {
                    bounds,
                    leaves,
                    groups,
                }
            }
            Kind::BlockTree => {
                let leaves = deadlines.len().div_ceil(64).max(1).next_power_of_two();
                let mut bounds = vec![NEVER; leaves * 2];
                for (group, chunk) in deadlines.chunks(64).enumerate() {
                    bounds[leaves + group] = chunk.iter().copied().min().unwrap_or(NEVER);
                }
                for node in (1..leaves).rev() {
                    bounds[node] = bounds[node * 2].min(bounds[node * 2 + 1]);
                }
                Layout::BlockTree { bounds, leaves }
            }
            Kind::ActiveHeap => Layout::ActiveHeap(ActiveHeap::new(deadlines)),
            Kind::OccupancyTree => {
                let masks: Vec<_> = deadlines
                    .chunks(64)
                    .map(|chunk| {
                        chunk
                            .iter()
                            .enumerate()
                            .fold(0, |mask, (i, &d)| mask | (u64::from(d != NEVER) << i))
                    })
                    .collect();
                let leaves = masks.len().max(1).next_power_of_two();
                let mut bounds = vec![NEVER; leaves * 2];
                for (group, chunk) in deadlines.chunks(64).enumerate() {
                    bounds[leaves + group] = chunk.iter().copied().min().unwrap_or(NEVER);
                }
                for node in (1..leaves).rev() {
                    bounds[node] = bounds[node * 2].min(bounds[node * 2 + 1]);
                }
                Layout::Occupied {
                    bounds,
                    leaves,
                    masks,
                }
            }
        };
        Self {
            kind,
            actual,
            layout,
            work: Work::default(),
        }
    }

    #[inline]
    pub fn set(&mut self, slot: usize, deadline: u64) {
        self.actual[slot] = deadline;
        if COUNT {
            self.work.record_writes += 1;
        }
        match &mut self.layout {
            Layout::Scan { bound } => {
                if COUNT {
                    self.work.summary_reads += 1;
                }
                if deadline < *bound {
                    *bound = deadline;
                    if COUNT {
                        self.work.summary_writes += 1;
                    }
                }
            }
            Layout::Blocks { bounds, width } => {
                let bound = &mut bounds[slot / *width];
                if COUNT {
                    self.work.summary_reads += 1;
                }
                if deadline < *bound {
                    *bound = deadline;
                    if COUNT {
                        self.work.summary_writes += 1;
                    }
                }
            }
            Layout::Tree { bounds, leaves } => {
                let mut at = *leaves + slot;
                if COUNT {
                    self.work.summary_reads += 1;
                }
                if self.kind == Kind::LazyTree {
                    if deadline >= bounds[at] {
                        return;
                    }
                    bounds[at] = deadline;
                    if COUNT {
                        self.work.summary_writes += 1;
                    }
                    at /= 2;
                    while at > 0 {
                        if COUNT {
                            self.work.summary_reads += 1;
                        }
                        if bounds[at] <= deadline {
                            break;
                        }
                        bounds[at] = deadline;
                        if COUNT {
                            self.work.summary_writes += 1;
                        }
                        at /= 2;
                    }
                } else {
                    if bounds[at] == deadline {
                        return;
                    }
                    bounds[at] = deadline;
                    if COUNT {
                        self.work.summary_writes += 1;
                    }
                    at /= 2;
                    while at > 0 {
                        let next = bounds[at * 2].min(bounds[at * 2 + 1]);
                        if COUNT {
                            self.work.summary_reads += 3;
                        }
                        if bounds[at] == next {
                            break;
                        }
                        bounds[at] = next;
                        if COUNT {
                            self.work.summary_writes += 1;
                        }
                        at /= 2;
                    }
                }
            }
            Layout::Heap { nodes, positions } => {
                let at = positions[slot];
                let old = nodes[at].bound;
                if COUNT {
                    self.work.summary_reads += 2;
                }
                if deadline == old || (self.kind != Kind::EagerHeap && deadline > old) {
                    return;
                }
                nodes[at].bound = deadline;
                if COUNT {
                    self.work.summary_writes += 1;
                }
                if deadline < old {
                    sift_up::<COUNT>(nodes, positions, at, &mut self.work);
                } else {
                    sift_down::<COUNT>(nodes, positions, at, &mut self.work);
                }
            }
            Layout::Covered {
                bounds,
                leaves,
                groups,
            } => {
                let block = slot / 64;
                let bit = 1 << (slot % 64);
                let group = &mut groups[block];
                if deadline == NEVER {
                    group.active &= !bit;
                } else {
                    group.active |= bit;
                }
                group.seen |= bit;
                group.minimum = group.minimum.min(deadline);
                let mut bound = bounds[*leaves + block].min(deadline);
                if COUNT {
                    self.work.summary_reads += 4;
                    self.work.summary_writes += 3;
                }
                if group.active == 0 || group.seen & group.active == group.active {
                    // Coverage proves every currently finite slot was assigned
                    // in this epoch. Its latest assignment participates in min.
                    bound = if group.active == 0 {
                        NEVER
                    } else {
                        group.minimum
                    };
                    group.seen = 0;
                    group.minimum = NEVER;
                    if COUNT {
                        self.work.summary_writes += 2;
                        self.work.certifications += 1;
                    }
                }
                replace_tree_bound::<COUNT>(bounds, *leaves + block, bound, &mut self.work);
            }
            Layout::BlockTree { bounds, leaves } => {
                let mut at = *leaves + slot / 64;
                while at > 0 {
                    if COUNT {
                        self.work.summary_reads += 1;
                    }
                    if bounds[at] <= deadline {
                        break;
                    }
                    bounds[at] = deadline;
                    if COUNT {
                        self.work.summary_writes += 1;
                    }
                    at /= 2;
                }
            }
            Layout::ActiveHeap(heap) => heap.set::<COUNT>(slot, deadline, &mut self.work),
            Layout::Occupied {
                bounds,
                leaves,
                masks,
            } => {
                let block = slot / 64;
                let bit = 1 << (slot % 64);
                let mask = &mut masks[block];
                if deadline == NEVER {
                    *mask &= !bit;
                } else {
                    *mask |= bit;
                }
                if COUNT {
                    self.work.summary_reads += 1;
                    self.work.summary_writes += 1;
                }
                let bound = if *mask == 0 {
                    NEVER
                } else if mask.is_power_of_two() {
                    // A single live member makes the exact group minimum known
                    // without any historical update-coverage bookkeeping.
                    if *mask == bit {
                        deadline
                    } else {
                        if COUNT {
                            self.work.record_reads += 1;
                        }
                        self.actual[block * 64 + mask.trailing_zeros() as usize]
                    }
                } else {
                    if COUNT {
                        self.work.summary_reads += 1;
                    }
                    bounds[*leaves + block].min(deadline)
                };
                replace_tree_bound::<COUNT>(bounds, *leaves + block, bound, &mut self.work);
            }
        }
    }

    /// Append all currently due slots, once each. A renewal before this call
    /// suppresses old deadlines even when an index certificate remains early.
    pub fn collect(&mut self, now: u64, output: &mut Vec<usize>) {
        assert!(now < NEVER);
        match &mut self.layout {
            Layout::Scan { bound } => {
                if COUNT {
                    self.work.summary_reads += 1;
                }
                if *bound <= now {
                    *bound = scan::<COUNT>(&mut self.actual, 0, now, output, &mut self.work);
                    if COUNT {
                        self.work.summary_writes += 1;
                    }
                }
            }
            Layout::Blocks { bounds, width } => {
                for (block, bound) in bounds.iter_mut().enumerate() {
                    if COUNT {
                        self.work.summary_reads += 1;
                    }
                    if *bound > now {
                        continue;
                    }
                    let start = block * *width;
                    let end = (start + *width).min(self.actual.len());
                    *bound = scan::<COUNT>(
                        &mut self.actual[start..end],
                        start,
                        now,
                        output,
                        &mut self.work,
                    );
                    if COUNT {
                        self.work.summary_writes += 1;
                    }
                }
            }
            Layout::Tree { bounds, leaves } => {
                collect_tree::<COUNT>(
                    bounds,
                    *leaves,
                    &mut self.actual,
                    1,
                    now,
                    output,
                    &mut self.work,
                );
            }
            Layout::Heap { nodes, positions } => {
                let height = nodes.len().max(2).ilog2() as usize + 1;
                let limit = (nodes.len() / height).max(1);
                let mut processed = 0;
                loop {
                    if COUNT {
                        self.work.summary_reads += 1;
                    }
                    if nodes.first().is_none_or(|node| node.bound > now) {
                        break;
                    }
                    if self.kind == Kind::AdaptiveHeap && processed >= limit {
                        // Strong control: cap repeated heap repair by scanning and
                        // heapifying once. There is still one node per fixed slot.
                        scan::<COUNT>(&mut self.actual, 0, now, output, &mut self.work);
                        for node in nodes.iter_mut() {
                            node.bound = self.actual[node.slot];
                            if COUNT {
                                self.work.record_reads += 1;
                                self.work.summary_writes += 1;
                            }
                        }
                        for at in (0..nodes.len() / 2).rev() {
                            sift_down::<COUNT>(nodes, positions, at, &mut self.work);
                        }
                        if COUNT {
                            self.work.rebuilds += 1;
                        }
                        break;
                    }
                    let slot = nodes[0].slot;
                    let actual = self.actual[slot];
                    if COUNT {
                        self.work.record_reads += 1;
                    }
                    if actual <= now {
                        self.actual[slot] = NEVER;
                        nodes[0].bound = NEVER;
                        output.push(slot);
                        if COUNT {
                            self.work.record_writes += 1;
                            self.work.expired += 1;
                        }
                    } else {
                        nodes[0].bound = actual;
                        if COUNT {
                            self.work.repairs += 1;
                        }
                    }
                    if COUNT {
                        self.work.summary_writes += 1;
                    }
                    sift_down::<COUNT>(nodes, positions, 0, &mut self.work);
                    processed += 1;
                }
            }
            Layout::Covered {
                bounds,
                leaves,
                groups,
            } => {
                collect_covered::<COUNT>(
                    bounds,
                    *leaves,
                    groups,
                    &mut self.actual,
                    1,
                    now,
                    output,
                    &mut self.work,
                );
            }
            Layout::BlockTree { bounds, leaves } => {
                collect_blocks::<COUNT>(
                    bounds,
                    *leaves,
                    &mut self.actual,
                    1,
                    now,
                    output,
                    &mut self.work,
                );
            }
            Layout::ActiveHeap(heap) => {
                heap.collect::<COUNT>(&mut self.actual, now, output, &mut self.work)
            }
            Layout::Occupied {
                bounds,
                leaves,
                masks,
            } => {
                collect_occupied::<COUNT>(
                    bounds,
                    *leaves,
                    masks,
                    &mut self.actual,
                    1,
                    now,
                    output,
                    &mut self.work,
                );
            }
        }
    }

    pub fn deadline(&self, slot: usize) -> u64 {
        self.actual[slot]
    }

    pub fn work(&self) -> Work {
        self.work
    }

    pub fn reset_work(&mut self) {
        self.work = Work::default();
    }

    /// Allocated vector payload bytes plus scalar index bounds (not allocator
    /// headers, stack objects, record storage, RSS, or a complete engine footprint).
    pub fn metadata_bytes(&self) -> usize {
        match &self.layout {
            Layout::Scan { .. } => size_of::<u64>(),
            Layout::Blocks { bounds, .. }
            | Layout::Tree { bounds, .. }
            | Layout::BlockTree { bounds, .. } => bounds.capacity() * size_of::<u64>(),
            Layout::Heap { nodes, positions } => {
                nodes.capacity() * size_of::<Node>() + positions.capacity() * size_of::<usize>()
            }
            Layout::Covered { bounds, groups, .. } => {
                bounds.capacity() * size_of::<u64>() + groups.capacity() * size_of::<Coverage>()
            }
            Layout::ActiveHeap(heap) => heap.metadata_bytes(),
            Layout::Occupied { bounds, masks, .. } => {
                (bounds.capacity() + masks.capacity()) * size_of::<u64>()
            }
        }
    }

    pub fn record_bytes(&self) -> usize {
        self.actual.capacity() * size_of::<u64>()
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_occupied<const COUNT: bool>(
    bounds: &mut [u64],
    leaves: usize,
    masks: &mut [u64],
    actual: &mut [u64],
    node: usize,
    now: u64,
    output: &mut Vec<usize>,
    work: &mut Work,
) {
    if COUNT {
        work.summary_reads += 1;
    }
    if bounds[node] > now {
        return;
    }
    if node >= leaves {
        let block = node - leaves;
        let start = block * 64;
        let end = (start + 64).min(actual.len());
        let mut mask = 0;
        let mut minimum = NEVER;
        for (offset, deadline) in actual[start..end].iter_mut().enumerate() {
            if COUNT {
                work.record_reads += 1;
            }
            if *deadline <= now {
                *deadline = NEVER;
                output.push(start + offset);
                if COUNT {
                    work.record_writes += 1;
                    work.expired += 1;
                }
            }
            minimum = minimum.min(*deadline);
            mask |= u64::from(*deadline != NEVER) << offset;
        }
        bounds[node] = minimum;
        masks[block] = mask;
        if COUNT {
            work.summary_writes += 1;
        }
    } else {
        collect_occupied::<COUNT>(bounds, leaves, masks, actual, node * 2, now, output, work);
        collect_occupied::<COUNT>(
            bounds,
            leaves,
            masks,
            actual,
            node * 2 + 1,
            now,
            output,
            work,
        );
        bounds[node] = bounds[node * 2].min(bounds[node * 2 + 1]);
        if COUNT {
            work.summary_reads += 2;
        }
    }
    if COUNT {
        work.summary_writes += 1;
    }
}

fn collect_blocks<const COUNT: bool>(
    bounds: &mut [u64],
    leaves: usize,
    actual: &mut [u64],
    node: usize,
    now: u64,
    output: &mut Vec<usize>,
    work: &mut Work,
) {
    if COUNT {
        work.summary_reads += 1;
    }
    if bounds[node] > now {
        return;
    }
    if node >= leaves {
        let start = (node - leaves) * 64;
        let end = (start + 64).min(actual.len());
        bounds[node] = scan::<COUNT>(&mut actual[start..end], start, now, output, work);
    } else {
        collect_blocks::<COUNT>(bounds, leaves, actual, node * 2, now, output, work);
        collect_blocks::<COUNT>(bounds, leaves, actual, node * 2 + 1, now, output, work);
        bounds[node] = bounds[node * 2].min(bounds[node * 2 + 1]);
        if COUNT {
            work.summary_reads += 2;
        }
    }
    if COUNT {
        work.summary_writes += 1;
    }
}

fn replace_tree_bound<const COUNT: bool>(
    bounds: &mut [u64],
    mut at: usize,
    bound: u64,
    work: &mut Work,
) {
    if COUNT {
        work.summary_reads += 1;
    }
    if bounds[at] == bound {
        return;
    }
    bounds[at] = bound;
    if COUNT {
        work.summary_writes += 1;
    }
    at /= 2;
    while at > 0 {
        let next = bounds[at * 2].min(bounds[at * 2 + 1]);
        if COUNT {
            work.summary_reads += 3;
        }
        if bounds[at] == next {
            break;
        }
        bounds[at] = next;
        if COUNT {
            work.summary_writes += 1;
        }
        at /= 2;
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_covered<const COUNT: bool>(
    bounds: &mut [u64],
    leaves: usize,
    groups: &mut [Coverage],
    actual: &mut [u64],
    node: usize,
    now: u64,
    output: &mut Vec<usize>,
    work: &mut Work,
) {
    if COUNT {
        work.summary_reads += 1;
    }
    if bounds[node] > now {
        return;
    }
    if node >= leaves {
        let block = node - leaves;
        let start = block * 64;
        let end = (start + 64).min(actual.len());
        let mut active = 0;
        let mut minimum = NEVER;
        for (offset, deadline) in actual[start..end].iter_mut().enumerate() {
            if COUNT {
                work.record_reads += 1;
            }
            if *deadline <= now {
                *deadline = NEVER;
                output.push(start + offset);
                if COUNT {
                    work.record_writes += 1;
                    work.expired += 1;
                }
            }
            minimum = minimum.min(*deadline);
            active |= u64::from(*deadline != NEVER) << offset;
        }
        bounds[node] = minimum;
        groups[block] = Coverage {
            active,
            seen: 0,
            minimum: NEVER,
        };
        if COUNT {
            work.summary_writes += 3;
        }
    } else {
        collect_covered::<COUNT>(bounds, leaves, groups, actual, node * 2, now, output, work);
        collect_covered::<COUNT>(
            bounds,
            leaves,
            groups,
            actual,
            node * 2 + 1,
            now,
            output,
            work,
        );
        bounds[node] = bounds[node * 2].min(bounds[node * 2 + 1]);
        if COUNT {
            work.summary_reads += 2;
        }
    }
    if COUNT {
        work.summary_writes += 1;
    }
}

fn scan<const COUNT: bool>(
    actual: &mut [u64],
    offset: usize,
    now: u64,
    output: &mut Vec<usize>,
    work: &mut Work,
) -> u64 {
    let mut bound = NEVER;
    for (slot, deadline) in actual.iter_mut().enumerate() {
        if COUNT {
            work.record_reads += 1;
        }
        if *deadline <= now {
            *deadline = NEVER;
            output.push(offset + slot);
            if COUNT {
                work.record_writes += 1;
                work.expired += 1;
            }
        }
        bound = bound.min(*deadline);
    }
    bound
}

fn collect_tree<const COUNT: bool>(
    bounds: &mut [u64],
    leaves: usize,
    actual: &mut [u64],
    node: usize,
    now: u64,
    output: &mut Vec<usize>,
    work: &mut Work,
) {
    if COUNT {
        work.summary_reads += 1;
    }
    if bounds[node] > now {
        return;
    }
    if node >= leaves {
        let slot = node - leaves;
        // Padding leaves are NEVER and cannot reach this branch for finite now.
        let deadline = actual[slot];
        if COUNT {
            work.record_reads += 1;
        }
        if deadline <= now {
            actual[slot] = NEVER;
            bounds[node] = NEVER;
            output.push(slot);
            if COUNT {
                work.record_writes += 1;
                work.expired += 1;
            }
        } else {
            bounds[node] = deadline;
            if COUNT {
                work.repairs += 1;
            }
        }
    } else {
        collect_tree::<COUNT>(bounds, leaves, actual, node * 2, now, output, work);
        collect_tree::<COUNT>(bounds, leaves, actual, node * 2 + 1, now, output, work);
        bounds[node] = bounds[node * 2].min(bounds[node * 2 + 1]);
        if COUNT {
            work.summary_reads += 2;
        }
    }
    if COUNT {
        work.summary_writes += 1;
    }
}

fn swap_nodes<const COUNT: bool>(
    nodes: &mut [Node],
    positions: &mut [usize],
    a: usize,
    b: usize,
    work: &mut Work,
) {
    nodes.swap(a, b);
    positions[nodes[a].slot] = a;
    positions[nodes[b].slot] = b;
    if COUNT {
        work.summary_reads += 2;
        work.summary_writes += 4;
    }
}

fn sift_up<const COUNT: bool>(
    nodes: &mut [Node],
    positions: &mut [usize],
    mut at: usize,
    work: &mut Work,
) {
    while at > 0 {
        let parent = (at - 1) / 2;
        if COUNT {
            work.summary_reads += 2;
        }
        if nodes[parent].bound <= nodes[at].bound {
            break;
        }
        swap_nodes::<COUNT>(nodes, positions, at, parent, work);
        at = parent;
    }
}

fn sift_down<const COUNT: bool>(
    nodes: &mut [Node],
    positions: &mut [usize],
    mut at: usize,
    work: &mut Work,
) {
    loop {
        let left = at * 2 + 1;
        if left >= nodes.len() {
            break;
        }
        let right = left + 1;
        let child = if right < nodes.len() {
            if COUNT {
                work.summary_reads += 2;
            }
            if nodes[right].bound < nodes[left].bound {
                right
            } else {
                left
            }
        } else {
            left
        };
        if COUNT {
            work.summary_reads += 2;
        }
        if nodes[at].bound <= nodes[child].bound {
            break;
        }
        swap_nodes::<COUNT>(nodes, positions, at, child, work);
        at = child;
    }
}
