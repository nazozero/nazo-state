# Embed Nazo-State in a WASI host

Build the memory engine as a WASI Preview 1 reactor. Each instance owns one single-threaded byte store. The Node.js and Python adapters run the module in the caller's process. The module imports WASI monotonic time and entropy. No directory is preopened.

```sh
rustup target add wasm32-wasip1 --toolchain 1.100.0
cargo build --release --locked --target wasm32-wasip1 -p nazo-state-wasi
node crates/nazo-state-wasi/hosts/test.mjs target/wasm32-wasip1/release/nazo_state_wasi.wasm
python -m pip install wasmtime==39.0.0
python crates/nazo-state-wasi/hosts/test.py target/wasm32-wasip1/release/nazo_state_wasi.wasm
```

Node.js 24 or later can load a path or share a compiled `WebAssembly.Module` across independent instances.

```js
import { openStore } from "./crates/nazo-state-wasi/hosts/nazo.mjs";
const cache = await openStore("target/wasm32-wasip1/release/nazo_state_wasi.wasm");
const key = Uint8Array.of(7);
cache.set(key, Uint8Array.of(0, 255));
console.log(cache.get(key)); // Uint8Array [0, 255]
```

With the `hosts` directory on the Python module path:

```python
from nazo import Store
db = Store("target/wasm32-wasip1/release/nazo_state_wasi.wasm")
db.set(b"user", b"Ada")
assert db.get(b"user") == b"Ada"
assert db.delete(b"user")
assert db.get(b"user") is None
```

Both adapters work on raw bytes, including embedded zeroes. Application codecs determine their byte layout. Host inputs cross into guest-owned memory. A value write hands its staging buffer to the engine, which can keep the allocation for heap-backed values. Reads copy the live borrowed slice once into an independently owned host buffer. A stored empty value is distinct from a missing key. The WASM linear memory high-water mark and the reusable key buffer count towards instance memory. The JavaScript instance runs synchronously on its owning thread. Python serializes each complete staging and operation sequence. Dropping an instance releases its volatile state.

## Reactor ABI

A trusted host fills the input staging regions through exported linear memory. `nazo_key(length)` and `nazo_value(length)` return a nonzero guest offset or zero on reservation failure. Use only the requested span. Refresh any host memory view after calling a guest export. `nazo_set()` commits the staged key and value, consuming the value. `nazo_delete()` returns whether a live key was removed. `nazo_get()` returns zero on a miss. On a hit it synchronously imports `nazo.emit(pointer, length)` exactly once; the host must finish reading inside this callback and must never retain the view, mutate guest memory or re-enter the reactor. A host serializes each staging-plus-operation sequence for an instance.

This module exposes volatile set/get/delete. The Rust and TCP interfaces cover additional operations. Filesystem durability retains its platform contract in the core crate.
