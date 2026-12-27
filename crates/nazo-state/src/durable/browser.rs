//! Exclusive, synchronous writer. Keep threaded and filesystem-only operations private.
use super::{ByteStore, Committer, Instant, Recovery, SystemTime, WriteStore, io};
use crate::native::Native;

pub struct BrowserWal(WriteStore);

impl BrowserWal {
    pub fn open(
        mut file: impl io::Read + io::Seek,
        length: u64,
        append: impl Fn(&[u8]) -> io::Result<()> + Send + Sync + 'static,
    ) -> io::Result<(Self, u64)> {
        let mut inner = ByteStore::new(1);
        let end = if length == 0 {
            append(crate::journal::MAGIC)?;
            crate::journal::MAGIC.len() as u64
        } else {
            Recovery::new(&mut inner, None, SystemTime::now(), Instant::now())
                .ordinary(&mut file)?
                .unwrap_or(length)
        };
        inner.mark_native_expiry_rebuild();
        #[cfg(feature = "search")]
        if inner.contains_key(crate::native::catalog::SEARCH) {
            inner.rebuild_search_cache();
        }
        Ok((
            Self(WriteStore {
                inner,
                journal: Committer::single_writer(append),
                checkpoint: parking_lot::Mutex::new(None),
                #[cfg(feature = "fixed-clock")]
                clock: None,
            }),
            end,
        ))
    }

    /// Stop reads and writes after an out-of-band host I/O failure.
    pub fn fence(&self) {
        self.0.journal.fence();
    }
    pub fn healthy(&self) -> io::Result<()> {
        self.0.healthy()
    }
    pub fn checkpoint(&mut self, dst: impl io::Write) -> io::Result<()> {
        self.0.export_wal(dst)
    }
    pub fn native(&self) -> Native<impl crate::native::NativeBackend + '_> {
        Native::new(&self.0)
    }
    pub fn database(&self, id: u64) -> Native<impl crate::native::NativeBackend + '_> {
        crate::Keyspace::select(&self.0, id)
    }
    /// Keep filesystem and threaded store operations private to the adapter.
    #[cfg(feature = "search")]
    pub fn index_snapshot(
        &self,
        previous: &[crate::native::search::ShardStamp],
        visit: &mut crate::native::search::ShardVisit<'_>,
    ) -> io::Result<Vec<crate::native::search::ShardStamp>> {
        self.0.index_snapshot(previous, visit)
    }
    pub fn put(&self, key: &[u8], value: &[u8], at: Option<Instant>) -> io::Result<()> {
        self.0.put(key, value, at)
    }
    pub fn read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.0.read(key, f)
    }
    pub fn delete(&self, key: &[u8]) -> io::Result<bool> {
        Ok(self.0.remove(key)?.is_some())
    }
}
