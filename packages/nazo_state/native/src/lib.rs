//! Single-owner handles for Dart FFI. No network runtime or process-wide registry.
use nazo_state::{
    ByteStore, DiskStore, DurableStore, Keyspace, WriteStore,
    native::{Native, NativeBackend},
};
use std::{
    io,
    panic::{self, AssertUnwindSafe},
};

// Keep the store choice at the binding boundary and monomorphize each call.
macro_rules! with_store {
    ($store:expr, $db:ident => $call:expr) => {
        match $store {
            crate::Store::Memory($db) => $call,
            crate::Store::Sync($db) => $call,
            crate::Store::Write($db) => $call,
            crate::Store::Disk($db) => $call,
        }
    };
}

#[path = "../../../../crates/nazo-state/bindings/commands.rs"]
mod commands;
mod events;

#[path = "../../../../crates/nazo-state/bindings/transaction.rs"]
mod transaction;
mod wire;
use commands::Reply;

enum Store {
    Memory(Native<ByteStore>),
    Sync(Native<DurableStore>),
    Write(Native<WriteStore>),
    Disk(Native<DiskStore>),
}

impl Store {
    fn open(args: &[&[u8]]) -> io::Result<Self> {
        let [mode, path, budget] = args else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let path = str::from_utf8(path).map_err(io::Error::other)?;
        match *mode {
            b"memory" => Ok(Self::Memory(Native::new(ByteStore::default()))),
            b"sync" => Ok(Self::Sync(Native::new(DurableStore::open(path)?))),
            b"write" => Ok(Self::Write(Native::new(WriteStore::open(path)?))),
            b"disk" => {
                let limit = str::from_utf8(budget)
                    .map_err(io::Error::other)?
                    .parse::<usize>()
                    .map_err(io::Error::other)?;
                Ok(Self::Disk(Native::new(DiskStore::open_tiered(
                    path, limit,
                )?)))
            }
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }

    fn invoke(&self, method: &str, args: &[&[u8]]) -> io::Result<Reply> {
        use Store::*;
        match (self, method, args) {
            (Memory(_), "flush" | "checkpoint", []) => {
                return Err(io::ErrorKind::Unsupported.into());
            }
            (Write(db), "flush", []) => db.backend().durability_barrier()?,
            (Sync(db), "flush", []) => db.backend().durability_barrier()?,
            (Disk(db), "flush", []) => db.backend().durability_barrier()?,
            (Sync(db), "checkpoint", []) => db.backend().checkpoint()?,
            (Write(db), "checkpoint", []) => db.backend().checkpoint()?,
            (Disk(db), "checkpoint", []) => db.backend().compact()?,
            (Memory(db), "sweep", []) => db.backend().native_sweep_expired(128)?,
            (Sync(db), "sweep", []) => db.backend().native_sweep_expired(128)?,
            (Write(db), "sweep", []) => db.backend().native_sweep_expired(128)?,
            (Disk(db), "sweep", []) => db.backend().sweep()?,
            (Disk(db), "cachedBytes", []) => {
                return Ok(Reply::Int(db.backend().cached_bytes() as i64));
            }
            (Disk(db), "residentBytes", []) => {
                return Ok(Reply::Int(
                    db.backend().memory_usage()?.allocated_bytes as i64,
                ));
            }
            (Disk(db), "purge", []) => db.backend().purge_cache()?,
            _ => {
                return with_store!(self, db => {
                    let selected = Keyspace::select(db.backend(), 0);
                    commands::invoke(&selected, method, args)
                });
            }
        }
        Ok(Reply::Null)
    }
}

#[derive(Default)]
struct Handle {
    store: Option<Box<Store>>,
    reply: Vec<u8>,
    events: Option<Box<events::Events>>,
    #[cfg(feature = "search")]
    search: nazo_state::native::search::Indexes,
}

impl Handle {
    fn execute(&mut self, input: &[u8]) -> io::Result<Option<Reply>> {
        let mut args = wire::Args::new();
        let method = wire::parse(input, &mut args)?;
        if let Some(db) = self.store.as_deref() {
            if method == "get" || method == "mget" {
                with_store!(db, store => wire::read(store, method, &args, &mut self.reply))?;
                return Ok(None);
            }
            #[cfg(feature = "search")]
            if method.starts_with("ft.") {
                return with_store!(db, store => {
                    let backend = store.backend();
                    commands::search(&mut self.search, backend, method, &args, |stamps, visit| {
                        backend.index_snapshot(stamps, visit)
                    }).map(Some)
                });
            }
            if method.starts_with('_') {
                if let Some(events) = &mut self.events {
                    return events.invoke(db, method, &args).map(Some);
                }
                return Err(io::ErrorKind::NotConnected.into());
            }
            return db.invoke(method, &args).map(Some);
        }
        if method != "open" {
            return Err(io::ErrorKind::NotConnected.into());
        }
        self.store = Some(Box::new(Store::open(&args)?));
        Ok(Some(Reply::Null))
    }
}

#[unsafe(no_mangle)]
extern "C" fn nazo_new() -> *mut Handle {
    Box::into_raw(Box::default())
}

// The callback only posts an integer to the owning isolate. It is never
// called from a foreign store or after this handle has been dropped.
#[unsafe(no_mangle)]
unsafe extern "C" fn nazo_events(handle: *mut Handle, ready: extern "C" fn(i64)) {
    // SAFETY: the same single-owner contract as nazo_call.
    unsafe { &mut *handle }.events = Some(Box::new(events::Events::new(ready)));
}

// SAFETY: the binding owns one live handle per Dart object. It detaches the
// finalizer on explicit close and never calls back into Dart during an operation.
#[unsafe(no_mangle)]
unsafe extern "C" fn nazo_drop(handle: *mut Handle) {
    // SAFETY: exactly one consumer reclaims the allocation from nazo_new.
    drop(unsafe { Box::from_raw(handle) });
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nazo_call(handle: *mut Handle, input: *const u8, len: usize) -> *const u8 {
    // SAFETY: Dart keeps the handle and its disjoint, initialized input buffer
    // alive for this call. The result is borrowed until the next call or close.
    let handle = unsafe { &mut *handle };
    let input = unsafe { std::slice::from_raw_parts(input, len) };
    let result = panic::catch_unwind(AssertUnwindSafe(|| handle.execute(input)));
    let reply = result.unwrap_or_else(|_| {
        *handle = Handle::default();
        Err(io::Error::other(
            "native operation panicked; reopen the database",
        ))
    });
    if let Some(result) = reply.transpose() {
        wire::encode(&mut handle.reply, result);
    }
    handle.reply.as_ptr()
}
