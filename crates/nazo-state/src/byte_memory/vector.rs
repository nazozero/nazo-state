//! Shard-locked native DiskANN vector operations on `ByteStore`.
//! Enforces strict post-WAL error propagation (`on_post_wal_err`), atomic last-element
//! `VREM` key deletion under `table.write()`, O(1) `Totals` accounting, and WATCH touch.

use super::{ByteStore, Table, table::resident::ResidentVector};
#[cfg(feature = "persistence")]
use crate::native::Quantization;
use crate::native::{
    VectorAdd, VectorHit, VectorInfo, VectorNeighbors, VectorQuery, VectorRaw, VectorSearch,
    vector::{
        DiskAnnBackend,
        diskann_store::{NativeVector, check_add, is_canonical_vector, is_legacy_vector},
    },
};
use std::{io, sync::Arc, time::Instant};

impl ByteStore {
    pub(in crate::byte_memory) fn install_vector_locked(
        &self,
        table: &mut Table,
        hash: u64,
        key: &[u8],
        nv: Arc<NativeVector>,
        deadline: Option<Instant>,
        no_evict: bool,
    ) -> Option<super::table::RetiredPayload> {
        let rv = ResidentVector::new(nv, key, self.totals.clone());
        let old = table.install_vector(&self.hash, hash, key, rv, deadline, no_evict);
        self.note(&self.shards[self.shard_id(hash)], key, deadline);
        old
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
            let _retired;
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
                    _retired = self.install_vector_locked(&mut table, hash, key, nv, at, no_evict);
                }
            }
        }
        Ok(())
    }

    // EXEC applies edits in place under the table write guard. Keep the
    // corresponding read guard through the operation, including a full search.
    pub(crate) fn with_vector<R>(
        &self,
        key: &[u8],
        missing: Option<R>,
        read: impl FnOnce(&NativeVector) -> io::Result<R>,
    ) -> io::Result<Option<R>> {
        let (hash, shard) = self.write_route(key);
        let now = Instant::now();
        let mut table = self.shards[shard].table.read();
        loop {
            let Some(bucket) = table.find(hash, key) else {
                return Ok(missing);
            };
            if table.set_deadline_at(bucket).is_some_and(|at| at <= now) {
                return Ok(missing);
            }
            if let Some(rv) = table.resident_vector(bucket) {
                return read(&rv.inner).map(Some);
            }
            let raw = table.physical_entry(bucket).value;
            if !is_canonical_vector(raw) {
                if is_legacy_vector(raw) {
                    return Ok(None);
                }
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "WRONGTYPE Operation against a key holding the wrong kind of value",
                ));
            }
            drop(table);
            self.promote_canonical_if_needed(shard, hash, key, now)?;
            table = self.shards[shard].table.read();
        }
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
        if vector.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR invalid vector specification",
            ));
        }
        let (hash, shard) = self.write_route(key);

        let apply = |nv: &NativeVector, deadline, no_evict| {
            check_add(nv.dim, nv.input_dim, nv.enc, nv.m, vector, opt)?;
            // Encoding validates the projected norm before the WAL can record it.
            let encoded = nv.encode_input(vector)?;
            commit_wal(deadline, no_evict)?;
            nv.add_encoded(member, encoded, opt.attr)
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
        self.promote_canonical_if_needed(shard, hash, key, Instant::now())?;
        // Key lifecycle changes, image invalidation and WATCH publication
        // require the exclusive guard. Recheck the current binding under it.
        let _retired;
        let mut table = self.shards[shard].table.write();
        let now = Instant::now();
        if let Some(bucket) = table.find(hash, key) {
            if table.set_deadline_at(bucket).is_some_and(|at| at <= now) {
                _retired = table.remove(bucket);
            } else if let Some(rv) = table.resident_vector(bucket) {
                let added = apply(
                    &rv.inner,
                    table.set_deadline_at(bucket),
                    table.bucket_protected(bucket),
                )?;
                _retired = table.invalidate_vector(bucket);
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
        let added = apply(&nv, None, false)?;
        table.touch(key);
        self.install_vector_locked(&mut table, hash, key, nv, None, false);
        Ok(Some(added))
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
        let _retired;
        let mut table = self.shards[shard].table.write();
        let Some(bucket) = table.find(hash, key) else {
            return Ok(Some(false));
        };
        if table.set_deadline_at(bucket).is_some_and(|at| at <= now) {
            _retired = self.reclaim_expired_locked(&mut table, key, bucket);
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
        let nv = &rv.inner;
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
                    _retired = table.remove(bucket);
                } else {
                    _retired = table.invalidate_vector(bucket);
                    table.modified(bucket);
                }
                table.touch(key);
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
        let _retired;
        let mut table = self.shards[shard].table.write();
        let Some(bucket) = table.find(hash, key) else {
            return Ok(Some(false));
        };
        if table.set_deadline_at(bucket).is_some_and(|at| at <= now) {
            _retired = self.reclaim_expired_locked(&mut table, key, bucket);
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
        let nv = &rv.inner;
        if !nv.vismember(member) {
            return Ok(Some(false));
        }
        commit_wal(
            table.set_deadline_at(bucket),
            table.bucket_protected(bucket),
        )?;
        match nv.vsetattr(member, attr) {
            Ok(ok) => {
                _retired = table.invalidate_vector(bucket);
                table.modified(bucket);
                table.touch(key);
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
        mono: Instant,
    ) -> io::Result<()> {
        let (hash, shard) = self.write_route(key);
        // The entire replay shares a clock sample. A later Renew can still
        // depend on a copied image whose deadline passed during open.
        self.promote_canonical_if_needed(shard, hash, key, mono)?;
        let mut table = self.shards[shard].table.write();
        match op {
            1 => {
                let enc = Quantization::from_byte(enc_u8)?;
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
                    drop(table.invalidate_vector(bucket));
                    table.set_deadline(bucket, deadline);
                    self.note(&self.shards[shard], key, deadline);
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
                        drop(table.remove(bucket));
                    } else {
                        drop(table.invalidate_vector(bucket));
                    }
                }
            }
            3 => {
                if let Some(bucket) = table.find(hash, key)
                    && let Some(rv) = table.resident_vector(bucket)
                {
                    let _ = rv.inner.vsetattr(member, attr.unwrap_or(&[]))?;
                    drop(table.invalidate_vector(bucket));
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
        self.with_vector(key, Some(None), |nv| Ok(nv.vgetattr(member)))
    }
    fn vec_vemb(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<Vec<f32>>>> {
        self.with_vector(key, Some(None), |nv| nv.vemb(member))
    }
    fn vec_vemb_raw(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<VectorRaw>>> {
        self.with_vector(key, Some(None), |nv| nv.vemb_raw(member))
    }
    fn vec_vlinks(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<VectorNeighbors>>> {
        self.with_vector(key, Some(None), |nv| nv.vlinks(member))
    }
    fn vec_vrange(
        &self,
        key: &[u8],
        start: &[u8],
        end: &[u8],
        count: i64,
    ) -> io::Result<Option<Vec<Vec<u8>>>> {
        self.with_vector(key, Some(Vec::new()), |nv| nv.vrange(start, end, count))
    }
    fn vec_vrandmember(&self, key: &[u8], count: i64) -> io::Result<Option<Vec<Vec<u8>>>> {
        self.with_vector(key, Some(Vec::new()), |nv| nv.vrandmember(count))
    }
    fn vec_vismember(&self, key: &[u8], member: &[u8]) -> io::Result<Option<bool>> {
        self.with_vector(key, Some(false), |nv| Ok(nv.vismember(member)))
    }
    fn vec_vinfo(&self, key: &[u8]) -> io::Result<Option<VectorInfo>> {
        self.with_vector(key, None, |nv| Ok(nv.info()))
    }
    fn vec_vcard(&self, key: &[u8]) -> io::Result<Option<usize>> {
        self.with_vector(key, Some(0), |nv| Ok(nv.len()))
    }
    fn vec_vdim(&self, key: &[u8]) -> io::Result<Option<usize>> {
        self.with_vector(key, Some(0), |nv| Ok(nv.dim))
    }
    fn vec_vsearch(
        &self,
        key: &[u8],
        query: VectorQuery<'_>,
        opt: &VectorSearch<'_>,
    ) -> io::Result<Option<Option<Vec<VectorHit>>>> {
        self.with_vector(key, Some(None), |nv| nv.vsearch(query, opt).map(Some))
    }
}
