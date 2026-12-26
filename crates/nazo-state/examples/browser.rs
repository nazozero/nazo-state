//! Minimal JavaScript interface over the embedded store. One instance per JS owner.
#![cfg(all(target_arch = "wasm32", target_os = "unknown"))]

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

    pub fn get(&self, key: &[u8]) -> Option<Vec<u8>> {
        self.0.get_owned(key)
    }

    pub fn delete(&self, key: &[u8]) -> Result<bool, JsError> {
        Ok(self.0.delete(key)?)
    }
}
