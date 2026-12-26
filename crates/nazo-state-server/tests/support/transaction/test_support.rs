//! A deterministic storage-contract gate: run the complete command closure,
//! inspect its prepared side effects, then accept or reject the native commit.
#[cfg(feature = "cluster")]
use crate::engine::LiveRowVisitor;
use crate::{
    engine::Engine,
    resp::Args,
    session::{Delivery, Session, Waiters},
};
#[cfg(feature = "cluster")]
use nazo_state::{Change, EntryRef, TransactionEdit, TransactionRead};
use std::io;
#[cfg(feature = "cluster")]
use std::time::Instant;

#[cfg(feature = "cluster")]
pub(crate) struct RejectScope<'a, E> {
    pub(crate) inner: &'a E,
    pub(crate) before_commit: &'a dyn Fn() -> io::Result<()>,
}
#[cfg(feature = "cluster")]
impl<E: Engine> Engine for RejectScope<'_, E> {
    const ATOMIC_COMMANDS: bool = true;
    fn memory_view(&self) -> Option<&dyn nazo_state::MemoryIntrospection> {
        self.inner.memory_view()
    }
    fn native_durable(&self) -> bool {
        self.inner.native_durable()
    }
    fn observe_keys(&self, observer: &std::sync::Arc<nazo_state::KeyObserver>) -> io::Result<()> {
        self.inner.observe_keys(observer)
    }
    fn array_config(&self) -> nazo_state::native::ArrayConfig {
        self.inner.array_config()
    }
    fn set_array_config(&self, config: nazo_state::native::ArrayConfig) -> io::Result<()> {
        self.inner.set_array_config(config)
    }
    fn stream_config(&self) -> nazo_state::native::StreamConfig {
        self.inner.stream_config()
    }
    fn set_stream_config(&self, config: nazo_state::native::StreamConfig) -> io::Result<()> {
        self.inner.set_stream_config(config)
    }
    fn bitmap_default_roaring(&self) -> bool {
        self.inner.bitmap_default_roaring()
    }
    fn bitmap_roaring(&self) -> bool {
        self.inner.bitmap_roaring()
    }
    fn set_bitmap_default_roaring(&self, enabled: bool) -> io::Result<()> {
        self.inner.set_bitmap_default_roaring(enabled)
    }
    fn command_time(&self) -> Instant {
        self.inner.command_time()
    }
    fn command_scope<R>(
        &self,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        self.inner.command_scope(|read| {
            let prepared = run(read)?;
            (self.before_commit)()?;
            Ok(prepared)
        })
    }
    fn get<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.inner.get(key, read)
    }
    fn entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.inner.entry(key, read)
    }
    fn update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.inner.update(key, edit)
    }
    fn put(&self, key: &[u8], value: &[u8], deadline: Option<Instant>) -> io::Result<()> {
        self.inner.put(key, value, deadline)
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        self.inner.delete(key)
    }
    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        self.inner.replace_many(entries)
    }
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        self.inner.remove_many(keys)
    }
    fn expire(&self, key: &[u8], deadline: Option<Instant>) -> io::Result<bool> {
        self.inner.expire(key, deadline)
    }
    fn expire_if(
        &self,
        key: &[u8],
        deadline: Option<Instant>,
        condition: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        self.inner.expire_if(key, deadline, condition)
    }
    fn sweep(&self) -> io::Result<()> {
        self.inner.sweep()
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.inner.read_many_dyn(keys, read)
    }
    fn visit_live_rows(&self, visit: &mut LiveRowVisitor<'_>) -> io::Result<()> {
        self.inner.visit_live_rows(visit)
    }
    fn watch_keys(&self, keys: &[&[u8]]) -> io::Result<Vec<nazo_state::KeyWatch>> {
        self.inner.watch_keys(keys)
    }
}

pub(crate) fn session(waiters: &Waiters) -> Session {
    let mut session = Session::default();
    session.bind_authority(&waiters.acl);
    waiters.clients.register(&session.record);
    session.record.attach_tracking(&waiters.tracking);
    session
}

pub(crate) fn command(
    db: &impl Engine,
    session: &mut Session,
    waiters: &Waiters,
    args: &[&[u8]],
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let mut bytes = Vec::new();
    let mut spans = Vec::new();
    for argument in args {
        let start = bytes.len();
        bytes.extend_from_slice(argument);
        spans.push((start, bytes.len()));
    }
    let args = Args::from_spans(&bytes, &spans);
    let mut delivery = Delivery::new(&waiters.channels, waiters);
    session
        .transaction(db, args, out, &mut delivery, 0, false)
        .expect("transaction command")
}
