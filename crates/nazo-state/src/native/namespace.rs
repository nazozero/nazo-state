//! Map container operations over the same DB namespace as byte access.
use super::SetBackend;
use crate::{DatabaseId, time::Instant};
use std::io;

#[doc(hidden)]
pub trait ContainerNamespace {
    fn database_id(&self) -> DatabaseId;
    fn physical_store(&self) -> Option<&dyn SetBackend>;
}

impl<T: ContainerNamespace> SetBackend for T {
    #[cfg(feature = "vector")]
    fn vector_backend(&self) -> Option<&dyn super::vector::DiskAnnBackend> {
        // Each mapped operation resolves the physical backend once and
        // returns None when the caller should use its byte path.
        Some(self)
    }
    fn put_hash_field(&self, key: &[u8], field: &[u8], value: &[u8]) -> Option<io::Result<usize>> {
        let backend = self.physical_store()?;
        self.database_id()
            .with_key(key, |k| backend.put_hash_field(k, field, value))
    }
    fn store_score(&self, key: &[u8], m: &[u8], s: Option<f64>) -> Option<io::Result<usize>> {
        let b = self.physical_store()?;
        self.database_id().with_key(key, |k| b.store_score(k, m, s))
    }
    fn edit_sequence(
        &self,
        key: &[u8],
        edit: super::SequenceEdit<'_, '_>,
    ) -> Option<io::Result<()>> {
        let backend = self.physical_store()?;
        self.database_id()
            .with_key(key, |k| backend.edit_sequence(k, edit))
    }
    fn edit_scores(&self, key: &[u8], edit: &mut super::ScoreEdit<'_>) -> Option<io::Result<()>> {
        let backend = self.physical_store()?;
        self.database_id()
            .with_key(key, |k| backend.edit_scores(k, edit))
    }
    fn read_hash(
        &self,
        key: &[u8],
        read: &mut dyn FnMut(super::HashSource<'_>),
    ) -> Option<io::Result<()>> {
        let backend = self.physical_store()?;
        self.database_id()
            .with_key(key, |k| backend.read_hash(k, read))
    }
    fn edit_hash(&self, key: &[u8], edit: &mut super::HashEdit<'_>) -> Option<io::Result<()>> {
        let backend = self.physical_store()?;
        self.database_id()
            .with_key(key, |k| backend.edit_hash(k, edit))
    }

    fn staged_members(&self, key: &[u8]) -> Option<&dyn super::StagedMembers> {
        self.database_id()
            .with_key(key, |k| self.physical_store()?.staged_members(k))
    }
    fn staged_set(&self, key: &[u8]) -> Option<(usize, Option<Instant>)> {
        self.database_id()
            .with_key(key, |k| self.physical_store()?.staged_set(k))
    }
    fn change_staged_deadline(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: &mut dyn FnMut(Option<Instant>) -> bool,
    ) -> Option<bool> {
        self.database_id().with_key(key, |k| {
            self.physical_store()?.change_staged_deadline(k, at, accept)
        })
    }
    fn pop_staged(
        &self,
        key: &[u8],
        count: usize,
        random: &mut dyn FnMut(usize) -> usize,
    ) -> Option<io::Result<Vec<Vec<u8>>>> {
        self.database_id()
            .with_key(key, |k| self.physical_store()?.pop_staged(k, count, random))
    }
    fn stage_set(
        &self,
        plan: super::SetPlan<'_>,
        run: &mut super::SetRun<'_>,
    ) -> Option<io::Result<()>> {
        let backend = self.physical_store()?;
        self.database_id().with_keys(plan.physical, |physical| {
            backend.stage_set(super::SetPlan { physical, ..plan }, run)
        })
    }
    fn pop_resident(
        &self,
        key: &[u8],
        random: &mut dyn FnMut(usize) -> usize,
        out: &mut Vec<u8>,
    ) -> Option<io::Result<usize>> {
        let backend = self.physical_store()?;
        self.database_id()
            .with_key(key, |k| backend.pop_resident(k, random, out))
    }
    fn intersection(
        &self,
        keys: &[&[u8]],
        limit: usize,
        visit: Option<super::SetMemberVisit<'_>>,
    ) -> io::Result<Option<usize>> {
        let Some(backend) = self.physical_store() else {
            return Ok(None);
        };
        self.database_id()
            .with_keys(keys, |ks| backend.intersection(ks, limit, visit))
    }
    fn visit_resident(&self, key: &[u8], visit: &mut dyn FnMut(super::SetView)) -> io::Result<()> {
        let Some(backend) = self.physical_store() else {
            return Ok(());
        };
        self.database_id()
            .with_key(key, |k| backend.visit_resident(k, visit))
    }
    fn change_set_index(&self, key: &[u8], xs: &[&[u8]], add: bool) -> Option<io::Result<usize>> {
        let backend = self.physical_store()?;
        self.database_id()
            .with_key(key, |k| backend.change_set_index(k, xs, add))
    }
}

#[cfg(feature = "vector")]
mod vectors {
    use super::*;
    use crate::native::vector::{
        DiskAnnBackend, VectorAdd, VectorHit, VectorInfo, VectorNeighbors, VectorQuery, VectorRaw,
        VectorSearch,
    };

    macro_rules! mapped {
        ($name:ident($($arg:ident: $ty:ty),*) -> $out:ty) => {
            fn $name(&self, key: &[u8], $($arg: $ty),*) -> io::Result<Option<$out>> {
                let Some(v) = self.physical_store().and_then(SetBackend::vector_backend) else {
                    return Ok(None);
                };
                self.database_id().with_key(key, |k| v.$name(k, $($arg),*))
            }
        };
    }

    impl<T: ContainerNamespace> DiskAnnBackend for T {
        mapped!(vec_vadd(member: &[u8], vector: &[f32], opt: VectorAdd<'_>) -> bool);
        mapped!(vec_vrem(member: &[u8]) -> bool);
        mapped!(vec_vsetattr(member: &[u8], attr: &[u8]) -> bool);
        mapped!(vec_vgetattr(member: &[u8]) -> Option<Vec<u8>>);
        mapped!(vec_vemb(member: &[u8]) -> Option<Vec<f32>>);
        mapped!(vec_vemb_raw(member: &[u8]) -> Option<VectorRaw>);
        mapped!(vec_vlinks(member: &[u8]) -> Option<VectorNeighbors>);
        mapped!(vec_vrange(start: &[u8], end: &[u8], count: i64) -> Vec<Vec<u8>>);
        mapped!(vec_vrandmember(count: i64) -> Vec<Vec<u8>>);
        mapped!(vec_vismember(member: &[u8]) -> bool);
        mapped!(vec_vinfo() -> VectorInfo);
        mapped!(vec_vcard() -> usize);
        mapped!(vec_vdim() -> usize);
        mapped!(
            vec_vsearch(query: VectorQuery<'_>, opt: &VectorSearch<'_>) -> Option<Vec<VectorHit>>
        );
    }
}
