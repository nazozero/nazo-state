//! Eager indexed binary heap with one node per finite deadline.
//!
//! Positions cover the fixed slot universe. Absent slots have no heap node;
//! cancellation removes a node, while activation inserts one. Heap deadlines
//! are exact, so collection need not reread a deadline from the record array.
use crate::{NEVER, Work};

const ABSENT: usize = usize::MAX;

#[derive(Clone, Copy)]
struct Node {
    deadline: u64,
    slot: usize,
}

pub(crate) struct ActiveHeap {
    nodes: Vec<Node>,
    positions: Vec<usize>,
}

impl ActiveHeap {
    pub(crate) fn new(deadlines: &[u64]) -> Self {
        let finite = deadlines
            .iter()
            .filter(|&&deadline| deadline != NEVER)
            .count();
        let mut heap = Self {
            nodes: Vec::with_capacity(finite),
            positions: vec![ABSENT; deadlines.len()],
        };
        for (slot, &deadline) in deadlines.iter().enumerate() {
            if deadline != NEVER {
                heap.positions[slot] = heap.nodes.len();
                heap.nodes.push(Node { deadline, slot });
            }
        }
        let mut ignored = Work::default();
        for at in (0..heap.nodes.len() / 2).rev() {
            heap.sift_down::<false>(at, &mut ignored);
        }
        heap
    }

    pub(crate) fn set<const COUNT: bool>(&mut self, slot: usize, deadline: u64, work: &mut Work) {
        let at = self.positions[slot];
        if COUNT {
            work.summary_reads += 1;
        }
        if deadline == NEVER {
            if at != ABSENT {
                self.remove_at::<COUNT>(at, work);
            }
            return;
        }
        if at == ABSENT {
            let at = self.nodes.len();
            self.positions[slot] = at;
            self.nodes.push(Node { deadline, slot });
            if COUNT {
                work.summary_writes += 2;
            }
            self.sift_up::<COUNT>(at, work);
            return;
        }
        let old = self.nodes[at].deadline;
        if COUNT {
            work.summary_reads += 1;
        }
        if old == deadline {
            return;
        }
        self.nodes[at].deadline = deadline;
        if COUNT {
            work.summary_writes += 1;
        }
        if deadline < old {
            self.sift_up::<COUNT>(at, work);
        } else {
            self.sift_down::<COUNT>(at, work);
        }
    }

    pub(crate) fn collect<const COUNT: bool>(
        &mut self,
        actual: &mut [u64],
        now: u64,
        output: &mut Vec<usize>,
        work: &mut Work,
    ) {
        loop {
            if COUNT {
                work.summary_reads += 1;
            }
            if self.nodes.first().is_none_or(|node| node.deadline > now) {
                break;
            }
            let slot = self.remove_at::<COUNT>(0, work);
            actual[slot] = NEVER;
            output.push(slot);
            if COUNT {
                work.record_writes += 1;
                work.expired += 1;
            }
        }
    }

    /// Retained allocation payload, including inverse positions for inactive slots.
    /// Node capacity is retained after removals and may grow on later activation.
    pub(crate) fn metadata_bytes(&self) -> usize {
        self.nodes.capacity() * size_of::<Node>() + self.positions.capacity() * size_of::<usize>()
    }

    fn remove_at<const COUNT: bool>(&mut self, at: usize, work: &mut Work) -> usize {
        let removed = self.nodes.swap_remove(at);
        self.positions[removed.slot] = ABSENT;
        if COUNT {
            work.summary_reads += 1;
            work.summary_writes += 1;
        }
        if at < self.nodes.len() {
            let moved = self.nodes[at];
            self.positions[moved.slot] = at;
            if COUNT {
                work.summary_reads += 1;
                work.summary_writes += 2;
            }
            // Relative to the removed node, a smaller replacement can violate
            // only its parent; a greater/equal replacement can violate children.
            if moved.deadline < removed.deadline {
                self.sift_up::<COUNT>(at, work);
            } else {
                self.sift_down::<COUNT>(at, work);
            }
        }
        removed.slot
    }

    fn swap_nodes<const COUNT: bool>(&mut self, a: usize, b: usize, work: &mut Work) {
        self.nodes.swap(a, b);
        self.positions[self.nodes[a].slot] = a;
        self.positions[self.nodes[b].slot] = b;
        if COUNT {
            work.summary_reads += 2;
            work.summary_writes += 4;
        }
    }

    fn sift_up<const COUNT: bool>(&mut self, mut at: usize, work: &mut Work) {
        while at > 0 {
            let parent = (at - 1) / 2;
            if COUNT {
                work.summary_reads += 2;
            }
            if self.nodes[parent].deadline <= self.nodes[at].deadline {
                break;
            }
            self.swap_nodes::<COUNT>(at, parent, work);
            at = parent;
        }
    }

    fn sift_down<const COUNT: bool>(&mut self, mut at: usize, work: &mut Work) {
        loop {
            let left = at * 2 + 1;
            if left >= self.nodes.len() {
                break;
            }
            let right = left + 1;
            let child = if right < self.nodes.len() {
                if COUNT {
                    work.summary_reads += 2;
                }
                if self.nodes[right].deadline < self.nodes[left].deadline {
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
            if self.nodes[at].deadline <= self.nodes[child].deadline {
                break;
            }
            self.swap_nodes::<COUNT>(at, child, work);
            at = child;
        }
    }
}
