//! Minimal JavaScript interface over the embedded store. One instance per JS owner.
#![cfg(all(target_arch = "wasm32", target_os = "unknown"))]

#[path = "browser/pubsub.rs"]
mod pubsub;
#[path = "browser/snapshot.rs"]
mod snapshot;
#[path = "browser/stream.rs"]
mod stream;

use js_sys::Uint8Array;
use nazo_state::ByteStore;
use wasm_bindgen::prelude::*;
use web_time::{Duration, Instant};

#[wasm_bindgen]
pub struct Store(ByteStore);

#[wasm_bindgen]
impl Store {
    #[wasm_bindgen(constructor)]
    pub fn open() -> Store {
        Store(ByteStore::new(1))
    }

    pub fn put(&self, key: &[u8], value: &[u8], ttl_ms: Option<u32>) -> Result<(), JsError> {
        let deadline = ttl_ms.map(|ms| Instant::now() + Duration::from_millis(ms.into()));
        Ok(self.0.put(key, value, deadline)?)
    }

    pub fn get(&self, key: &[u8]) -> Option<Uint8Array> {
        self.0.read(key, |value| value.map(Uint8Array::from))
    }

    pub fn delete(&self, key: &[u8]) -> Result<bool, JsError> {
        Ok(self.0.delete(key)?)
    }
}
