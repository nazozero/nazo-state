import { open as local } from "./browser.js";
import { codecFor, utf8 } from "./values.js";
import { busy, maxPending, methods, releasing } from "./wire.js";

// Structured clone copies the entire backing buffer of a subarray on both
// worker hops. Trim sparse views without detaching the caller's bytes.
function sparse(value) {
    return value instanceof Uint8Array && value.buffer.byteLength >= 8192
        && value.byteLength * 2 <= value.buffer.byteLength;
}

function compact(value) {
    if (!Array.isArray(value)) return sparse(value) ? new Uint8Array(value) : value;
    // A batch can share one buffer. Structured clone already deduplicates it.
    if (!value.some(sparse)) return value;
    const bytes = new Map();
    for (const view of value) {
        if (view instanceof Uint8Array)
            bytes.set(view.buffer, (bytes.get(view.buffer) ?? 0) + view.byteLength);
    }
    return value.map(view => sparse(view) && bytes.get(view.buffer) * 2 <= view.buffer.byteLength
        ? new Uint8Array(view) : view);
}

export async function open(name, options = {}) {
    if (typeof name !== "string" || typeof window === "undefined") return local(name, options);
    if (typeof SharedWorker === "undefined") throw Error("Shared databases require SharedWorker");
    const codec = codecFor(options.encoding);
    function key(value) {
        if (!codec) return value;
        if (typeof value !== "string") throw TypeError("Expected a string key");
        return utf8.encode(value);
    }
    const encode = value => codec ? codec.encode(value) : value;
    const decode = value => codec && value !== undefined ? codec.decode(value) : value;
    const worker = new SharedWorker(new URL("./hub.js", import.meta.url), {
        type: "module", name: "nazo-state:" + name,
    });
    const { port } = worker;
    const pending = new Map(), listeners = new Map(), watches = new Map();
    let next = 0, closing, release, owner;
    const lifetime = new Promise(resolve => { release = resolve; });

    // Return credits in batches. A short burst must also release its last credits.
    let received = 0, timer;
    function acknowledge() {
        port.postMessage(["received", received]);
        received = 0;
        clearTimeout(timer);
    }

    function call(method, ...args) {
        if (closing) return Promise.reject(Error("Database closed"));
        if (pending.size >= maxPending && !releasing(method)) return Promise.reject(Error(busy));
        return new Promise((resolve, reject) => {
            const id = ++next;
            for (let i = 0; i < args.length; i++) args[i] = compact(args[i]);
            port.postMessage([id, method, ...args]);
            pending.set(id, { resolve, reject });
        });
    }
    // Notify the hub before a normal unload. The lock covers abrupt termination.
    function leave(event) {
        if (!event.persisted) db.close();
    }
    function dispose() {
        window.removeEventListener("pagehide", leave);
        clearTimeout(timer);
        port.close();
        release();
        listeners.clear();
        watches.clear();
    }
    worker.onerror = () => {
        closing = Promise.resolve();
        owner?.terminate();
        const message = "Shared worker failed";
        for (const task of pending.values()) task.reject(Error(message));
        for (const notify of watches.values()) queueMicrotask(notify);
        for (const { failed } of listeners.values()) {
            if (failed) queueMicrotask(() => failed(message));
        }
        pending.clear();
        dispose();
    };
    port.onmessage = ({ data: [id, value, detail], ports }) => {
        if (id === "host") {
            // Chromium exposes neither Worker nor sync file handles in SharedWorker.
            const failed = () => port.postMessage(["failed", value]);
            try {
                owner = new Worker(new URL("./owner.js", import.meta.url), { type: "module" });
                owner.onerror = failed;
                owner.postMessage(ports[0], ports);
            } catch { failed(); }
        } else if (id === "change") {
            const notify = watches.get(value);
            watches.delete(value);
            notify?.();
        } else if (id === "event") {
            if (++received === 1) timer = setTimeout(acknowledge, 8);
            if (received === 64) acknowledge();
            listeners.get(value)?.listener(decode(detail));
        } else {
            const task = pending.get(id);
            pending.delete(id);
            if (detail) task.reject(Error(detail));
            else task.resolve(value);
        }
    };
    // The browser releases this connection's lock even if its page disappears.
    const token = crypto.randomUUID();
    try {
        await new Promise((resolve, reject) => {
            navigator.locks.request(token, () => {
                resolve();
                return lifetime;
            }).catch(reject);
        });
        await call("open", token, name, options.durability ?? "write");
    } catch (error) {
        dispose();
        throw error;
    }
    const db = {
        async set(k, v, ttl) { await call("set", key(k), encode(v), ttl); },
        async get(k) { return decode(await call("get", key(k))); },
        async delete(k) { return call("delete", key(k)); },
        watch(k, id, notify, keysOnly) {
            watches.set(id, notify);
            return call("watch", k, id, keysOnly);
        },
        unwatch(id) {
            if (watches.delete(id) && !closing) return call("unwatch", id);
        },
        async publish(channel, message) { return call("publish", channel, encode(message)); },
        async subscribe(channel, listener, failed) {
            const id = ++next;
            listeners.set(id, { listener, failed });
            try { await call("subscribe", channel, id); }
            catch (error) { listeners.delete(id); throw error; }
            return async () => {
                if (!listeners.has(id)) return;
                await call("unsubscribe", id);
                listeners.delete(id);
            };
        },
        close() { return closing ??= call("close").finally(dispose); },
    };
    for (const method of methods) db[method] = (...args) => call(method, ...args);
    if (Symbol.asyncDispose) db[Symbol.asyncDispose] = db.close;
    window.addEventListener("pagehide", leave);
    return db;
}
