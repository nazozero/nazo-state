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
        diskann_store::{NativeVector, is_vector_image},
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
        fixed: Option<Instant>,
    ) -> io::Result<()> {
        // Replay pins a single observation time. Live promotion rechecks the
        // current deadline after decoding without holding the shard guard.
        let expired = |at| at <= fixed.unwrap_or_else(Instant::now);
        let raw_opt = {
            let table = self.shards[shard].table.read();
            let Some(bucket) = table.find(hash, key) else {
                return Ok(());
            };
            if table.bucket_deadline(bucket).is_some_and(expired) {
                return Ok(());
            }
            if table.resident_vector(bucket).is_some() {
                return Ok(());
            }
            let entry = table.physical_entry(bucket);
            if is_vector_image(entry.value) {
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
                if table.bucket_deadline(bucket).is_some_and(expired) {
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
        loop {
            let (hash, table) = self.entry_guard(key);
            let Some(bucket) = table.find(hash, key) else {
                return Ok(missing);
            };
            if table
                .bucket_deadline(bucket)
                .is_some_and(|at| at <= Instant::now())
            {
                if !self.lazy_expiry_enabled() {
                    return Ok(missing);
                }
                drop(table);
                let _retired;
                let mut table = self.shards[self.shard_id(hash)].table.write();
                let Some(bucket) = table.find(hash, key) else {
                    return Ok(missing);
                };
                if table
                    .bucket_deadline(bucket)
                    .is_none_or(|at| at > Instant::now())
                {
                    continue;
                }
                _retired = self.reclaim_expired_locked(&mut table, key, bucket);
                return Ok(missing);
            }
            if let Some(rv) = table.resident_vector(bucket) {
                table.observe_bucket(bucket);
                return read(&rv.inner).map(Some);
            }
            let raw = table.physical_entry(bucket).value;
            if !is_vector_image(raw) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "WRONGTYPE Operation against a key holding the wrong kind of value",
                ));
            }
            drop(table);
            self.promote_canonical_if_needed(self.shard_id(hash), hash, key, None)?;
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
            // Encoding validates the projected norm before the WAL can record it.
            let encoded = nv.encode_add(vector, opt)?;
            nv.add_with_admission(
                member,
                encoded,
                opt.attr,
                || commit_wal(deadline, no_evict),
                &on_post_wal_err,
            )
        };
        {
            let table = self.shards[shard].table.read();
            // Access stamps are atomic. Only external observers need table.touch().
            if !table.needs_external_observation()
                && let Some(bucket) = table.find(hash, key)
                && let Some(rv) = table.resident_vector(bucket)
            {
                let _member = rv.inner.writer(member);
                let deadline = table.bucket_deadline(bucket);
                if !rv.has_image() && deadline.is_none_or(|at| at > Instant::now()) {
                    let added = apply(&rv.inner, deadline, table.bucket_protected(bucket))?;
                    table.modified(bucket);
                    return Ok(Some(added));
                }
            }
        }
        self.promote_canonical_if_needed(shard, hash, key, None)?;
        // Key lifecycle changes, image invalidation and WATCH publication
        // require the exclusive guard. Recheck the current binding under it.
        let _retired;
        let mut table = self.shards[shard].table.write();
        let now = Instant::now();
        if let Some(bucket) = table.find(hash, key) {
            if table.bucket_deadline(bucket).is_some_and(|at| at <= now) {
                _retired = table.remove(bucket);
            } else if let Some(rv) = table.resident_vector(bucket) {
                let added = apply(
                    &rv.inner,
                    table.bucket_deadline(bucket),
                    table.bucket_protected(bucket),
                )?;
                _retired = table.invalidate_vector(bucket);
                table.modified(bucket);
                table.touch(key);
                return Ok(Some(added));
            } else if is_vector_image(table.physical_entry(bucket).value) {
                return Ok(None);
            } else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "WRONGTYPE Operation against a key holding the wrong kind of value",
                ));
            }
        }

        let target_dim = opt.reduce.unwrap_or(vector.len());
        let (nv, first) =
            NativeVector::from_first(vector, target_dim, opt.m, opt.ef, opt.quantization)?;
        commit_wal(None, false)?;
        let added = nv
            .add_encoded(member, first, opt.attr)
            .inspect_err(on_post_wal_err)?;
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
        self.edit_vector_member(key, member, |nv, deadline, protected| {
            if nv.len() == 1 {
                commit_delete_key()?;
                return Ok(0);
            }
            commit_delta(deadline, protected)?;
            nv.vrem(member).inspect_err(on_post_wal_err)?;
            Ok(nv.len())
        })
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
        self.edit_vector_member(key, member, |nv, deadline, protected| {
            commit_wal(deadline, protected)?;
            nv.vsetattr(member, attr).inspect_err(on_post_wal_err)?;
            Ok(nv.len())
        })
    }

    // Hold one exclusive guard from membership validation through publication.
    // Return the remaining cardinality. The final removal drops the whole key
    // after its WAL delete, without first editing a graph about to be retired.
    fn edit_vector_member(
        &self,
        key: &[u8],
        member: &[u8],
        edit: impl FnOnce(&NativeVector, Option<Instant>, bool) -> io::Result<usize>,
    ) -> io::Result<Option<bool>> {
        let (hash, shard) = self.write_route(key);
        self.promote_canonical_if_needed(shard, hash, key, None)?;
        let _retired;
        #[cfg(test)]
        super::tests::before_entry_lock();
        let mut table = self.shards[shard].table.write();
        let Some(bucket) = table.find(hash, key) else {
            return Ok(Some(false));
        };
        if table
            .bucket_deadline(bucket)
            .is_some_and(|at| at <= Instant::now())
        {
            _retired = self.reclaim_expired_locked(&mut table, key, bucket);
            return Ok(Some(false));
        }
        let Some(rv) = table.resident_vector(bucket) else {
            if is_vector_image(table.physical_entry(bucket).value) {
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
        let remaining = edit(
            nv,
            table.bucket_deadline(bucket),
            table.bucket_protected(bucket),
        )?;
        if remaining == 0 {
            _retired = table.remove(bucket);
        } else {
            _retired = table.invalidate_vector(bucket);
            table.modified(bucket);
        }
        table.touch(key);
        Ok(Some(true))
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
        self.promote_canonical_if_needed(shard, hash, key, Some(mono))?;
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
                if let Some(bucket) = table.find(hash, key)
                    && let Some(rv) = table.resident_vector(bucket)
                {
                    let nv = rv.inner.clone();
                    drop(table.invalidate_vector(bucket));
                    table.set_deadline(bucket, deadline);
                    self.note(&self.shards[shard], key, deadline);
                    table.set_no_evict(bucket, no_evict);
                    nv.vadd(member, &vec, attr)?;
                } else {
                    let (nv, first) = NativeVector::from_first(&vec, dim, m, ef, enc)?;
                    nv.add_encoded(member, first, attr)?;
                    self.install_vector_locked(&mut table, hash, key, nv, deadline, no_evict);
                }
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
