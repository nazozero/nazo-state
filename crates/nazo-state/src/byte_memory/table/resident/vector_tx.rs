//! A transaction reads staged members over the resident graph and commits
//! the ordered operations as a single container delta.

use crate::native::{
    Quantization, VectorAdd, VectorHit, VectorInfo, VectorNeighbors, VectorQuery, VectorRaw,
    VectorSearch,
    vector::{
        PreparedQuery,
        diskann_store::{
            NativeVector, StagedAttrs, VectorTxOp, filter_range, projection, rank_boundary,
            sample_limits, sample_members, staged_projection,
        },
    },
};
use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};

struct StagedEntry {
    // The append-only operation list owns the input, including pre-REDUCE values.
    add: usize,
    attr: Option<Arc<[u8]>>,
}

pub(super) struct Pending<'a> {
    pub(super) base: Option<&'a Arc<NativeVector>>,
    pub(super) deadline: Option<Instant>,
    pub(super) dim: usize,
    pub(super) input_dim: usize,
    pub(super) m: usize,
    pub(super) ef: usize,
    pub(super) enc: Quantization,
    // A new generation needs the first projected row as its graph seed.
    // Existing sets only retain it on a read of that same operation.
    first_projection: OnceCell<Vec<f32>>,
    staged_adds: BTreeMap<Arc<[u8]>, StagedEntry>,
    staged_rems: BTreeSet<Arc<[u8]>>,
    staged_attrs: StagedAttrs,
    pub(super) ops: Vec<VectorTxOp>,
    reset: bool,
    pub(super) count: usize,
}

impl<'a> Pending<'a> {
    fn from_existing(nv: &'a Arc<NativeVector>, deadline: Option<Instant>) -> Self {
        Self {
            base: Some(nv),
            deadline,
            dim: nv.dim,
            input_dim: nv.input_dim,
            m: nv.m,
            ef: nv.ef,
            enc: nv.enc,
            first_projection: OnceCell::new(),
            staged_adds: BTreeMap::new(),
            staged_rems: BTreeSet::new(),
            staged_attrs: BTreeMap::new(),
            ops: Vec::new(),
            reset: false,
            count: nv.len(),
        }
    }

    pub(super) fn empty() -> Self {
        Self {
            base: None,
            deadline: None,
            dim: 0,
            input_dim: 0,
            m: 16,
            ef: 200,
            enc: Quantization::Q8,
            first_projection: OnceCell::new(),
            staged_adds: BTreeMap::new(),
            staged_rems: BTreeSet::new(),
            staged_attrs: BTreeMap::new(),
            ops: Vec::new(),
            reset: false,
            count: 0,
        }
    }

    fn base_has(&self, member: &[u8]) -> bool {
        self.base.is_some_and(|nv| nv.vismember(member))
    }

    pub(super) fn vismember(&self, member: &[u8]) -> bool {
        if self.staged_adds.contains_key(member) {
            return true;
        }
        if self.staged_rems.contains(member) {
            return false;
        }
        self.base_has(member)
    }

    pub(super) fn vcard(&self) -> usize {
        self.count
    }

    pub(super) fn vdim(&self) -> usize {
        self.dim
    }

    pub(super) fn vinfo(&self) -> Option<VectorInfo> {
        if self.count == 0 {
            return None;
        }
        let mut info = if let Some(nv) = self.base {
            let mut info = nv.info();
            if info.attrs != 0 {
                // The three key sets are disjoint. Replace the base contribution
                // of each touched member once, even after repeated edits.
                info.attrs -= self
                    .staged_adds
                    .keys()
                    .chain(&self.staged_rems)
                    .chain(self.staged_attrs.keys())
                    .filter(|member| nv.has_attr(member))
                    .count();
            }
            info
        } else {
            VectorInfo {
                encoding: self.enc,
                m: self.m,
                dim: self.dim,
                input: self.input_dim,
                count: self.count,
                level: 1,
                attrs: 0,
                uid: 0,
                serial: 0,
            }
        };
        info.count = self.count;
        info.serial = info.serial.wrapping_add(self.ops.len() as u64);
        info.attrs += self
            .staged_adds
            .values()
            .filter(|e| e.attr.is_some())
            .count()
            + self.staged_attrs.values().flatten().count();
        Some(info)
    }

    pub(super) fn vadd(
        &mut self,
        member: &[u8],
        vector: &[f32],
        opt: VectorAdd<'_>,
    ) -> io::Result<bool> {
        if vector.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR invalid vector specification",
            ));
        }
        if self.dim == 0 {
            let target_dim = opt.reduce.unwrap_or(vector.len());
            if target_dim == 0 || target_dim > vector.len() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "ERR invalid REDUCE dimension",
                ));
            }
            self.first_projection =
                OnceCell::from(staged_projection(vector, target_dim, None)?.into_owned());
            self.dim = target_dim;
            self.input_dim = vector.len();
            self.m = opt.m.max(2);
            self.ef = opt.ef.max(1);
            self.enc = opt.quantization;
        } else {
            crate::native::vector::diskann_store::check_add(
                self.dim,
                self.input_dim,
                self.enc,
                self.m,
                vector,
                opt,
            )?;
            staged_projection(
                vector,
                self.dim,
                self.base.and_then(|nv| nv.projection.as_deref()),
            )?;
        }

        let existed = self.vismember(member);
        let attr = opt.attr.map(Arc::<[u8]>::from);
        let effective_attr = VectorAdd::resolve_attr(attr.clone(), || {
            if !existed {
                return None;
            }
            self.staged_attr(member).map_or_else(
                || self.base.and_then(|nv| nv.vgetattr(member)).map(Arc::from),
                |attr| attr.cloned(),
            )
        });
        if !existed {
            self.count += 1;
        }
        self.staged_rems.remove(member);
        self.staged_attrs.remove(member);
        let member = Arc::<[u8]>::from(member);
        self.staged_adds.insert(
            member.clone(),
            StagedEntry {
                add: self.ops.len(),
                attr: effective_attr,
            },
        );
        self.ops.push(VectorTxOp::Add {
            member,
            vector: vector.to_vec(),
            attr,
        });
        Ok(!existed)
    }

    pub(super) fn remove_key(&mut self) -> bool {
        if self.count == 0 {
            return false;
        }
        *self = Self::empty();
        self.reset = true;
        true
    }

    pub(super) fn vrem(&mut self, member: &[u8]) -> io::Result<bool> {
        if !self.vismember(member) {
            return Ok(false);
        }
        if self.count == 1 {
            return Ok(self.remove_key());
        }
        self.count -= 1;
        self.staged_adds.remove(member);
        self.staged_attrs.remove(member);
        let member = Arc::<[u8]>::from(member);
        self.staged_rems.insert(member.clone());
        self.ops.push(VectorTxOp::Rem { member });
        Ok(true)
    }

    pub(super) fn vsetattr(&mut self, member: &[u8], attr: &[u8]) -> io::Result<bool> {
        if !self.vismember(member) {
            return Ok(false);
        }
        let attr = Arc::<[u8]>::from(attr);
        let val = (!attr.is_empty()).then(|| attr.clone());
        let member = Arc::<[u8]>::from(member);
        if let Some(entry) = self.staged_adds.get_mut(&member) {
            entry.attr = val;
        } else {
            self.staged_attrs.insert(member.clone(), val);
        }
        self.ops.push(VectorTxOp::SetAttr { member, attr });
        Ok(true)
    }

    pub(super) fn vgetattr(&self, member: &[u8]) -> Option<Vec<u8>> {
        if self.staged_rems.contains(member) {
            return None;
        }
        self.staged_attr(member).map_or_else(
            || self.base.and_then(|nv| nv.vgetattr(member)),
            |attr| attr.map(|bytes| bytes.to_vec()),
        )
    }

    // Outer None leaves the base untouched. Inner None explicitly clears an attribute.
    fn staged_attr(&self, member: &[u8]) -> Option<Option<&Arc<[u8]>>> {
        self.staged_adds
            .get(member)
            .map(|entry| &entry.attr)
            .or_else(|| self.staged_attrs.get(member))
            .map(Option::as_ref)
    }

    pub(super) fn vemb(&self, member: &[u8]) -> io::Result<Option<Vec<f32>>> {
        Ok(self.vemb_raw(member)?.map(|raw| raw.decode(self.dim)))
    }

    fn encoded(&self, entry: &StagedEntry) -> io::Result<VectorRaw> {
        let VectorTxOp::Add { vector, .. } = &self.ops[entry.add] else {
            unreachable!("staged vector must reference an add");
        };
        let matrix = self.base.and_then(|nv| nv.projection.as_deref());
        if entry.add == 0 && (self.dim != self.input_dim || matrix.is_some()) {
            let values = self
                .first_projection
                .get_or_init(|| projection(vector, self.dim, matrix).into_owned());
            return VectorRaw::encode(self.enc, self.dim, values, None);
        }
        VectorRaw::encode(self.enc, self.dim, vector, matrix)
    }

    pub(super) fn vemb_raw(&self, member: &[u8]) -> io::Result<Option<VectorRaw>> {
        if let Some(entry) = self.staged_adds.get(member) {
            return self.encoded(entry).map(Some);
        }
        if self.staged_rems.contains(member) {
            return Ok(None);
        }
        match self.base {
            Some(nv) => nv.vemb_raw(member),
            None => Ok(None),
        }
    }

    fn overlay<'m>(&'m self, mut names: Vec<&'m [u8]>) -> Vec<&'m [u8]> {
        names.retain(|name| {
            !self.staged_rems.contains(*name) && !self.staged_adds.contains_key(*name)
        });
        names.extend(self.staged_adds.keys().map(Arc::as_ref));
        names
    }

    fn with_members<R>(&self, visit: impl FnOnce(Vec<&[u8]>) -> R) -> R {
        match self.base {
            Some(nv) => nv.with_members(|names| visit(self.overlay(names))),
            None => visit(self.overlay(Vec::new())),
        }
    }

    pub(super) fn vrange(&self, start: &[u8], end: &[u8], count: i64) -> io::Result<Vec<Vec<u8>>> {
        self.with_members(|names| filter_range(names, start, end, count))
    }

    pub(super) fn vrandmember(&self, count: i64) -> io::Result<Vec<Vec<u8>>> {
        if self.staged_adds.is_empty()
            && self.staged_rems.is_empty()
            && let Some(nv) = self.base
        {
            return nv.vrandmember(count);
        }
        if sample_limits(self.count, count)?.0 == 0 {
            return Ok(Vec::new());
        }
        self.with_members(|names| sample_members(names, count))
    }

    pub(super) fn vlinks(&self, member: &[u8]) -> io::Result<Option<VectorNeighbors>> {
        if !self.vismember(member) {
            return Ok(None);
        }
        if self.staged_adds.contains_key(member) {
            return Ok(Some(vec![Vec::new()]));
        }
        let Some(nv) = self.base else {
            return Ok(None);
        };
        if self.staged_rems.is_empty() && self.staged_adds.is_empty() {
            return nv.vlinks(member);
        }
        let Some(mut layers) = nv.vlinks(member)? else {
            return Ok(None);
        };
        // The graph has no edges for staged rows yet. Hide links to the old
        // nodes of removed or replaced members until the delta is applied.
        for layer in &mut layers {
            layer.retain(|(name, _)| {
                !self.staged_rems.contains(name.as_slice())
                    && !self.staged_adds.contains_key(name.as_slice())
            });
        }
        Ok(Some(layers))
    }

    pub(super) fn vsearch(
        &self,
        query: VectorQuery<'_>,
        opt: &VectorSearch<'_>,
    ) -> io::Result<Option<Vec<VectorHit>>> {
        if self.count == 0 {
            return Ok(None);
        }
        // Fast path: if no staged mutations touch this key, delegate directly to base DiskANN
        if self.ops.is_empty()
            && let Some(nv) = self.base
        {
            return Ok(Some(nv.vsearch(query, opt)?));
        }
        let mut query = PreparedQuery::new(
            query,
            self.dim,
            self.input_dim,
            self.enc,
            self.base.and_then(|nv| nv.projection.as_deref()),
            |name| Ok(self.vemb_raw(name)?.map(VectorRaw::into_embedding)),
        )?;
        // Only the layer that joins candidates may expand and rank a BIN tie.
        // Attribute-only edits leave the base search window and metric intact.
        let changed = !self.staged_rems.is_empty() || !self.staged_adds.is_empty();
        let window = query.limits(opt).0;
        let tie = if changed { query.tie.take() } else { None };
        let mut hits = if let Some(nv) = self.base {
            let base_opt = VectorSearch {
                count: if changed { window } else { opt.count },
                attributes: false,
                ..*opt
            };
            // Exclude old rows before selection. Overfetching shifts equal-distance
            // candidates even when the removed row was outside the window.
            let shadowed = self.staged_rems.iter().chain(self.staged_adds.keys());
            let mut hits = nv.vsearch_overlay(
                &query,
                &base_opt,
                &self.staged_attrs,
                self.count - self.staged_adds.len(),
                shadowed,
            )?;
            if opt.attributes {
                for hit in &mut hits {
                    hit.attr = self.vgetattr(&hit.member);
                }
            }
            if !changed {
                return Ok(Some(hits));
            }
            hits
        } else {
            Vec::new()
        };
        // A stable sort keeps base hits first on ties, followed by staged
        // members in byte order. Only materialize rows inside the BIN window.
        let owned = |member: &[u8], entry: &StagedEntry, score| VectorHit {
            member: member.to_vec(),
            score,
            attr: opt
                .attributes
                .then(|| entry.attr.as_deref().map(<[u8]>::to_vec))
                .flatten(),
        };
        let mut staged = Vec::new();
        for (member, entry) in &self.staged_adds {
            if let Some(filter) = opt.filter
                && !entry
                    .attr
                    .as_deref()
                    .is_some_and(|attr| filter.matches(attr))
            {
                continue;
            }
            if let Some(score) = query.score(self.dim, self.encoded(entry)?, opt) {
                if self.staged_adds.len() > window {
                    staged.push((member, entry, score));
                } else {
                    hits.push(owned(member, entry, score));
                }
            }
        }
        if !staged.is_empty() {
            staged.sort_by(|a, b| b.2.total_cmp(&a.2));
            hits.extend(
                staged
                    .into_iter()
                    .take(window)
                    .map(|(m, e, s)| owned(m, e, s)),
            );
        }
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        if let Some(values) = tie {
            hits.truncate(window);
            let mut error = None;
            rank_boundary(
                &mut hits,
                opt.count,
                |h| -h.score,
                |h| match self.vemb_raw(&h.member) {
                    Ok(Some(raw)) => query.mismatch(values, &raw.data),
                    Ok(None) => u32::MAX,
                    Err(e) => {
                        error = Some(e);
                        u32::MAX
                    }
                },
            );
            if let Some(e) = error {
                return Err(e);
            }
        }
        hits.truncate(opt.count);
        Ok(Some(hits))
    }
}

use super::{ContainerDelta, Effects};
use std::{cell::RefCell, time::Instant};

pub(super) struct RowPending<'a> {
    pub(super) row: usize,
    pub(super) key: &'a [u8],
    pub(super) state: RefCell<Pending<'a>>,
    expires_at: Option<Instant>,
    no_evict: bool,
    access: Option<crate::AccessState>,
    changed: fn(&[u8]),
}

impl<'a> RowPending<'a> {
    pub(super) fn new(
        row: usize,
        key: &'a [u8],
        base: Option<&'a Arc<NativeVector>>,
        expires_at: Option<Instant>,
        no_evict: bool,
        access: Option<crate::AccessState>,
        changed: fn(&[u8]),
    ) -> Self {
        let state = match base {
            Some(nv) => Pending::from_existing(nv, expires_at),
            None => Pending::empty(),
        };
        Self {
            row,
            key,
            state: RefCell::new(state),
            expires_at,
            no_evict,
            access,
            changed,
        }
    }

    pub(super) fn notify_changed(&self) {
        if let Some(access) = &self.access {
            if self.state.borrow().count == 0 {
                access.reset();
            } else {
                access.reference().modified();
            }
        }
        (self.changed)(self.key);
    }

    pub(super) fn metadata(&self) -> (usize, Option<Instant>) {
        let st = self.state.borrow();
        (st.count, st.deadline)
    }

    pub(super) fn effect(&self) -> io::Result<Option<crate::TransactionEdit>> {
        // Member indexes and their operations belong to the same overlay.
        // Drain both together, including on the public ScopedSets path.
        let st = self.state.replace(Pending::empty());
        if st.ops.is_empty() && !st.reset && self.expires_at == st.deadline {
            return Ok(None);
        }
        if st.count == 0 {
            return Ok(Some(crate::TransactionEdit::Value(crate::Change::Delete)));
        }
        Ok(Some(crate::TransactionEdit::ContainerDelta(Box::new(
            ContainerDelta {
                effects: Effects::Vector {
                    // A new key may follow a naturally expired generation.
                    // Emit Delete so the second WAL pass cannot revive it.
                    reset: st.base.is_none(),
                    ops: st.ops,
                    dim: st.dim,
                    input_dim: st.input_dim,
                    m: st.m,
                    ef: st.ef,
                    enc: st.enc as u8,
                    start_vec: if st.base.is_none() {
                        st.first_projection
                            .into_inner()
                            .expect("new vector set has a seed")
                    } else {
                        Vec::new()
                    },
                },
                // A new or recreated row gets its deadline from the first add.
                previous: if st.base.is_some() {
                    self.expires_at
                } else {
                    st.deadline
                },
                deadline: st.deadline,
                protected: !st.reset && self.no_evict,
                timed: false,
                len: 0,
                count: st.count,
                terms: 0,
                changed: true,
                access: self.access.as_ref().map(|a| a.word()),
            },
        ))))
    }
}
