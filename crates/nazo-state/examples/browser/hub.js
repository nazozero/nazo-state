import { busy, maxPending, methods, releasing, transfer, Watches } from "./wire.js";

// One named SharedWorker per database. The owner holds the only Wasm store.
const clients = new Set();
const watches = new Watches();

function detach(client) {
    for (const stop of client.watches.values()) stop();
    client.watches.clear();
    return clients.delete(client);
}
const maxRequests = 2048;
let requests = 0;
let writer, mode, sequence = 0, queue = Promise.resolve();

function lost(client) {
    if (writer?.client !== client) return;
    writer.port.close();
    writer.reject?.(Error("Database owner disconnected"));
    writer = undefined;
}

function request(...args) {
    return new Promise((resolve, reject) => {
        const owner = writer;
        owner.reject = reject;
        owner.port.onmessage = ({ data: [value, error] }) => {
            owner.reject = owner.port.onmessage = null;
            if (error) reject(Error(error));
            else resolve(value);
        };
        owner.port.postMessage(args);
    });
}

async function attach(client) {
    const { port1, port2 } = new MessageChannel();
    writer = { client, port: port1, generation: ++sequence };
    client.port.postMessage(["host", sequence], [port2]);
    try { await request("open", client.name, mode); }
    catch (error) { lost(client); throw error; }
}

async function closeWriter() {
    const { client } = writer;
    try { await request("close"); }
    finally { lost(client); }
}

async function execute(client, method, args) {
    switch (method) {
        case "open": {
            const [token, name, durability] = args;
            if (clients.size && durability !== mode) throw Error("Database durability differs");
            mode = durability;
            client.name = name;
            navigator.locks.request(token, () => {
                client.gone = true;
                lost(client);
                detach(client);
                client.port.close();
            });
            // A peer may reopen while the fenced owner's page is still alive.
            // Wait for close to release the OPFS lock even when it reports the fence.
            if (writer) {
                try { await request("healthy"); }
                catch {
                    if (writer) await closeWriter().catch(() => {});
                }
            }
            if (!writer && !client.gone) await attach(client);
            if (client.gone) throw Error("Page disconnected");
            clients.add(client);
            return;
        }
        case "close":
            if (!detach(client) || !writer) return;
            return writer.client === client ? closeWriter() : request("flush");
        case "unwatch": {
            const [id] = args;
            client.watches.get(id)?.();
            client.watches.delete(id);
            return;
        }
        case "watch": {
            const [key, id, keysOnly] = args;
            client.watches.get(id)?.();
            client.watches.set(id, watches.once(key, () => {
                client.watches.delete(id);
                client.port.postMessage(["change", id]);
            }));
            method = "snapshot";
            args = [key, keysOnly];
            break;
        }
        case "subscribe": client.subs.set(args[1], args[0]); return;
        case "unsubscribe": client.subs.delete(args[0]); return;
        case "publish": {
            // Reserve room for the entire fan-out before notifying any subscriber.
            for (const peer of clients) {
                if (peer.events + peer.subs.size <= maxPending) continue;
                let needed = peer.events;
                for (const channel of peer.subs.values()) {
                    if (channel === args[0] && ++needed > maxPending) throw Error(busy);
                }
            }
            let count = 0;
            for (const peer of clients) {
                for (const [id, channel] of peer.subs) {
                    if (channel !== args[0]) continue;
                    peer.port.postMessage(["event", id, args[1]]);
                    peer.events++;
                    count++;
                }
            }
            return count;
        }
    }
    if (!["set", "get", "delete"].includes(method) && !methods.includes(method))
        throw Error("Unknown database operation");
    if (!writer) await attach(client);
    try {
        const result = await request(method, ...args);
        watches.published(method, args, result);
        return result;
    } catch (error) {
        // An owner can exit between dispatch and reply. Never replay a mutation.
        if (writer) throw error;
        // The WAL may already contain the write. Ask affected observers to re-read.
        watches.published(method, args);
        if (client.gone || !["get", "mget", "snapshot", "xlen", "xrange", "xread", "xpending_count"].includes(method))
            throw error;
        await attach(client);
        return request(method, ...args);
    }
}

onconnect = ({ ports: [port] }) => {
    const client = { port, subs: new Map(), watches: new Map(), events: 0 };
    port.onmessage = ({ data: [id, method, ...args] }) => {
        if (id === "received") {
            client.events -= method;
            return;
        }
        if (id === "failed") {
            if (writer?.generation === method) lost(client);
            return;
        }
        if (requests >= maxRequests && !releasing(method)) {
            port.postMessage([id, undefined, busy]);
            return;
        }
        requests++;
        queue = queue.then(async () => {
            try {
                if (client.gone) return;
                const value = await execute(client, method, args);
                port.postMessage([id, value], transfer(value, method));
            } catch (error) {
                port.postMessage([id, undefined, error.message]);
            } finally {
                requests--;
            }
        });
    };
};
