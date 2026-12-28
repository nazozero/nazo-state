//! Search owns document bindings and scoring. DiskANN owns links and indexed
//! coordinates. Only FLOAT64 retains original rows for full-precision scoring.
use super::{
    Algorithm, Metric, Precision, VectorField,
    quantized::{Calibration, Point, Scale},
    selection::Names,
};
use crate::native::ann;
use diskann_inmem::{Index, Metric as Distance, repr::Full};
use hashbrown::HashTable;
use std::{cmp::Ordering, collections::HashSet, io, sync::Arc};
const LINK_BATCH: usize = 16;

struct Node {
    name: Arc<[u8]>,
    sequence: u64,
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

enum Links {
    Float(Index<Full<f32>, u32>),
    Scalar(Index<Full<i8>, u32>, Vec<Scale>),
}

impl Links {
    fn insert(
        &mut self,
        id: usize,
        point: &Point,
        pending: Option<&mut Vec<u32>>,
    ) -> io::Result<()> {
        fn insert<T: diskann_inmem::repr::FullPrecision>(
            index: &Index<Full<T>, u32>,
            id: usize,
            values: &[T],
            pending: Option<&mut Vec<u32>>,
        ) -> io::Result<()> {
            let writer = index.write().map_err(io::Error::other)?;
            if let Some(slots) = pending {
                slots.push(writer.set(values, id as u32).map_err(io::Error::other)?);
            } else {
                writer.insert(values, id as u32).map_err(io::Error::other)?;
            }
            Ok(())
        }
        match self {
            Self::Float(index) => insert(index, id, &point.route(), pending)?,
            Self::Scalar(index, scales) => {
                let Point::Codes { bytes, scale } = point else {
                    unreachable!()
                };
                insert(index, id, bytes, pending)?;
                if id >= scales.len() {
                    scales.resize(id + 1, *scale);
                }
                scales[id] = *scale;
            }
        }
        Ok(())
    }
    fn delete(&self, id: u32) -> io::Result<()> {
        match self {
            Self::Float(index) => index.write().map_err(io::Error::other)?.delete(&id),
            Self::Scalar(index, _) => index.write().map_err(io::Error::other)?.delete(&id),
        }
        .map_err(io::Error::other)?;
        Ok(())
    }
}

pub(super) struct Graph {
    field: VectorField,
    nodes: Vec<Option<Node>>,
    vacant: Vec<usize>,
    // Reverse lookup stores only a slot. The node owns the shared key.
    slots: HashTable<u32>,
    hash: ahash::RandomState,
    documents: usize,
    points: Vec<Option<Point>>,
    index: Option<Box<Links>>,
    // Slots below this cursor (including holes) have passed through DiskANN.
    linked: usize,
    calibration: Option<Calibration>,
    insertions: u64,
}
impl Graph {
    pub fn new(field: VectorField, calibration: Option<Calibration>) -> Self {
        Self {
            field,
            nodes: Vec::new(),
            vacant: Vec::new(),
            slots: HashTable::new(),
            hash: Default::default(),
            documents: 0,
            points: Vec::new(),
            index: None,
            linked: 0,
            calibration,
            insertions: 0,
        }
    }
    pub fn calibration(&self) -> Option<&Calibration> {
        self.calibration.as_ref()
    }
    pub fn len(&self) -> usize {
        self.nodes.len() - self.vacant.len()
    }
    pub(super) fn insertions(&self) -> u64 {
        self.insertions
    }

    // DiskANN allocates in segments. Deleting a point frees its slot, not the segment.
    pub(super) fn storage_bytes(&self) -> usize {
        let index_bytes = match self.index.as_deref() {
            Some(Links::Float(index)) => index.allocated_bytes(),
            Some(Links::Scalar(index, scales)) => {
                index.allocated_bytes() + scales.capacity() * size_of::<Scale>()
            }
            None => 0,
        };
        // Only a split field can have some live slots without a local row.
        let rows = if self.points.is_empty() {
            0
        } else if self.linked == 0 || self.field.precision == Precision::Float64 {
            self.len()
        } else {
            self.len()
                - match self.index.as_deref().unwrap() {
                    Links::Float(index) => index.len(),
                    Links::Scalar(index, _) => index.len(),
                }
        };
        let coordinates = index_bytes + rows * self.row_bytes();
        self.slots.allocation_size()
            + self.nodes.capacity() * size_of::<Option<Node>>()
            + self.vacant.capacity() * size_of::<usize>()
            + self.points.capacity() * size_of::<Option<Point>>()
            + coordinates
    }
    pub(super) fn memory_bytes(&self) -> usize {
        use std::mem::size_of_val;
        size_of::<Self>()
            + self.storage_bytes()
            + match &self.calibration {
                Some(Calibration::Centered(values)) => size_of_val(values.as_slice()),
                _ => 0,
            }
    }

    fn node(&self, id: usize) -> &Node {
        self.nodes[id].as_ref().unwrap()
    }

    fn row_bytes(&self) -> usize {
        let width = if self.calibration.is_some() {
            1
        } else if self.field.precision == Precision::Float64 {
            size_of::<f64>()
        } else {
            size_of::<f32>()
        };
        self.field.dim * width
    }

    fn scan_limit(&self) -> usize {
        // A wider search visits more neighbors. Bound the equivalent scan
        // by coordinate work, per-row overhead and the shared storage cap.
        // At EF 100, 100D crosses over near 1K rows and 384D near 256.
        // Start linking just before that crossover.
        let budget = self.field.ef_search.saturating_mul(768);
        let rows = (budget / self.field.dim.max(64)).clamp(64, 1024);
        let limit = rows.min(ann::flat_limit(
            self.row_bytes(),
            self.calibration.is_some(),
        ));
        // Start early enough to finish by the first insert over the scan
        // budget. Keep exact ranking throughout the transfer.
        limit - limit / LINK_BATCH
    }

    pub(super) fn prefer_scan(&self, hits: usize, limit: usize, window: usize) -> bool {
        // With H hits in N documents, finding K matches by post-filtering
        // takes roughly K*N/H candidates. Compare without rounding or division.
        // A filter can also include documents with no vectors in this field.
        hits <= self.documents
            && (self.linked < self.nodes.len()
                || hits <= window
                || (hits as u64).pow(2) <= limit as u64 * self.documents as u64)
    }

    #[cfg(test)]
    pub fn nearest(&self, query: &[f64], limit: usize, window: usize) -> Vec<(Vec<u8>, f64)> {
        self.nearest_with_deadline(query, limit, window, None, super::QueryOptions::default())
            .unwrap()
            .into_iter()
            .map(|(name, score)| (name.to_vec(), score))
            .collect()
    }
    pub fn nearest_with_deadline(
        &self,
        query: &[f64],
        limit: usize,
        window: usize,
        selected: Option<&Names<'_>>,
        options: super::QueryOptions,
    ) -> std::io::Result<Vec<(&[u8], f64)>> {
        options.check_deadline()?;

        let size = self.len();
        if size == 0 || limit == 0 {
            return Ok(Vec::new());
        }
        let q = Point::new(self.field, Arc::from(query));
        let width = window.max(limit).min(size);
        let metric = self.field.metric;
        let distance = |id: usize| {
            q.distance(
                self.points[id].as_ref().unwrap(),
                metric,
                self.field.precision,
                self.calibration.as_ref(),
            )
        };
        let mut found = match self.index.as_deref() {
            Some(Links::Float(index)) => {
                // EF controls traversal. Full-precision single-point fields
                // need only the winning IDs, plus the boundary for ties.
                let count = if self.field.precision != Precision::Float64 && size == self.documents
                {
                    limit.min(width)
                } else {
                    width
                };
                self.candidates(
                    index,
                    &q.route(),
                    (count, width),
                    selected,
                    options,
                    |id, raw| {
                        if let (Point::Float(q), Some(raw)) = (&q, raw) {
                            metric.score_f32(
                                q.iter().copied().zip(
                                    raw.as_chunks::<4>()
                                        .0
                                        .iter()
                                        .copied()
                                        .map(f32::from_ne_bytes),
                                ),
                            )
                        } else {
                            distance(id)
                        }
                    },
                )?
            }
            Some(Links::Scalar(index, scales)) => {
                let model = self.calibration.as_ref().unwrap();
                let Point::Float(values) = &q else {
                    unreachable!()
                };
                let bytes = model.probe(metric, &q);
                self.candidates(
                    index,
                    &bytes,
                    (width, width),
                    selected,
                    options,
                    |id, raw| {
                        let Some(raw) = raw else { return distance(id) };
                        let scale = scales[id];
                        metric.score_f32(
                            values.iter().copied().zip(
                                raw.iter()
                                    .enumerate()
                                    .map(|(i, &code)| scale.decode(i, code as i8, model)),
                            ),
                        )
                    },
                )?
            }
            None => self.scan(selected, options, |id| Ok(distance(id)))?,
        };
        // One point per document needs only a sorted result prefix.
        let distinct = selected.is_some() || size == self.documents;
        if distinct && found.len() > limit {
            found.select_nth_unstable(limit);
            found.truncate(limit);
        }
        found.sort_unstable();
        options.check_deadline()?;
        // A point belongs to one document. The first point in distance order
        // is that document's best match. The caller grows the point window
        // until enough distinct matching documents survive the filter.
        if !distinct {
            // Every point of a document shares one Arc. Avoid hashing a long
            // document name once per point during the nearest-neighbor scan.
            let mut seen = HashSet::new();
            found.retain(|p| seen.insert(Arc::as_ptr(&self.node(p.id).name)));
            options.check_deadline()?;
        }
        found.truncate(limit);
        Ok(found
            .into_iter()
            .map(|p| (self.node(p.id).name.as_ref(), p.distance))
            .collect())
    }

    fn candidates<T: diskann_inmem::repr::FullPrecision>(
        &self,
        index: &Index<Full<T>, u32>,
        q: &[T],
        (count, width): (usize, usize),
        selected: Option<&Names<'_>>,
        options: super::QueryOptions,
        score: impl Fn(usize, Option<&[u8]>) -> f64,
    ) -> io::Result<Vec<Candidate>> {
        let reader = index.read().map_err(io::Error::other)?;
        let distance = |id: usize| {
            if id >= self.linked {
                return Ok(score(id, None));
            }
            reader
                .with_vector_bytes(&(id as u32), |raw| score(id, Some(raw)))
                .ok_or_else(|| io::Error::other("missing indexed vector"))
        };
        // A broad traversal visits most points anyway and can miss isolated points.
        if self.linked < self.nodes.len() || selected.is_some() || width >= self.len().div_ceil(2) {
            return self.scan(selected, options, distance);
        }
        let mut hits = ann::search(&reader, q, (count + 1).min(width), width, None)?;
        // DiskANN orders equal distances by slot, Search by document sequence.
        if hits.len() > count && hits.len() < width && hits[count - 1].1 == hits[count].1 {
            hits = ann::search(&reader, q, width, width, None)?;
        }
        let mut found = Vec::with_capacity(hits.len());
        for (external, _) in hits {
            let id = external as usize;
            found.push(Candidate {
                id,
                sequence: self.node(id).sequence,
                distance: distance(id)?,
            });
        }
        Ok(found)
    }

    fn scan(
        &self,
        selected: Option<&Names<'_>>,
        options: super::QueryOptions,
        distance: impl Fn(usize) -> io::Result<f64>,
    ) -> io::Result<Vec<Candidate>> {
        let mut found =
            Vec::with_capacity(selected.map_or(self.len(), |keys| keys.len().min(self.documents)));
        if let Some(keys) = selected {
            // The posting list identifies documents. Reduce multi-value JSON
            // fields here so a document costs only one result slot.
            for (i, &key) in keys.iter().enumerate() {
                if i % 256 == 0 {
                    options.check_deadline()?;
                }
                let mut ids = self
                    .slots
                    .iter_hash(self.hash.hash_one(key))
                    .map(|&id| id as usize)
                    .filter(|&id| self.node(id).name.as_ref() == key);
                let Some(id) = ids.next() else {
                    continue;
                };
                let mut best = distance(id)?;
                for (j, other) in ids.enumerate() {
                    if j % 256 == 0 {
                        options.check_deadline()?;
                    }
                    let next = distance(other)?;
                    if next.total_cmp(&best).is_lt() {
                        best = next;
                    }
                }
                found.push(Candidate {
                    id,
                    sequence: self.node(id).sequence,
                    distance: best,
                });
            }
        } else {
            for (id, node) in self.nodes.iter().enumerate() {
                if id % 256 == 0 {
                    options.check_deadline()?;
                }
                if let Some(node) = node {
                    found.push(Candidate {
                        id,
                        sequence: node.sequence,
                        distance: distance(id)?,
                    });
                }
            }
        }
        Ok(found)
    }

    pub fn set_sequence(&mut self, name: &[u8], sequence: u64) {
        for &id in self.slots.iter_hash(self.hash.hash_one(name)) {
            let node = self.nodes[id as usize].as_mut().unwrap();
            if node.name.as_ref() == name {
                node.sequence = sequence;
            }
        }
    }
    // Only an unpublished refresh can defer edges. Each source occurs once
    // in a snapshot, so its slots cannot be recycled before linking finishes.
    pub(super) fn link_stored(&self, slots: &[u32]) -> io::Result<()> {
        if slots.is_empty() {
            return Ok(());
        }
        let links = self.index.as_deref().unwrap();
        ann::build_rows(slots.len(), |i| {
            match links {
                Links::Float(index) => index
                    .write()
                    .map_err(io::Error::other)?
                    .link_stored(slots[i]),
                Links::Scalar(index, _) => index
                    .write()
                    .map_err(io::Error::other)?
                    .link_stored(slots[i]),
            }
            .map_err(io::Error::other)
        })
    }

    pub(super) fn add_document(
        &mut self,
        name: &Arc<[u8]>,
        coordinates: Arc<[f64]>,
        sequence: u64,
        mut pending: Option<&mut Vec<u32>>,
    ) -> io::Result<()> {
        let dim = self.field.dim;
        let hash = self.hash.hash_one(name.as_ref());
        let mut add = |row| -> io::Result<()> {
            let id = self.add_point(name.clone(), row, sequence, pending.as_deref_mut())?;
            let slot = u32::try_from(id).map_err(|_| io::Error::other("too many vector points"))?;
            self.slots.insert_unique(hash, slot, |&id| {
                self.hash
                    .hash_one(self.nodes[id as usize].as_ref().unwrap().name.as_ref())
            });
            Ok(())
        };
        if coordinates.len() == dim {
            add(coordinates)?;
        } else {
            debug_assert!(!coordinates.is_empty() && coordinates.len().is_multiple_of(dim));
            for row in coordinates.chunks_exact(dim) {
                add(Arc::from(row))?;
            }
        }
        self.documents += 1;
        Ok(())
    }
    fn add_point(
        &mut self,
        name: Arc<[u8]>,
        coordinates: Arc<[f64]>,
        sequence: u64,
        pending: Option<&mut Vec<u32>>,
    ) -> io::Result<usize> {
        self.insertions = self.insertions.saturating_add(1);
        let mut point = Point::new(self.field, coordinates);
        if let Some(c) = &self.calibration {
            point = point.compressed(c);
        }
        let ready = self.index.is_some() && self.linked == self.nodes.len();
        let id = self.vacant.pop().unwrap_or(self.nodes.len());
        let node = Some(Node { name, sequence });
        if id == self.nodes.len() {
            self.nodes.push(node);
        } else {
            self.nodes[id] = node;
        }
        let indexed = ready || id < self.linked;
        if indexed {
            self.index.as_mut().unwrap().insert(id, &point, pending)?;
            if ready {
                self.linked = self.nodes.len();
                if self.field.precision != Precision::Float64 {
                    return Ok(id);
                }
            }
        }
        let row = (!indexed || self.field.precision == Precision::Float64).then_some(point);
        if id == self.points.len() {
            self.points.push(row);
        } else {
            self.points[id] = row;
        }
        if ready {
            return Ok(id);
        }
        if let Some(n) = self.field.training {
            if self.calibration.is_none() && self.len() >= n {
                let c = Calibration::fit(self.field, self.points.iter().flatten());
                for point in self.points.iter_mut().flatten() {
                    *point = point.compressed(&c);
                }
                self.calibration = Some(c);
            }
            if self.calibration.is_none() {
                return Ok(id);
            }
        }
        if self.index.is_none() && self.len() > self.scan_limit() {
            self.index = Some(Box::new(self.new_index()?));
        }
        // Progress only on writes. Reads can handle a split field indefinitely.
        if let Some(index) = &mut self.index {
            let end = (self.linked + LINK_BATCH).min(self.nodes.len());
            while self.linked < end {
                let slot = &mut self.points[self.linked];
                if let Some(point) = slot {
                    index.insert(self.linked, point, None)?;
                    if self.field.precision != Precision::Float64 {
                        *slot = None;
                    }
                }
                self.linked += 1;
            }
            if self.linked == self.nodes.len() && self.field.precision != Precision::Float64 {
                self.points = Vec::new();
            }
        }
        Ok(id)
    }
    fn new_index(&self) -> io::Result<Links> {
        let metric = match self.field.metric {
            Metric::L2 => Distance::L2,
            Metric::Ip => Distance::InnerProduct,
            Metric::Cosine => Distance::CosineNormalized,
        };
        let degree = if self.field.algorithm == Algorithm::Hnsw {
            self.field.m * 2
        } else {
            self.field.m
        };
        let first = self.points.iter().flatten().next().unwrap();
        let width = self.field.ef_build;
        Ok(match first {
            Point::Codes { bytes, .. } => {
                let metric = if metric == Distance::CosineNormalized {
                    Distance::Cosine
                } else {
                    metric
                };
                Links::Scalar(
                    ann::create(bytes.clone(), metric, degree, width)?,
                    Vec::with_capacity(self.nodes.len()),
                )
            }
            _ => Links::Float(ann::create(
                first.route().into_owned().into_boxed_slice(),
                metric,
                degree,
                width,
            )?),
        })
    }
    pub fn remove(&mut self, name: &[u8]) -> io::Result<()> {
        let hash = self.hash.hash_one(name);
        let before = self.len();
        while let Ok(entry) = self.slots.find_entry(hash, |&id| {
            self.nodes[id as usize].as_ref().unwrap().name.as_ref() == name
        }) {
            let id = entry.remove().0 as usize;
            if id < self.linked {
                self.index.as_ref().unwrap().delete(id as u32)?;
            }
            if !self.points.is_empty() {
                self.points[id] = None;
            }
            self.nodes[id] = None;
            self.vacant.push(id);
        }
        if before != self.len() {
            self.documents -= 1;
            if self.len() == 0 {
                self.slots = HashTable::new();
                self.index = None;
                self.linked = 0;
                self.points = Vec::new();
                self.nodes = Vec::new();
                self.vacant = Vec::new();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/native/search/graph.rs"]
mod tests;
