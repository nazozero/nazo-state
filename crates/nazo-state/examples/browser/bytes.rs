//! Shared JS byte transfers for the in-memory and OPFS bindings.
use super::{Store, wal::WalStore};
use js_sys::Uint8Array;
use nazo_state::{
    Change,
    native::{NativeBackend, WriteIntent, encode_string},
};
use wasm_bindgen::prelude::*;
use web_time::{Duration, Instant};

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
    ($store:ty) => {
        #[wasm_bindgen]
        impl $store {
            #[wasm_bindgen(js_name = set)]
            pub fn put(
                &self,
                key: &[u8],
                value: &[u8],
                ttl_ms: Option<u32>,
            ) -> Result<(), JsError> {
                let db = self.native();
                if let Some(ms) = ttl_ms {
                    let deadline = Instant::now() + Duration::from_millis(ms.into());
                    let value = encode_string(value).into_owned();
                    db.backend()
                        .native_indexed_update(key, WriteIntent::All, |_| {
                            (Change::until(value, deadline), ())
                        })?;
                } else {
                    db.set(key, value)?;
                }
                Ok(())
            }

            pub fn get(&self, key: &[u8]) -> Result<Option<Uint8Array>, JsError> {
                Ok(self.native().read(key, |value| value.map(copy))?)
            }

            pub fn delete(&self, key: &[u8]) -> Result<bool, JsError> {
                Ok(self.native().del(key)?)
            }

            // The loader owns this ABI. Pass a single JS reference across it
            // instead of materializing a result tuple on every buffered call.
            // The loader rethrows errors after Rust drops its borrows.
            #[wasm_bindgen(js_name = putFrom)]
            pub fn put_from(
                &self,
                input: &Input,
                key: usize,
                end: usize,
                ttl: Option<u32>,
            ) -> JsValue {
                let (key, value) = input.0[..end].split_at(key);
                self.put(key, value, ttl).err().into()
            }

            #[wasm_bindgen(js_name = getFrom)]
            pub fn get_from(&self, input: &Input, end: usize) -> JsValue {
                match self.get(&input.0[..end]) {
                    Ok(bytes) => bytes.into(),
                    Err(error) => error.into(),
                }
            }

            #[wasm_bindgen(js_name = deleteFrom)]
            pub fn delete_from(&self, input: &Input, end: usize) -> Result<bool, JsError> {
                self.delete(&input.0[..end])
            }
        }
    };
}

buffered!(Store);
buffered!(WalStore);
