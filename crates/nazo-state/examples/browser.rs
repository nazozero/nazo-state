//! Minimal JavaScript interface over the embedded store. One instance per JS owner.
#![cfg(all(target_family = "wasm", target_os = "unknown"))]

#[path = "browser/bytes.rs"]
mod bytes;
#[cfg(target_arch = "wasm64")]
#[path = "browser/entropy.rs"]
mod entropy;
#[path = "browser/pubsub.rs"]
mod pubsub;
#[path = "browser/stream.rs"]
mod stream;
#[path = "browser/wal.rs"]
mod wal;

use js_sys::Uint8Array;
use nazo_state::ByteStore;
use wasm_bindgen::prelude::*;
use web_time::{Duration, Instant};

fn deadline(ttl_ms: Option<u32>) -> Option<Instant> {
    ttl_ms.map(|ms| Instant::now() + Duration::from_millis(ms.into()))
}

#[wasm_bindgen]
pub struct Store(ByteStore);

#[wasm_bindgen]
impl Store {
    #[wasm_bindgen(constructor)]
    pub fn open() -> Store {
        Store(ByteStore::new(1))
    }

    #[wasm_bindgen(js_name = set)]
    pub fn put(&self, key: &[u8], value: &[u8], ttl_ms: Option<u32>) -> Result<(), JsError> {
        Ok(self.0.put(key, value, deadline(ttl_ms))?)
    }

    pub fn get(&self, key: &[u8]) -> Option<Uint8Array> {
        self.0.read(key, |value| value.map(bytes::copy))
    }

    pub fn delete(&self, key: &[u8]) -> Result<bool, JsError> {
        Ok(self.0.delete(key)?)
    }
}

impl Store {
    fn native(&self) -> nazo_state::native::Native<&ByteStore> {
        nazo_state::native::Native::new(&self.0)
    }
}
