//! Single-owner handles for Dart FFI. No network runtime or process-wide registry.
use nazo_state::{
    ByteStore, DiskStore, DurableStore, WriteStore,
    native::{Native, NativeBackend},
};
use std::{
    io,
    panic::{self, AssertUnwindSafe},
};

mod commands;
mod wire;
use wire::Reply;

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
            (Disk(db), "purge", []) => db.backend().purge_cache()?,
            (Memory(db), _, _) => return commands::invoke(db, method, args),
            (Sync(db), _, _) => return commands::invoke(db, method, args),
            (Write(db), _, _) => return commands::invoke(db, method, args),
            (Disk(db), _, _) => return commands::invoke(db, method, args),
        }
        Ok(Reply::Null)
    }
}

#[derive(Default)]
struct Handle {
    store: Option<Box<Store>>,
    reply: Vec<u8>,
}

impl Handle {
    fn execute(&mut self, input: &[u8]) -> io::Result<Reply> {
        let (method, args) = wire::parse(input)?;
        if let Some(db) = &self.store {
            return db.invoke(method, &args);
        }
        if method != "open" {
            return Err(io::ErrorKind::NotConnected.into());
        }
        self.store = Some(Box::new(Store::open(&args)?));
        Ok(Reply::Null)
    }
}

#[unsafe(no_mangle)]
extern "C" fn nazo_new() -> *mut Handle {
    Box::into_raw(Box::default())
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
        handle.store = None;
        Err(io::Error::other(
            "native operation panicked; reopen the database",
        ))
    });
    wire::encode(&mut handle.reply, reply);
    handle.reply.as_ptr()
}
