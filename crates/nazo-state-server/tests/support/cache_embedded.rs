#[path = "cache_contract.rs"]
mod contract;
#[path = "directory.rs"]
mod directory;

use directory::Directory;
use nazo_state::{ByteStore, DurableStore, WriteStore};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use std::path::Path;

enum Store {
    Memory(ByteStore),
    Write(WriteStore),
    Sync(DurableStore),
}

impl Store {
    fn open(mode: Option<&str>, path: &Path) -> Self {
        match mode {
            None => Self::Memory(ByteStore::new(4)),
            Some("write") => Self::Write(WriteStore::open(path).unwrap()),
            Some("sync") => Self::Sync(DurableStore::open(path).unwrap()),
            _ => unreachable!(),
        }
    }

    fn commands(&self) -> EmbeddedCommands<'_> {
        match self {
            Self::Memory(store) => EmbeddedCommands::memory(store),
            Self::Write(store) => EmbeddedCommands::write(store),
            Self::Sync(store) => EmbeddedCommands::sync(store),
        }
    }
}

#[test]
fn public_cache_contract_is_shared_by_embedded_connections_and_native_storage() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for mode in [None, Some("write"), Some("sync")] {
            let primary_dir = Directory::new();
            let mut primary = Store::open(mode, &primary_dir.0);
            let state = {
                // Separate runtimes deliberately share the host's native
                // store. Cache isolation must follow the runtime boundary,
                // not merely the existence of different data stores.
                let runtime = primary.commands();
                let isolated = primary.commands();
                let mut clients = [
                    runtime.connect(version),
                    runtime.connect(version),
                    isolated.connect(version),
                ];
                contract::exercise(
                    &mut |client, args| clients[client].command(args).unwrap(),
                    version,
                )
            };
            if mode.is_some() {
                // All commands returned their normal replies before closing
                // the actual native store and opening it again from its WAL.
                drop(primary);
                primary = Store::open(mode, &primary_dir.0);
            }
            {
                // Memory keeps the host-owned ByteStore alive; the runtime is
                // new. Disk-backed cases reopen both store and runtime.
                let runtime = primary.commands();
                let mut clients = [runtime.connect(version), runtime.connect(version)];
                contract::reopened(
                    &mut |client, args| clients[client].command(args).unwrap(),
                    version,
                    &state,
                    true,
                );
            }
            if mode.is_none() {
                // Replacing the memory store itself discards native data and
                // function definitions as well as the transient script cache.
                drop(primary);
                let empty = Store::open(None, &primary_dir.0);
                let runtime = empty.commands();
                let mut clients = [runtime.connect(version), runtime.connect(version)];
                contract::reopened(
                    &mut |client, args| clients[client].command(args).unwrap(),
                    version,
                    &state,
                    false,
                );
            }
        }
    }
}
