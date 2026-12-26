//! Shard-locked native DiskANN vector operations on `ByteStore`.
//! Enforces strict post-WAL error propagation (`on_post_wal_err`), atomic last-element
//! `VREM` key deletion under `table.write()`, O(1) `Totals` accounting, and WATCH touch.

use super::{ByteStore, Table, table::resident::Container, table::resident::ResidentVector};
#[cfg(feature = "persistence")]
use crate::native::vector::diskann_store::u8_to_quant;
use crate::native::{
    VectorAdd, VectorHit, VectorInfo, VectorNeighbors, VectorQuery, VectorRaw, VectorSearch,
    vector::{
        DiskAnnBackend,
        diskann_store::{NativeVector, check_add, is_canonical_vector, is_legacy_vector},
    },
};
use std::{io, sync::Arc, time::Instant};

pub(crate) enum VecLookup {
    Missing,
    Legacy,
    DiskAnn(Arc<NativeVector>),
}

impl ByteStore {
    pub(in crate::byte_memory) fn install_vector_locked(
        &self,
        table: &mut Table,
        hash: u64,
        key: &[u8],
        nv: Arc<NativeVector>,
        deadline: Option<Instant>,
        no_evict: bool,
    ) {
        let placeholder = [0u8; 256];
        let _ = table.put(&self.hash, hash, None, key, &placeholder, deadline);
        if let Some(bucket) = table.find(hash, key) {
            if no_evict {
                table.set_no_evict(bucket, true);
            }
            let suffix: Box<[u8]> = if key.len() > super::table::SHORT_KEY {
                key.to_vec().into_boxed_slice()
            } else {
                Box::new([])
            };
            let rv = ResidentVector::new(nv, suffix, self.totals.clone());
            let _ = table.install_directory(bucket, Container::Vector(rv));
        }
    }

    fn promote_canonical_if_needed(
        &self,
        shard: usize,
        hash: u64,
        key: &[u8],
        now: Instant,
    ) -> io::Result<()> {
        let raw_opt = {
            let table = self.shards[shard].table.read();
            let Some(bucket) = table.find(hash, key) else {
                return Ok(());
            };
            if table.set_deadline_at(bucket).is_some_and(|at| at <= now) {
                return Ok(());
            }
            if table.resident_vector(bucket).is_some() {
                return Ok(());
            }
            let entry = table.physical_entry(bucket);
            if is_canonical_vector(entry.value) {
                Some(entry.value.to_vec())
            } else {
                None
            }
        };
        if let Some(raw) = raw_opt {
            let nv = NativeVector::decode_canonical(&raw)?;
            let mut table = self.shards[shard].table.write();
            if let Some(bucket) = table.find(hash, key) {
                if table.resident_vector(bucket).is_some() {
                    return Ok(());
                }
                if table.set_deadline_at(bucket).is_some_and(|t| t <= now) {
                    return Ok(());
                }
                let entry = table.physical_entry(bucket);
                if entry.value == raw {
                    let (at, no_evict) = (entry.expires_at, entry.no_evict);
                    self.install_vector_locked(&mut table, hash, key, nv, at, no_evict);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn lookup_vector(&self, key: &[u8]) -> io::Result<VecLookup> {
        let (hash, shard) = self.write_route(key);
        let now = Instant::now();
        self.promote_canonical_if_needed(shard, hash, key, now)?;
        let table = self.shards[shard].table.read();
        let Some(bucket) = table.find(hash, key) else {
            return Ok(VecLookup::Missing);
        };
        if table.set_deadline_at(bucket).is_some_and(|at| at <= now) {
            return Ok(VecLookup::Missing);
        }
        if let Some(rv) = table.resident_vector(bucket) {
            return Ok(VecLookup::DiskAnn(rv.inner.clone()));
        }
        let entry = table.physical_entry(bucket);
        if is_legacy_vector(entry.value) {
            return Ok(VecLookup::Legacy);
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "WRONGTYPE Operation against a key holding the wrong kind of value",
        ))
    }

    /// Unified locked `VADD`: commits WAL before mutating memory, invalidates cached image,
    /// touches WATCH, and invokes `on_post_wal_err` (to fence WAL) if DiskANN apply fails.
    pub(crate) fn vec_vadd_with_wal<F, FE>(
        &self,
        key: &[u8],
        member: &[u8],
        vector: &[f32],
        opt: VectorAdd<'_>,
        commit_wal: F,
        on_post_wal_err: FE,
    ) -> io::Result<Option<bool>>
    where
        F: Fn(Option<Instant>, bool) -> io::Result<()>,
        FE: Fn(&io::Error),
    {
        if vector.is_empty() || vector.iter().any(|v| !v.is_finite()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR invalid vector specification",
            ));
        }
        let (hash, shard) = self.write_route(key);
        let now = Instant::now();
        self.promote_canonical_if_needed(shard, hash, key, now)?;

        let apply = |nv: &NativeVector, deadline, no_evict| {
            check_add(nv.dim, nv.input_dim, nv.enc, nv.m, vector, opt)?;
            commit_wal(deadline, no_evict)?;
            nv.vadd(member, vector, opt.attr)
                .inspect_err(&on_post_wal_err)
        };
        {
            let table = self.shards[shard].table.read();
            // Access stamps are atomic. Only external observers need table.touch().
            if !table.needs_external_observation()
                && let Some(bucket) = table.find(hash, key)
                && let Some(rv) = table.resident_vector(bucket)
            {
                let _member = rv.inner.writer(member);
                let deadline = table.set_deadline_at(bucket);
                if !rv.has_image() && deadline.is_none_or(|at| at > Instant::now()) {
                    let added = apply(&rv.inner, deadline, table.bucket_protected(bucket))?;
                    table.modified(bucket);
                    return Ok(Some(added));
                }
            }
        }
        // Key lifecycle changes, image invalidation and WATCH publication
        // require the exclusive guard. Recheck the current binding under it.
        let mut table = self.shards[shard].table.write();
        let now = Instant::now();
        if let Some(bucket) = table.find(hash, key) {
            if table.set_deadline_at(bucket).is_some_and(|at| at <= now) {
                let _ = table.remove(bucket);
            } else if let Some(rv) = table.resident_vector(bucket) {
                let added = apply(
                    &rv.inner,
                    table.set_deadline_at(bucket),
                    table.bucket_protected(bucket),
                )?;
                let _ = table.invalidate_vector(bucket);
                table.modified(bucket);
                table.touch(key);
                return Ok(Some(added));
            } else if is_legacy_vector(table.physical_entry(bucket).value) {
                return Ok(None);
            } else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "WRONGTYPE Operation against a key holding the wrong kind of value",
                ));
            }
        }

        let target_dim = opt.reduce.unwrap_or(vector.len());
        let nv = NativeVector::from_first(vector, target_dim, opt.m, opt.ef, opt.quantization)?;
        commit_wal(None, false)?;
        match nv.vadd(member, vector, opt.attr) {
            Ok(added) => {
                self.install_vector_locked(&mut table, hash, key, nv, None, false);
                #[cfg(feature = "key-watch")]
                table.watches.touch(key);
                Ok(Some(added))
            }
            Err(e) => {
                on_post_wal_err(&e);
                Err(e)
            }
        }
    }

    /// Unified locked `VREM`: holds `table.write()` across membership check, DiskANN delete,
    /// and last-element key removal so concurrent `VREM` can never leave a zombie empty key.
    pub(crate) fn vec_vrem_with_wal<FD, FDel, FE>(
        &self,
        key: &[u8],
        member: &[u8],
        commit_delta: FD,
        commit_delete_key: FDel,
        on_post_wal_err: FE,
    ) -> io::Result<Option<bool>>
    where
        FD: Fn(Option<Instant>, bool) -> io::Result<()>,
        FDel: Fn() -> io::Result<()>,
        FE: Fn(&io::Error),
    {
        let (hash, shard) = self.write_route(key);
        let now = Instant::now();
        self.promote_canonical_if_needed(shard, hash, key, now)?;
        let mut table = self.shards[shard].table.write();
        let Some(bucket) = table.find(hash, key) else {
            return Ok(Some(false));
        };
        if table.set_deadline_at(bucket).is_some_and(|at| at <= now) {
            let _ = table.remove(bucket);
            return Ok(Some(false));
        }
        let Some(rv) = table.resident_vector(bucket) else {
            if is_legacy_vector(table.physical_entry(bucket).value) {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "WRONGTYPE Operation against a key holding the wrong kind of value",
            ));
        };
        let nv = rv.inner.clone();
        if !nv.vismember(member) {
            return Ok(Some(false));
        }
        let (deadline, no_evict) = (
            table.set_deadline_at(bucket),
            table.bucket_protected(bucket),
        );
        let is_last = nv.len() <= 1;
        if is_last {
            commit_delete_key()?;
        } else {
            commit_delta(deadline, no_evict)?;
        }
        match nv.vrem(member) {
            Ok(removed) => {
                if is_last || nv.is_empty() {
                    let _ = table.remove(bucket);
                } else {
                    let _ = table.invalidate_vector(bucket);
                }
                #[cfg(feature = "key-watch")]
                table.watches.touch(key);
                Ok(Some(removed))
            }
            Err(e) => {
                on_post_wal_err(&e);
                Err(e)
            }
        }
    }

    pub(crate) fn vec_vsetattr_with_wal<F, FE>(
        &self,
        key: &[u8],
        member: &[u8],
        attr: &[u8],
        commit_wal: F,
        on_post_wal_err: FE,
    ) -> io::Result<Option<bool>>
    where
        F: Fn(Option<Instant>, bool) -> io::Result<()>,
        FE: Fn(&io::Error),
    {
        let (hash, shard) = self.write_route(key);
        let now = Instant::now();
        self.promote_canonical_if_needed(shard, hash, key, now)?;
        let mut table = self.shards[shard].table.write();
        let Some(bucket) = table.find(hash, key) else {
            return Ok(Some(false));
        };
        if table.set_deadline_at(bucket).is_some_and(|at| at <= now) {
            let _ = table.remove(bucket);
            return Ok(Some(false));
        }
        let Some(rv) = table.resident_vector(bucket) else {
            if is_legacy_vector(table.physical_entry(bucket).value) {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "WRONGTYPE Operation against a key holding the wrong kind of value",
            ));
        };
        let nv = rv.inner.clone();
        if !nv.vismember(member) {
            return Ok(Some(false));
        }
        commit_wal(
            table.set_deadline_at(bucket),
            table.bucket_protected(bucket),
        )?;
        match nv.vsetattr(member, attr) {
            Ok(ok) => {
                let _ = table.invalidate_vector(bucket);
                #[cfg(feature = "key-watch")]
                table.watches.touch(key);
                Ok(Some(ok))
            }
            Err(e) => {
                on_post_wal_err(&e);
                Err(e)
            }
        }
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn finish_vector_restore(
        &mut self,
        key: &[u8],
        pending: crate::native::vector::diskann_store::PendingVectorRestore,
        meta: &[u8],
        dir: Option<&std::path::Path>,
    ) -> io::Result<()> {
        let (deadline, no_evict) = (pending.deadline, pending.no_evict);
        let (nv, _used_graph) = pending.finish(meta, dir)?;
        #[cfg(test)]
        self.last_vector_restore_used_graph
            .store(_used_graph, std::sync::atomic::Ordering::Relaxed);
        let (hash, shard) = self.write_route(key);
        let mut table = self.shards[shard].table.write();
        self.install_vector_locked(&mut table, hash, key, nv, deadline, no_evict);
        Ok(())
    }

    #[cfg(all(test, feature = "persistence"))]
    pub(crate) fn last_vector_restore_used_graph(&self) -> bool {
        self.last_vector_restore_used_graph
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    #[cfg(feature = "persistence")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn replay_vector_delta(
        &mut self,
        key: &[u8],
        op: u8,
        member: &[u8],
        vector_bytes: &[u8],
        dim: usize,
        attr: Option<&[u8]>,
        m: usize,
        ef: usize,
        enc_u8: u8,
        deadline: Option<Instant>,
        no_evict: bool,
    ) -> io::Result<()> {
        let enc = u8_to_quant(enc_u8);
        let (hash, shard) = self.write_route(key);
        self.promote_canonical_if_needed(shard, hash, key, Instant::now())?;
        let mut table = self.shards[shard].table.write();
        match op {
            1 => {
                let vec: Vec<f32> = vector_bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&c| f32::from_le_bytes(c))
                    .collect();
                let nv = if let Some(bucket) = table.find(hash, key)
                    && let Some(rv) = table.resident_vector(bucket)
                {
                    let nv = rv.inner.clone();
                    table.set_deadline(bucket, deadline);
                    table.set_no_evict(bucket, no_evict);
                    nv
                } else {
                    let nv = NativeVector::from_first(&vec, dim, m, ef, enc)?;
                    self.install_vector_locked(
                        &mut table,
                        hash,
                        key,
                        nv.clone(),
                        deadline,
                        no_evict,
                    );
                    nv
                };
                let _ = nv.vadd(member, &vec, attr)?;
            }
            2 => {
                if let Some(bucket) = table.find(hash, key)
                    && let Some(rv) = table.resident_vector(bucket)
                {
                    let nv = rv.inner.clone();
                    let _ = nv.vrem(member)?;
                    if nv.is_empty() {
                        let _ = table.remove(bucket);
                    }
                }
            }
            3 => {
                if let Some(bucket) = table.find(hash, key)
                    && let Some(rv) = table.resident_vector(bucket)
                {
                    let _ = rv.inner.vsetattr(member, attr.unwrap_or(&[]))?;
                }
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "unknown vector delta",
                ));
            }
        }
        Ok(())
    }
}

impl DiskAnnBackend for ByteStore {
    fn vec_vadd(
        &self,
        key: &[u8],
        member: &[u8],
        vector: &[f32],
        opt: VectorAdd<'_>,
    ) -> io::Result<Option<bool>> {
        self.vec_vadd_with_wal(key, member, vector, opt, |_, _| Ok(()), |_| {})
    }
    fn vec_vrem(&self, key: &[u8], member: &[u8]) -> io::Result<Option<bool>> {
        self.vec_vrem_with_wal(key, member, |_, _| Ok(()), || Ok(()), |_| {})
    }
    fn vec_vsetattr(&self, key: &[u8], member: &[u8], attr: &[u8]) -> io::Result<Option<bool>> {
        self.vec_vsetattr_with_wal(key, member, attr, |_, _| Ok(()), |_| {})
    }
    fn vec_vgetattr(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<Vec<u8>>>> {
        match self.lookup_vector(key)? {
            VecLookup::Missing => Ok(Some(None)),
            VecLookup::Legacy => Ok(None),
            VecLookup::DiskAnn(nv) => Ok(Some(nv.vgetattr(member))),
        }
    }
    fn vec_vemb(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<Vec<f32>>>> {
        match self.lookup_vector(key)? {
            VecLookup::Missing => Ok(Some(None)),
            VecLookup::Legacy => Ok(None),
            VecLookup::DiskAnn(nv) => Ok(Some(nv.vemb(member)?)),
        }
    }
    fn vec_vemb_raw(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<VectorRaw>>> {
        match self.lookup_vector(key)? {
            VecLookup::Missing => Ok(Some(None)),
            VecLookup::Legacy => Ok(None),
            VecLookup::DiskAnn(nv) => Ok(Some(nv.vemb_raw(member)?)),
        }
    }
    fn vec_vlinks(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<VectorNeighbors>>> {
        match self.lookup_vector(key)? {
            VecLookup::Missing => Ok(Some(None)),
            VecLookup::Legacy => Ok(None),
            VecLookup::DiskAnn(nv) => Ok(Some(nv.vlinks(member)?)),
        }
    }
    fn vec_vrange(
        &self,
        key: &[u8],
        start: &[u8],
        end: &[u8],
        count: i64,
    ) -> io::Result<Option<Vec<Vec<u8>>>> {
        match self.lookup_vector(key)? {
            VecLookup::Missing => Ok(Some(Vec::new())),
            VecLookup::Legacy => Ok(None),
            VecLookup::DiskAnn(nv) => Ok(Some(nv.vrange(start, end, count)?)),
        }
    }
    fn vec_vrandmember(&self, key: &[u8], count: i64) -> io::Result<Option<Vec<Vec<u8>>>> {
        match self.lookup_vector(key)? {
            VecLookup::Missing => Ok(Some(Vec::new())),
            VecLookup::Legacy => Ok(None),
            VecLookup::DiskAnn(nv) => Ok(Some(nv.vrandmember(count)?)),
        }
    }
    fn vec_vismember(&self, key: &[u8], member: &[u8]) -> io::Result<Option<bool>> {
        match self.lookup_vector(key)? {
            VecLookup::Missing => Ok(Some(false)),
            VecLookup::Legacy => Ok(None),
            VecLookup::DiskAnn(nv) => Ok(Some(nv.vismember(member))),
        }
    }
    fn vec_vinfo(&self, key: &[u8]) -> io::Result<Option<VectorInfo>> {
        match self.lookup_vector(key)? {
            VecLookup::Missing | VecLookup::Legacy => Ok(None),
            VecLookup::DiskAnn(nv) => Ok(Some(nv.info())),
        }
    }
    fn vec_vcard(&self, key: &[u8]) -> io::Result<Option<usize>> {
        match self.lookup_vector(key)? {
            VecLookup::Missing => Ok(Some(0)),
            VecLookup::Legacy => Ok(None),
            VecLookup::DiskAnn(nv) => Ok(Some(nv.len())),
        }
    }
    fn vec_vdim(&self, key: &[u8]) -> io::Result<Option<usize>> {
        match self.lookup_vector(key)? {
            VecLookup::Missing => Ok(Some(0)),
            VecLookup::Legacy => Ok(None),
            VecLookup::DiskAnn(nv) => Ok(Some(nv.dim)),
        }
    }
    fn vec_vsearch(
        &self,
        key: &[u8],
        query: VectorQuery<'_>,
        opt: &VectorSearch<'_>,
    ) -> io::Result<Option<Option<Vec<VectorHit>>>> {
        match self.lookup_vector(key)? {
            VecLookup::Missing => Ok(Some(None)),
            VecLookup::Legacy => Ok(None),
            VecLookup::DiskAnn(nv) => Ok(Some(Some(nv.vsearch(query, opt)?))),
        }
    }
}
