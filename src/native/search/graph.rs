//! Mutable graph fields use HNSW layers or single-layer Vamana with
//! diversity pruning. Deleted slots are reusable; two neighboring live
//! slots form a connected backbone for dynamic insertion and deletion.
use super::{
    Algorithm, VectorField,
    quantized::{Calibration, Point},
};
use smallvec::SmallVec;
use std::{
    cmp::{Ordering, Reverse},
    collections::{BTreeMap, BTreeSet, BinaryHeap, HashSet},
    ops::Bound,
    sync::Arc,
};

type PointIds = SmallVec<[usize; 1]>;

struct Node {
    name: Arc<[u8]>,
    sequence: u64,
    coordinates: Point,
    links: Vec<Vec<usize>>,
}
#[derive(Copy, Clone)]
struct Candidate {
    distance: f64,
    sequence: u64,
    id: usize,
}
impl PartialEq for Candidate {
    fn eq(&self, rhs: &Self) -> bool {
        self.cmp(rhs) == Ordering::Equal
    }
}
impl Eq for Candidate {}
impl PartialOrd for Candidate {
    fn partial_cmp(&self, rhs: &Self) -> Option<Ordering> {
        Some(self.cmp(rhs))
    }
}
impl Ord for Candidate {
    fn cmp(&self, rhs: &Self) -> Ordering {
        self.distance
            .total_cmp(&rhs.distance)
            .then(self.sequence.cmp(&rhs.sequence))
            .then(self.id.cmp(&rhs.id))
    }
}

pub(super) struct Graph {
    field: VectorField,
    nodes: Vec<Option<Node>>,
    active: BTreeSet<usize>,
    vacant: Vec<usize>,
    names: BTreeMap<Arc<[u8]>, PointIds>,
    entry: Option<usize>,
    calibration: Option<Calibration>,
    insertions: u64,
}
impl Graph {
    pub fn new(field: VectorField, calibration: Option<Calibration>) -> Self {
        Self {
            field,
            nodes: Vec::new(),
            active: BTreeSet::new(),
            vacant: Vec::new(),
            names: BTreeMap::new(),
            entry: None,
            calibration,
            insertions: 0,
        }
    }
    pub fn calibration(&self) -> Option<&Calibration> {
        self.calibration.as_ref()
    }
    pub fn len(&self) -> usize {
        self.active.len()
    }
    pub(super) fn insertions(&self) -> u64 {
        self.insertions
    }
    pub(super) fn memory_bytes(&self) -> usize {
        use std::mem::{size_of, size_of_val};
        size_of::<Self>()
            + self.nodes.capacity() * size_of::<Option<Node>>()
            + self.vacant.capacity() * size_of::<usize>()
            + self.active.len() * size_of::<usize>()
            + self
                .names
                .iter()
                .map(|(key, ids)| {
                    size_of::<(Arc<[u8]>, PointIds)>()
                        + key.len()
                        + 2 * size_of::<usize>()
                        + if ids.spilled() {
                            ids.capacity() * size_of::<usize>()
                        } else {
                            0
                        }
                })
                .sum::<usize>()
            + self
                .nodes
                .iter()
                .flatten()
                .map(|node| {
                    node.coordinates.memory_bytes()
                        + node.links.capacity() * size_of::<Vec<usize>>()
                        + node
                            .links
                            .iter()
                            .map(|links| links.capacity() * size_of::<usize>())
                            .sum::<usize>()
                })
                .sum::<usize>()
            + match &self.calibration {
                Some(Calibration::Centered(values)) => size_of_val(values.as_slice()),
                _ => 0,
            }
    }
    fn node(&self, id: usize) -> &Node {
        self.nodes[id].as_ref().expect("live graph node")
    }
    fn dist(&self, a: &Point, b: &Point) -> f64 {
        a.distance(
            b,
            self.field.metric,
            self.field.precision,
            self.calibration.as_ref(),
        )
    }
    fn closest(
        &self,
        q: &Point,
        entry: usize,
        level: usize,
        window: usize,
        deadline: Option<std::time::Instant>,
    ) -> Vec<Candidate> {
        let first = Candidate {
            distance: self.dist(q, &self.node(entry).coordinates),
            sequence: self.node(entry).sequence,
            id: entry,
        };
        let mut seen = HashSet::from([entry]);
        let mut pending = BinaryHeap::from([Reverse(first)]);
        let mut best = BinaryHeap::from([first]);
        let mut visits = 0usize;
        while let Some(Reverse(current)) = pending.pop() {
            visits += 1;
            if visits & 63 == 0
                && deadline.is_some_and(|deadline| std::time::Instant::now() >= deadline)
            {
                break;
            }
            if best.len() == window && current > *best.peek().unwrap() {
                break;
            }
            let previous = (level == 0)
                .then(|| self.active.range(..current.id).next_back())
                .flatten();
            let next = (level == 0)
                .then(|| {
                    self.active
                        .range((Bound::Excluded(current.id), Bound::Unbounded))
                        .next()
                })
                .flatten();
            for &id in self.node(current.id).links[level]
                .iter()
                .chain(previous)
                .chain(next)
            {
                if !seen.insert(id) {
                    continue;
                }
                let n = Candidate {
                    distance: self.dist(q, &self.node(id).coordinates),
                    sequence: self.node(id).sequence,
                    id,
                };
                if best.len() < window || n < *best.peek().unwrap() {
                    best.push(n);
                    pending.push(Reverse(n));
                    if best.len() > window {
                        best.pop();
                    }
                }
            }
        }
        best.into_sorted_vec()
    }
    fn descend(
        &self,
        q: &Point,
        mut entry: usize,
        bottom: usize,
        deadline: Option<std::time::Instant>,
    ) -> usize {
        for level in (bottom + 1..self.node(entry).links.len()).rev() {
            entry = self.closest(q, entry, level, 1, deadline)[0].id;
        }
        entry
    }
    #[cfg(test)]
    pub fn nearest(&self, query: &[f64], limit: usize, window: usize) -> Vec<(Vec<u8>, f64)> {
        self.nearest_with_deadline(query, limit, window, super::QueryOptions::default())
            .unwrap()
    }
    pub fn nearest_with_deadline(
        &self,
        query: &[f64],
        limit: usize,
        window: usize,
        options: super::QueryOptions,
    ) -> std::io::Result<Vec<(Vec<u8>, f64)>> {
        options.check_deadline()?;
        let Some(entry) = self.entry else {
            return Ok(Vec::new());
        };
        let q = Point::new(self.field, Arc::from(query));
        options.check_deadline()?;
        let mut found = if self.field.training.is_some() && self.calibration.is_none() {
            // Tiered indexes retain a full-precision linear buffer during training.
            let mut found = Vec::with_capacity(self.active.len());
            for (ordinal, &id) in self.active.iter().enumerate() {
                if ordinal & 255 == 0 {
                    options.check_deadline()?;
                }
                found.push(Candidate {
                    id,
                    sequence: self.node(id).sequence,
                    distance: self.dist(&q, &self.node(id).coordinates),
                });
            }
            found.sort_unstable();
            found
        } else {
            let entry = self.descend(&q, entry, 0, options.deadline);
            self.closest(&q, entry, 0, window.max(limit).max(1), options.deadline)
        };
        options.check_deadline()?;
        // A point belongs to one document. The first point in distance order
        // is that document's best match. The caller grows the point window
        // until enough distinct matching documents survive the filter.
        if self.active.len() != self.names.len() {
            // Every point of a document shares one Arc. Avoid hashing a long
            // document name once per point during the nearest-neighbor scan.
            let mut seen = HashSet::new();
            found.retain(|p| seen.insert(Arc::as_ptr(&self.node(p.id).name)));
            options.check_deadline()?;
        }
        found.truncate(limit);
        Ok(found
            .into_iter()
            .map(|p| (self.node(p.id).name.to_vec(), p.distance))
            .collect())
    }
    fn prune(
        &self,
        id: usize,
        level: usize,
        candidates: impl IntoIterator<Item = usize>,
    ) -> Vec<usize> {
        let node = self.node(id);
        let mut seen = HashSet::new();
        let mut ranked = candidates
            .into_iter()
            .filter(|&v| v != id && seen.insert(v))
            .map(|v| Candidate {
                id: v,
                sequence: self.node(v).sequence,
                distance: self.dist(&node.coordinates, &self.node(v).coordinates),
            })
            .collect::<Vec<_>>();
        ranked.sort_unstable();
        let mut selected: Vec<usize> = Vec::new();
        let capacity = if self.field.algorithm == Algorithm::Hnsw && level == 0 {
            self.field.m * 2
        } else {
            self.field.m
        };
        let cap = capacity.saturating_sub(if level == 0 { 2 } else { 0 });
        for candidate in ranked {
            if selected.len() >= cap {
                break;
            }
            if self.field.algorithm == Algorithm::Hnsw
                || selected.iter().all(|&picked| {
                    1.2 * self.dist(
                        &self.node(picked).coordinates,
                        &self.node(candidate.id).coordinates,
                    ) > candidate.distance
                })
            {
                selected.push(candidate.id);
            }
        }
        selected
    }
    fn level(&self, name: &[u8], ordinal: usize) -> usize {
        if self.field.algorithm != Algorithm::Hnsw {
            return 0;
        }
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        name.hash(&mut h);
        if ordinal != 0 {
            ordinal.hash(&mut h);
        }
        ((h.finish().trailing_zeros() / self.field.m.ilog2().max(1)) as usize).min(24)
    }
    pub fn set_sequence(&mut self, name: &[u8], sequence: u64) {
        if let Some(ids) = self.names.get(name) {
            for &id in ids {
                self.nodes[id].as_mut().unwrap().sequence = sequence;
            }
        }
    }
    pub fn add(&mut self, name: &[u8], coordinates: Arc<[f64]>, sequence: u64) {
        let name = Arc::<[u8]>::from(name);
        let mut ids = PointIds::new();
        let dim = self.field.dim;
        if coordinates.len() == dim {
            ids.push(self.add_point(Arc::clone(&name), coordinates, sequence, 0));
        } else {
            debug_assert!(!coordinates.is_empty() && coordinates.len().is_multiple_of(dim));
            for (i, row) in coordinates.chunks_exact(dim).enumerate() {
                ids.push(self.add_point(Arc::clone(&name), Arc::from(row), sequence, i));
            }
        }
        self.names.insert(name, ids);
    }
    fn add_point(
        &mut self,
        name: Arc<[u8]>,
        coordinates: Arc<[f64]>,
        sequence: u64,
        ordinal: usize,
    ) -> usize {
        self.insertions = self.insertions.saturating_add(1);
        let mut point = Point::new(self.field, coordinates);
        if let Some(c) = &self.calibration {
            point.compress(c);
        }
        let level = self.level(&name, ordinal);
        let mut proposal = vec![Vec::new(); level + 1];
        if let Some(entry) = self.entry {
            let top = level.min(self.node(entry).links.len() - 1);
            let mut ep = self.descend(&point, entry, top, None);
            for l in (0..=top).rev() {
                let found = self.closest(&point, ep, l, self.field.ef_build, None);
                ep = found[0].id;
                proposal[l] = found.into_iter().map(|p| p.id).collect();
            }
        }
        let id = self.vacant.pop().unwrap_or(self.nodes.len());
        let node = Some(Node {
            name,
            sequence,
            coordinates: point,
            links: vec![Vec::new(); level + 1],
        });
        if id == self.nodes.len() {
            self.nodes.push(node);
        } else {
            self.nodes[id] = node;
        }
        self.active.insert(id);
        for (l, proposed) in proposal.into_iter().enumerate() {
            let links = self.prune(id, l, proposed);
            for &other in &links {
                let reverse = self.prune(
                    other,
                    l,
                    self.node(other).links[l].iter().copied().chain([id]),
                );
                self.nodes[other].as_mut().unwrap().links[l] = reverse;
            }
            self.nodes[id].as_mut().unwrap().links[l] = links;
        }
        if self.entry.is_none_or(|e| self.node(e).links.len() <= level) {
            self.entry = Some(id);
        }
        if self.calibration.is_none() && self.field.training.is_some_and(|n| self.active.len() >= n)
        {
            let calibration = Calibration::fit(
                self.field,
                self.nodes.iter().flatten().map(|n| &n.coordinates),
            );
            for n in self.nodes.iter_mut().flatten() {
                n.coordinates.compress(&calibration);
            }
            self.calibration = Some(calibration);
        }
        id
    }
    pub fn remove(&mut self, name: &[u8]) {
        let Some((owner, ids)) = self.names.remove_entry(name) else {
            return;
        };
        for id in &ids {
            self.active.remove(id);
        }
        // Repair incoming edges once per document. Keep removed points alive
        // while finding their surviving neighbors, then recycle every slot.
        let levels = ids.iter().map(|&i| self.node(i).links.len()).max().unwrap();
        for &other in &self.active {
            let top = levels.min(self.node(other).links.len());
            for l in 0..top {
                let old = &self.node(other).links[l];
                let removed = |&id: &usize| {
                    if ids.len() == 1 {
                        id == ids[0]
                    } else {
                        Arc::ptr_eq(&self.node(id).name, &owner)
                    }
                };
                if !old.iter().any(removed) {
                    continue;
                }
                let replacements = old
                    .iter()
                    .filter(|id| removed(id))
                    .flat_map(|&id| self.node(id).links[l].iter());
                let links = self.prune(
                    other,
                    l,
                    old.iter()
                        .chain(replacements)
                        .copied()
                        .filter(|id| !removed(id)),
                );
                self.nodes[other].as_mut().unwrap().links[l] = links;
            }
        }
        for id in ids {
            self.nodes[id] = None;
            self.vacant.push(id);
        }
        if self.entry.is_some_and(|id| self.nodes[id].is_none()) {
            self.entry = self
                .active
                .iter()
                .copied()
                .max_by_key(|&v| self.node(v).links.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::search::{Metric, Precision};

    #[test]
    fn multivector_document_is_ranked_once_and_all_points_are_recycled() {
        for algorithm in [Algorithm::Hnsw, Algorithm::Vamana] {
            let field = VectorField {
                algorithm,
                metric: Metric::L2,
                precision: Precision::Float32,
                dim: 2,
                m: 8,
                ef_build: 32,
                ef_search: 10,
                training: None,
            };
            let mut graph = Graph::new(field, None);
            let query = [0., 0.];
            graph.add(b"older", Arc::from([3., 0.]), 1);
            graph.add(b"multi", Arc::from([9., 0., 1., 0., 1., 0., 2., 0.]), 2);
            graph.add(b"tied", Arc::from([1., 0.]), 3);
            assert_eq!(
                graph.nearest(&query, 3, 10),
                vec![
                    (b"multi".to_vec(), 1.),
                    (b"tied".to_vec(), 1.),
                    (b"older".to_vec(), 9.)
                ]
            );
            graph.set_sequence(b"multi", 4);
            assert_eq!(graph.nearest(&query, 1, 10)[0].0, b"tied");
            graph.remove(b"multi");
            assert_eq!(graph.len(), 2);
            assert_eq!(graph.nearest(&query, 3, 10).len(), 2);
            graph.add(b"multi", Arc::from([7., 0., 4., 0.]), 5);
            assert_eq!(graph.nodes.len(), 6);
            assert_eq!(graph.nearest(&query, 3, 10)[2], (b"multi".to_vec(), 16.));
            for name in [b"tied".as_slice(), b"older", b"multi"] {
                graph.remove(name);
            }
            assert_eq!(graph.len(), 0);
            assert!(graph.nearest(&query, 3, 10).is_empty());
        }
    }

    #[test]
    fn hnsw_preserves_float64_distances_and_logical_tie_order() {
        let field = VectorField {
            algorithm: Algorithm::Hnsw,
            metric: Metric::L2,
            precision: Precision::Float64,
            dim: 2,
            m: 8,
            ef_build: 32,
            ef_search: 10,
            training: None,
        };
        let mut precise = Graph::new(field, None);
        let close = 1. + 2f64.powi(-40);
        precise.add(b"earlier", Arc::from([1., 0.]), 1);
        precise.add(b"nearest", Arc::from([close, 0.]), 2);
        assert_eq!(
            precise.nearest(&[close, 0.], 1, 10),
            vec![(b"nearest".to_vec(), 0.)]
        );

        let mut tied = Graph::new(field, None);
        tied.add(b"z", Arc::from([1., 0.]), 1);
        tied.add(b"a", Arc::from([1., 0.]), 2);
        assert_eq!(tied.nearest(&[1., 0.], 1, 10)[0].0, b"z");
        tied.set_sequence(b"z", 3);
        assert_eq!(tied.nearest(&[1., 0.], 1, 10)[0].0, b"a");
        tied.remove(b"a");
        tied.add(b"b", Arc::from([1., 0.]), 4);
        assert_eq!(tied.nearest(&[1., 0.], 1, 10)[0].0, b"z");
    }

    #[test]
    fn both_graphs_train_replace_vectors_and_repair_deleted_nodes() {
        for algorithm in [Algorithm::Vamana, Algorithm::Hnsw] {
            let f = VectorField {
                algorithm,
                metric: Metric::L2,
                precision: Precision::Float32,
                dim: 3,
                m: 12,
                ef_build: 36,
                ef_search: 20,
                training: Some(64),
            };
            let mut g = Graph::new(f, None);
            for n in 0..160u32 {
                g.add(
                    &n.to_be_bytes(),
                    Arc::from([f64::from(n), f64::from(n % 7), f64::from(n % 9)]),
                    u64::from(n),
                );
            }
            assert!(g.calibration.is_some());
            assert!(
                g.nodes
                    .iter()
                    .flatten()
                    .all(|n| matches!(n.coordinates, Point::Codes { .. }))
            );
            // The global model clamps out-of-range vectors. Query within the calibration set.
            let nearest = g.nearest(&[23., 2., 5.], 3, 36);
            assert_eq!(nearest[0].0, 23u32.to_be_bytes());
            for n in 0..160u32 {
                if n % 4 != 3 {
                    g.remove(&n.to_be_bytes());
                }
            }
            let closest = g.nearest(&[23., 2., 5.], 7, 36);
            assert_eq!(closest[0].0, 23u32.to_be_bytes());
            assert!(
                closest
                    .iter()
                    .all(|(k, _)| u32::from_be_bytes(k.as_slice().try_into().unwrap()) % 4 == 3)
            );
            g.remove(&23u32.to_be_bytes());
            g.add(b"replacement", Arc::from([23., 2., 5.]), 160);
            assert_eq!(g.nearest(&[23., 2., 5.], 1, 36)[0].0, b"replacement");
            if algorithm == Algorithm::Hnsw {
                assert!(g.nodes.iter().flatten().any(|n| n.links.len() > 1));
            }
        }
    }
}
