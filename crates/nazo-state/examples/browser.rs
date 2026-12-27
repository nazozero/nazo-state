//! Minimal JavaScript interface over the embedded store. One instance per JS owner.
#![cfg(all(target_family = "wasm", target_os = "unknown"))]

#[path = "browser/bytes.rs"]
mod bytes;
#[path = "browser/commands.rs"]
mod commands;
#[cfg(target_arch = "wasm64")]
#[path = "browser/entropy.rs"]
mod entropy;
#[path = "browser/pubsub.rs"]
mod pubsub;
#[cfg(feature = "search")]
#[path = "browser/search.rs"]
mod search;
#[path = "browser/stream.rs"]
mod stream;
#[path = "browser/wal.rs"]
mod wal;

use nazo_state::{ByteStore, Keyspace, native::Native};
use wasm_bindgen::prelude::*;

#[cfg(feature = "search")]
type Indexes = std::cell::RefCell<nazo_state::native::search::Indexes>;

#[wasm_bindgen]
pub struct Store(ByteStore, #[cfg(feature = "search")] Indexes);

#[wasm_bindgen]
impl Store {
    #[wasm_bindgen(constructor)]
    pub fn open() -> Store {
        Store(
            ByteStore::new(1),
            #[cfg(feature = "search")]
            Default::default(),
        )
    }
}

impl Store {
    #[cfg(feature = "search")]
    fn raw(&self) -> Native<&ByteStore> {
        Native::new(&self.0)
    }

    fn native(&self) -> Native<Keyspace<&ByteStore>> {
        Keyspace::select(&self.0, 0)
    }
}
