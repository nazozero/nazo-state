//! Synchronous host I/O on the worker that owns the store.
use js_sys::Uint8Array;
use nazo_state::{BrowserWal, native::Native};
use std::io::{self, Read, Seek, SeekFrom, Write};
use wasm_bindgen::prelude::*;
use web_time::{Duration, Instant};

#[wasm_bindgen]
extern "C" {
    #[derive(Clone)]
    pub type WalFile;
    #[wasm_bindgen(method, catch, structural)]
    fn read(this: &WalFile, at: f64, dst: &mut [u8]) -> Result<usize, JsValue>;
    #[wasm_bindgen(method, catch, structural)]
    fn append(this: &WalFile, bytes: &[u8]) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch, structural)]
    fn position(this: &WalFile, end: f64) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch, structural)]
    fn size(this: &WalFile) -> Result<f64, JsValue>;
}

fn error(err: JsValue) -> io::Error {
    io::Error::other(format!("{err:?}"))
}

struct Reader<'a>(&'a WalFile, u64);
impl Read for Reader<'_> {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(self.1 as f64, dst).map_err(error)?;
        self.1 += n as u64;
        Ok(n)
    }
}
impl Seek for Reader<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let at = match pos {
            SeekFrom::Start(at) => at,
            SeekFrom::End(0) => self.0.size().map_err(error)? as u64,
            _ => return Err(io::ErrorKind::Unsupported.into()),
        };
        self.1 = at;
        Ok(at)
    }
}
impl Write for &WalFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.append(bytes).map_err(error)?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[wasm_bindgen]
pub struct WalStore(BrowserWal);

impl WalStore {
    pub(super) fn native(&self) -> Native<impl nazo_state::native::NativeBackend + '_> {
        self.0.native()
    }
}

#[wasm_bindgen]
impl WalStore {
    #[wasm_bindgen(constructor)]
    pub fn open(file: &WalFile) -> Result<WalStore, JsError> {
        let sink = file.clone();
        let (store, end) = BrowserWal::open(
            Reader(file, 0),
            file.size().map_err(error)? as u64,
            move |bytes| sink.append(bytes).map_err(error),
        )?;
        file.position(end as f64).map_err(error)?;
        Ok(Self(store))
    }
    #[wasm_bindgen(js_name = set)]
    pub fn put(&self, key: &[u8], value: &[u8], ttl_ms: Option<u32>) -> Result<(), JsError> {
        self.0.put(
            key,
            value,
            ttl_ms.map(|ms| Instant::now() + Duration::from_millis(ms.into())),
        )?;
        Ok(())
    }
    pub fn get(&self, key: &[u8]) -> Result<Option<Uint8Array>, JsError> {
        Ok(self.0.read(key, |v| v.map(super::bytes::copy))?)
    }
    pub fn delete(&self, key: &[u8]) -> Result<bool, JsError> {
        Ok(self.0.delete(key)?)
    }
    pub fn fence(&self) {
        self.0.fence();
    }
    pub fn healthy(&self) -> Result<(), JsError> {
        Ok(self.0.healthy()?)
    }
    #[wasm_bindgen(js_name = writeCheckpoint)]
    pub fn write_checkpoint(&mut self, file: &WalFile) -> Result<(), JsError> {
        Ok(self.0.checkpoint(file)?)
    }
}
