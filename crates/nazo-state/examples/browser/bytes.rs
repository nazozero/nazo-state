//! Shared JS byte transfers for the in-memory and OPFS bindings.
use super::{Store, wal::WalStore};
use js_sys::Uint8Array;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/examples/browser/bytes.js")]
extern "C" {
    type Reader;
    #[wasm_bindgen(constructor)]
    fn new(memory: JsValue) -> Reader;
    #[wasm_bindgen(method, final)]
    fn copy(this: &Reader, ptr: usize, len: usize) -> Uint8Array;
}

thread_local! {
    static READER: Reader = Reader::new(wasm_bindgen::memory());
}

pub fn copy(data: &[u8]) -> Uint8Array {
    READER.with(|reader| reader.copy(data.as_ptr() as usize, data.len()))
}

// Owned by the loader for the lifetime of its bindings.
const CAPACITY: usize = 8 * 1024;

#[wasm_bindgen]
pub struct Input([u8; CAPACITY]);

#[wasm_bindgen]
impl Input {
    #[wasm_bindgen(constructor)]
    pub fn open() -> Self {
        Self([0; CAPACITY])
    }

    pub fn offset(&mut self) -> usize {
        self.0.as_mut_ptr() as usize
    }

    pub fn capacity(&self) -> usize {
        self.0.len()
    }
}

macro_rules! buffered {
    ($store:ty, $result:ty) => {
        #[wasm_bindgen]
        impl $store {
            #[wasm_bindgen(js_name = putFrom)]
            pub fn put_from(
                &self,
                input: &Input,
                key: usize,
                end: usize,
                ttl: Option<u32>,
            ) -> Result<(), JsError> {
                let (key, value) = input.0[..end].split_at(key);
                self.put(key, value, ttl)
            }

            #[wasm_bindgen(js_name = getFrom)]
            pub fn get_from(&self, input: &Input, end: usize) -> $result {
                self.get(&input.0[..end])
            }

            #[wasm_bindgen(js_name = deleteFrom)]
            pub fn delete_from(&self, input: &Input, end: usize) -> Result<bool, JsError> {
                self.delete(&input.0[..end])
            }
        }
    };
}

buffered!(Store, Option<Uint8Array>);
buffered!(WalStore, Result<Option<Uint8Array>, JsError>);
