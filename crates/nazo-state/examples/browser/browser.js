// Minimal Wasm module with one zero-page i64 memory (memory section, flags = 4).
const memory64 = WebAssembly.validate(Uint8Array.of(
    0, 97, 115, 109, 1, 0, 0, 0, 5, 3, 1, 4, 0
));

export let Store, WalStore, PubSub, Subscription;

export default async function init(options) {
    const bindings = memory64
        ? await import("./wasm64/browser.js")
        : await import("./wasm32/browser.js");
    const wasm = await bindings.default(options);
    if (!Store) {
        const adapt = buffered(bindings, wasm.memory);
        Store = adapt(bindings.Store);
        WalStore = adapt(bindings.WalStore);
        ({ PubSub, Subscription } = bindings);
    }
    return wasm;
}

export async function open() {
    await init();
    return new Store();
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

    function withKey(store, method, key, len) {
        busy = true;
        try {
            view().set(key);
            return method.call(store, input, len);
        } finally {
            busy = false;
        }
    }

    return Base => class extends Base {
        put(key, value, ttl) {
            const n = key.length, end = n + value.length;
            if (busy || end > capacity) return super.put(key, value, ttl);
            busy = true;
            try {
                const dst = view();
                dst.set(key);
                dst.set(value, n);
                return super.putFrom(input, n, end, ttl);
            } finally {
                busy = false;
            }
        }

        get(key) {
            const len = key.length;
            if (busy || len > capacity) return super.get(key);
            return withKey(this, super.getFrom, key, len);
        }

        delete(key) {
            const len = key.length;
            if (busy || len > capacity) return super.delete(key);
            return withKey(this, super.deleteFrom, key, len);
        }
    };
}
