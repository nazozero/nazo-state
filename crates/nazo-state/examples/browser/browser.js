import { mutations, Watches } from "./wire.js";
import { openFile } from "./opfs.js";
import { encoder, utf8, codecFor, stringKey } from "./values.js";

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
    const codec = codecFor(encoding);
    if (name === undefined && durability !== undefined) throw TypeError("Durability requires a database name");
    await init();
    const stores = name === undefined ? memoryStores : fileStores;
    const Store = codec ? stores.Values : stores.Bytes;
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
    if (codec) db.codec = codec;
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

    // Borrow the input prefix only when the whole call fits. A fallback
    // allocation can grow Wasm memory and detach a borrowed key.
    function keyBytes(key, extra = 0) {
        stringKey(key);
        if (!busy && key.length + extra <= capacity) {
            const dst = view();
            const { read, written } = encoder.encodeInto(key, dst);
            if (read === key.length && written + extra <= capacity) return dst.subarray(0, written);
        }
        return utf8.encode(key);
    }

    function copyKey(key) {
        const dst = view();
        if (dst.buffer !== key.buffer || dst.byteOffset !== key.byteOffset) dst.set(key);
        return dst;
    }

    function withKey(store, method, key, len) {
        busy = true;
        try {
            copyKey(key);
            return method.call(store, input, len);
        } finally {
            busy = false;
        }
    }

    return Base => {
        class Bytes extends Base {
            publish(channel, bytes) {
                return this.bus?.publish(encoder.encode(channel), bytes) ?? 0;
            }

            subscribe(channel, listener, failed) {
                if (!this.bus) {
                    this.bus = new PubSub();
                    this.consumers = 0;
                }
                let sub = this.bus.subscriber(1024 * 1024, () => {
                    if (!sub) return;
                    try {
                        let message;
                        while (sub && (message = sub.tryRecv()) !== undefined) listener(message[1]);
                    } catch (error) { failed(error.message); }
                });
                sub.subscribe(encoder.encode(channel));
                this.consumers++;
                return () => {
                    if (!sub) return;
                    sub.free();
                    sub = undefined;
                    if (--this.consumers === 0) {
                        this.bus.free();
                        this.bus = undefined;
                    }
                };
            }

            // Ordinary stores keep the original methods. Only a local handle
            // with active observers pays for tracking writes.
            watch(key, id, notify, keysOnly) {
                if (!this.observers) {
                    const changes = new Watches();
                    this.observers = new Map();
                    for (const name of mutations) {
                        const write = this[name];
                        this[name] = function (...args) {
                            const result = write.apply(this, args);
                            changes.published(name, args, result);
                            return result;
                        };
                    }
                    this.changes = changes;
                }
                this.observers.get(id)?.();
                this.observers.set(id, this.changes.once(key, notify));
                return this.snapshot(key, keysOnly);
            }

            unwatch(id) {
                this.observers?.get(id)?.();
                if (this.observers?.delete(id) && !this.observers.size) {
                    for (const name of mutations) delete this[name];
                    this.observers = this.changes = undefined;
                }
            }

            set(key, value, ttl) {
                const n = key.length, end = n + value.length;
                if (busy || end > capacity) return super.set(key, value, ttl);
                busy = true;
                try {
                    const dst = copyKey(key);
                    dst.set(value, n);
                    const error = super.putFrom(input, n, end, ttl);
                    if (error) throw error;
                } finally {
                    busy = false;
                }
            }

            get(key) {
                const len = key.length;
                if (busy || len > capacity) return super.get(key);
                const value = withKey(this, super.getFrom, key, len);
                if (value !== undefined && !(value instanceof Uint8Array)) throw value;
                return value;
            }

            delete(key) {
                const len = key.length;
                if (busy || len > capacity) return super.delete(key);
                return withKey(this, super.deleteFrom, key, len);
            }
        }
        class Values extends Bytes {
            set(key, value, ttl) {
                const bytes = this.codec.encode(value);
                super.set(keyBytes(key, bytes.length), bytes, ttl);
            }

            get(key) {
                const value = super.get(keyBytes(key));
                return value === undefined ? undefined : this.codec.decode(value);
            }

            delete(key) {
                return super.delete(keyBytes(key));
            }
        }
        return { Bytes, Values };
    };
}
