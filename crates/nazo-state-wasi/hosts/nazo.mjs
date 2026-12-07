// One single-threaded WASI Preview 1 instance per Store. No socket is opened.
import { WASI } from "node:wasi";
import { readFile } from "node:fs/promises";

const typedArray = Object.getPrototypeOf(Uint8Array.prototype);
const tag = Object.getOwnPropertyDescriptor(typedArray, Symbol.toStringTag).get;
const byteLength = Object.getOwnPropertyDescriptor(typedArray, "byteLength").get;

export async function openStore(path) {
  const wasi = new WASI({ version: "preview1" });
  const module = path instanceof WebAssembly.Module
    ? path
    : await WebAssembly.compile(await readFile(path));
  let guest;
  let result;
  const instance = await WebAssembly.instantiate(module, {
    ...wasi.getImportObject(),
    nazo: {
      emit(pointer, length) {
        result = new Uint8Array(guest.memory.buffer, pointer >>> 0, length >>> 0).slice();
      },
    },
  });
  guest = instance.exports;
  wasi.initialize(instance);

  function stage(prepare, bytes) {
    // Intrinsic accessors also accept Buffers and cross-realm byte arrays.
    // A user-defined length getter must not run between staging a key and committing.
    if (tag.call(bytes) !== "Uint8Array") throw new TypeError("expected Uint8Array");
    const length = byteLength.call(bytes);
    if (length > 0x7fffffff) throw new RangeError("input exceeds WASM32 capacity");
    const pointer = prepare(length) >>> 0;
    if (!pointer) throw new RangeError("guest allocation failed");
    new Uint8Array(guest.memory.buffer, pointer, length).set(bytes);
  }

  return {
    set(key, value) {
      stage(guest.nazo_key, key);
      stage(guest.nazo_value, value);
      guest.nazo_set();
    },
    get(key) {
      stage(guest.nazo_key, key);
      if (!guest.nazo_get()) return undefined;
      const owned = result;
      result = undefined;
      return owned;
    },
    delete(key) {
      stage(guest.nazo_key, key);
      return Boolean(guest.nazo_delete());
    },
  };
}
