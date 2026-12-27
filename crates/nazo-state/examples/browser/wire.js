// Keep both ends of each message port bounded, even with a stalled peer.
export const maxPending = 512;
export const busy = "Shared database busy";

// Releasing an existing resource must still work at the admission limit.
export function releasing(method) {
    return method === "close" || method === "unsubscribe" || method === "unwatch";
}

// Operations forwarded without value conversion by the page adapter.
const writes = [
    "command", "commit", "mset", "xack", "xadd", "xautoclaim", "xdel",
    "xgroup_create", "xgroup_destroy", "xreadgroup", "xtrim",
];
export const mutations = new Set(["set", "delete", ...writes]);
export const methods = [
    ...writes, "mget", "snapshot", "xlen", "xpending_count", "xrange", "xread", "flush", "checkpoint",
];

// Read results own fresh arrays. Neither worker needs them after replying.
// Cloning small batch rows costs less than transferring each buffer.
export function transfer(value, method) {
    if (value instanceof Uint8Array) return [value.buffer];
    if (method === "watch" || method === "snapshot") {
        if (value[0]) return [value[0].buffer];
    } else if (method === "mget") {
        let buffers;
        for (const row of value) {
            if (row?.byteLength >= 8192) (buffers ??= []).push(row.buffer);
        }
        return buffers;
    }
}

// One pending notification per observer. Reading the new snapshot re-arms it.
// A map entry exists only while some client is interested in that binary key.
export class Watches {
    #keys = new Map();

    once(key, notify) {
        const name = key.join();
        let listeners = this.#keys.get(name);
        if (!listeners) this.#keys.set(name, listeners = new Set());
        listeners.add(notify);
        return () => {
            if (listeners.delete(notify) && !listeners.size && this.#keys.get(name) === listeners)
                this.#keys.delete(name);
        };
    }

    #change(key) {
        const name = key.join();
        const listeners = this.#keys.get(name);
        if (!listeners) return;
        this.#keys.delete(name);
        for (const notify of listeners) notify();
        listeners.clear();
    }

    published(method, args, result) {
        if (!this.#keys.size || !mutations.has(method) || result === false) return;
        if (method === "command") {
            const [command, parts] = args;
            if (command === "hset" || command === "json.set" || command === "incr") this.#change(parts[0]);
        } else if (method === "mset" || method === "commit") {
            const stride = method === "mset" ? 2 : 4;
            const edits = args[0];
            for (let i = 0; i < edits.length; i += stride) {
                if (stride === 2 || (edits[i + 1][0] & 12)) this.#change(edits[i]);
            }
        } else {
            this.#change(args[0]);
        }
    }
}
