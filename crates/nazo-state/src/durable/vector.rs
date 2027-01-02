//! Journal admission and failure fencing for resident vector operations.
use super::{Bytes, Operation, PersistentStore};
use std::io;

impl<const SYNC: bool> PersistentStore<SYNC> {
    pub(super) fn read_vector<R>(
        &self,
        read: impl FnOnce(&crate::ByteStore) -> io::Result<R>,
    ) -> io::Result<R> {
        self.healthy()?;
        let result = read(&self.inner)?;
        // A transaction may have failed while this reader waited for a shard.
        self.healthy()?;
        Ok(result)
    }
}
impl<const SYNC: bool> crate::native::vector::DiskAnnBackend for PersistentStore<SYNC> {
    fn vec_vadd(
        &self,
        key: &[u8],
        member: &[u8],
        vector: &[f32],
        opt: crate::native::VectorAdd<'_>,
    ) -> io::Result<Option<bool>> {
        self.healthy()?;
        let vbytes = super::wire::vector_payload(
            vector,
            opt.reduce.unwrap_or(vector.len()),
            opt.m,
            opt.ef,
            opt.quantization as u8,
        )?;
        let res = self.inner.vec_vadd_with_wal(
            key,
            member,
            vector,
            opt,
            |deadline, no_evict| {
                let expires_at = super::wire::vector_deadline(deadline, || self.times())?;
                let op = super::wire::vector_delta(
                    key,
                    member,
                    Some(&vbytes),
                    opt.attr,
                    expires_at,
                    no_evict,
                );
                self.append(&[op])
            },
            |_| self.journal.fence(),
        )?;
        self.healthy()?;
        Ok(res)
    }

    fn vec_vrem(&self, key: &[u8], member: &[u8]) -> io::Result<Option<bool>> {
        self.healthy()?;
        let res = self.inner.vec_vrem_with_wal(
            key,
            member,
            |deadline, no_evict| {
                let expires_at = super::wire::vector_deadline(deadline, || self.times())?;
                let op = super::wire::vector_delta(key, member, None, None, expires_at, no_evict);
                self.append(&[op])
            },
            || self.append(&[Operation::Delete { key: Bytes(key) }]),
            |_| self.journal.fence(),
        )?;
        self.healthy()?;
        Ok(res)
    }

    fn vec_vsetattr(&self, key: &[u8], member: &[u8], attr: &[u8]) -> io::Result<Option<bool>> {
        self.healthy()?;
        let res = self.inner.vec_vsetattr_with_wal(
            key,
            member,
            attr,
            |deadline, no_evict| {
                let expires_at = super::wire::vector_deadline(deadline, || self.times())?;
                let op =
                    super::wire::vector_delta(key, member, None, Some(attr), expires_at, no_evict);
                self.append(&[op])
            },
            |_| self.journal.fence(),
        )?;
        self.healthy()?;
        Ok(res)
    }

    fn vec_vgetattr(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<Vec<u8>>>> {
        self.read_vector(|store| store.vec_vgetattr(key, member))
    }
    fn vec_vemb(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<Vec<f32>>>> {
        self.read_vector(|store| store.vec_vemb(key, member))
    }
    fn vec_vemb_raw(
        &self,
        key: &[u8],
        member: &[u8],
    ) -> io::Result<Option<Option<crate::native::VectorRaw>>> {
        self.read_vector(|store| store.vec_vemb_raw(key, member))
    }
    fn vec_vlinks(
        &self,
        key: &[u8],
        member: &[u8],
    ) -> io::Result<Option<Option<crate::native::VectorNeighbors>>> {
        self.read_vector(|store| store.vec_vlinks(key, member))
    }
    fn vec_vrange(
        &self,
        key: &[u8],
        start: &[u8],
        end: &[u8],
        count: i64,
    ) -> io::Result<Option<Vec<Vec<u8>>>> {
        self.read_vector(|store| store.vec_vrange(key, start, end, count))
    }
    fn vec_vrandmember(&self, key: &[u8], count: i64) -> io::Result<Option<Vec<Vec<u8>>>> {
        self.read_vector(|store| store.vec_vrandmember(key, count))
    }
    fn vec_vismember(&self, key: &[u8], member: &[u8]) -> io::Result<Option<bool>> {
        self.read_vector(|store| store.vec_vismember(key, member))
    }
    fn vec_vinfo(&self, key: &[u8]) -> io::Result<Option<crate::native::VectorInfo>> {
        self.read_vector(|store| store.vec_vinfo(key))
    }
    fn vec_vcard(&self, key: &[u8]) -> io::Result<Option<usize>> {
        self.read_vector(|store| store.vec_vcard(key))
    }
    fn vec_vdim(&self, key: &[u8]) -> io::Result<Option<usize>> {
        self.read_vector(|store| store.vec_vdim(key))
    }
    fn vec_vsearch(
        &self,
        key: &[u8],
        query: crate::native::VectorQuery<'_>,
        opt: &crate::native::VectorSearch<'_>,
    ) -> io::Result<Option<Option<Vec<crate::native::VectorHit>>>> {
        self.read_vector(|store| store.vec_vsearch(key, query, opt))
    }
}
