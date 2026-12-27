import { openFile } from "./opfs.js";
import { encoder, utf8, json } from "./values.js";

// Minimal Wasm module with one zero-page i64 memory (memory section, flags = 4).
const memory64 = WebAssembly.validate(Uint8Array.of(
    0, 97, 115, 109, 1, 0, 0, 0, 5, 3, 1, 4, 0
));

export let PubSub, Subscription;
let memoryStores, fileStores;

export default async function init(options) {
    const bindings = memory64
        ? await import("./wasm64/browser.js")
        : await import("./wasm32/browser.js");
    const wasm = await bindings.default(options);
    if (!memoryStores) {
        const adapt = buffered(bindings, wasm.memory);
        memoryStores = adapt(bindings.Store);
        fileStores = adapt(bindings.WalStore);
        ({ PubSub, Subscription } = bindings);
    }
    return wasm;
}

export async function open(name, options) {
    if (name && typeof name === "object") {
        options = name;
        name = undefined;
    }
    if (name !== undefined && typeof name !== "string") throw TypeError("Expected a database name");
    const { encoding = "json", durability } = options ?? {};
    const bytes = encoding === "bytes";
    const codec = encoding === "json" ? json : encoding === "utf8" ? utf8 : encoding;
    if (!bytes && (typeof codec?.encode !== "function" || typeof codec?.decode !== "function"))
        throw TypeError("Unknown value encoding");
    if (name === undefined && durability !== undefined) throw TypeError("Durability requires a database name");
    await init();
    const stores = name === undefined ? memoryStores : fileStores;
    const Store = bytes ? stores.Bytes : stores.Values;
    let db;
    if (name === undefined) {
        db = new Store();
        let closed = false;
        db.close = () => {
            if (!closed) db.free();
            closed = true;
        };
        if (Symbol.dispose) db[Symbol.dispose] = db.close;
    } else {
        db = await openFile(name, Store, durability);
    }
    if (!bytes) db.codec = codec;
    return db;
}

// One synchronous call owns the buffer. Nested calls use the ordinary bindings.
function buffered(bindings, memory) {
    const input = new bindings.Input();
    const offset = input.offset(), capacity = input.capacity();
    let bytes, busy = false;

    function view() {
        if (!bytes?.byteLength) bytes = new Uint8Array(memory.buffer, offset, capacity);
        return bytes;
    }

    // Stage string keys directly in Wasm. Only the slow path allocates key bytes.
    function stage(dst, key) {
        if (typeof key === "string") {
            const { read, written } = encoder.encodeInto(key, dst);
            return read === key.length ? written : -1;
        }
        if (key.length === undefined) throw TypeError("Expected a string or byte key");
        if (key.length > capacity) return -1;
        dst.set(key);
        return key.length;
    }

    function raw(key) {
        return typeof key === "string" ? utf8.encode(key) : key;
    }

    function withKey(store, method, fallback, key) {
        if (busy) return fallback.call(store, raw(key));
        busy = true;
        try {
            const len = stage(view(), key);
            return len < 0 ? fallback.call(store, raw(key)) : method.call(store, input, len);
        } finally {
            busy = false;
        }
    }

    return Base => {
        class Bytes extends Base {
            set(key, value, ttl) {
                if (busy) return super.set(raw(key), value, ttl);
                busy = true;
                try {
                    const dst = view();
                    const n = stage(dst, key);
                    const end = n + value.length;
                    if (n < 0 || end > capacity) return super.set(raw(key), value, ttl);
                    dst.set(value, n);
                    return super.putFrom(input, n, end, ttl);
                } finally {
                    busy = false;
                }
            }

            get(key) {
                return withKey(this, super.getFrom, super.get, key);
            }

            delete(key) {
                return withKey(this, super.deleteFrom, super.delete, key);
            }
        }
        class Values extends Bytes {
            set(key, value, ttl) {
                super.set(key, this.codec.encode(value), ttl);
            }

            get(key) {
                const value = super.get(key);
                return value === undefined ? undefined : this.codec.decode(value);
            }
        }
        return { Bytes, Values };
    };
}
