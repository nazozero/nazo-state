//! getrandom 0.3's built-in Web Crypto backend only accepts wasm32.
use std::mem::MaybeUninit;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["globalThis", "crypto"], js_name = getRandomValues, catch)]
    fn random(bytes: &mut [MaybeUninit<u8>]) -> Result<(), JsValue>;
}

// SAFETY: this final module supplies the sole getrandom 0.3 custom backend.
#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(
    dest: *mut u8,
    len: usize,
) -> Result<(), getrandom::Error> {
    // SAFETY: getrandom lends an exclusive, possibly uninitialized buffer.
    let bytes = unsafe { std::slice::from_raw_parts_mut(dest.cast(), len) };
    // Web Crypto limits each request to 65536 bytes.
    for chunk in bytes.chunks_mut(65536) {
        random(chunk).map_err(|_| getrandom::Error::UNEXPECTED)?;
    }
    Ok(())
}
