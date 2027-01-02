import { methods } from "./wire.js";
import { open, PubSub, utf8 } from "./index.js";

function assert(ok, label) {
    if (!ok) throw Error(label);
}

function rejects(run, label) {
    try { run(); } catch (error) {
        if (error instanceof WebAssembly.RuntimeError) throw error;
        return;
    }
    throw Error(label);
}

function checkTransfers(db) {
    const key = Uint8Array.of(17);
    const empty = new Uint8Array();
    db.set(empty, empty);
    assert(db.get(empty).length === 0 && db.delete(empty), "empty key and value");
    for (const size of [8191, 8192, 131073, 2]) {
        const value = new Uint8Array(size).fill(23);
        db.set(key, value);
        value[0] = 0;
        const result = db.get(key);
        assert(result.length === size && result[0] === 23 && result.at(-1) === 23, "input ownership");
        result[0] = 1;
        assert(db.get(key)[0] === 23 && db.delete(key), "output ownership");
    }
    // Exercise the same DB 0 escape and TTL on the buffered and raw command paths.
    const reserved = Uint8Array.of(255, 70, 84);
    const escaped = Uint8Array.of(255, 0, 255);
    db.set(reserved, escaped, 60000);
    assert(String(db.command("get", [reserved])) === String(escaped)
        && db.command("pttl", [reserved]) > 0, "buffered write visible to commands");
    db.command("set", [reserved, reserved, utf8.encode("60000")]);
    assert(String(db.get(reserved)) === String(reserved)
        && db.command("pttl", [reserved]) > 0, "command write visible to buffered reads");
    db.delete(reserved);
    const longKey = new Uint8Array(8193).fill(5);
    db.set(longKey, key);
    assert(db.get(longKey)[0] === 17 && db.delete(longKey), "large key fallback");
}

function checkTransactions(db) {
    const a = Uint8Array.of(255, 0, 97), b = utf8.encode("tx:b");
    const empty = new Uint8Array();
    db.mset([a, b, b, empty]);
    const [first, second, again] = db.mget([a, b, a]);
    assert(String(first) === String(b) && !second.length && String(again) === String(first), "batch read");

    const values = [];
    let pulses = 0;
    function read() { values.push(db.watch(b, 1, read)[0]); }
    function pulse() {
        assert(!db.watch(b, 2, pulse, true)[0], "key-only watch copied bytes");
        pulses++;
    }
    read();
    pulse();
    const remove = [a, Uint8Array.of(10), b, empty];
    assert(!db.commit([...remove, b, Uint8Array.of(5), empty, a]), "absent check");
    rejects(() => db.commit([...remove, b, Uint8Array.of(4, 0, 0, 0, 0), empty, a]), "zero TTL");
    assert(db.get(a).length && pulses === 1 && values.length === 1, "aborted transaction leaked");
    assert(db.commit([...remove, b, Uint8Array.of(6), empty, a]), "replace empty");
    assert(db.get(a) === undefined && String(values[1]) === String(a), "atomic write");
    db.set(b, empty);
    db.unwatch(1);
    db.delete(b);
    db.unwatch(2);
    assert(values.length === 3 && !values[2].length && pulses === 4, "watch rearm and cancel");

    db.set(a, utf8.encode("9007199254740991"));
    rejects(() => db.command("incr", [a]), "unsafe JS counter");
    assert(utf8.decode(db.get(a)) === "9007199254740991", "overflow published a change");
    assert(db.command("incr", [a, utf8.encode("-1")]) === 9007199254740990, "exact JS counter");
    db.delete(a);
    db.set(a, utf8.encode("-9007199254740991"));
    rejects(() => db.command("decr", [a]), "unsafe JS decrement");
    assert(utf8.decode(db.get(a)) === "-9007199254740991", "underflow changed counter");
    db.delete(a);

    let changed = 0;
    db.watch(a, 3, () => changed++, true);
    assert(db.command("exists", [a]) === false && !changed, "read notified watch");
    assert(db.command("setbit", [a, utf8.encode("1"), utf8.encode("1")]) === false,
        "SETBIT returns the previous bit");
    assert(changed === 1, "false reply suppressed a write");
    db.unwatch(3);
    db.delete(a);
    assert(db.command("hset", [a, b, empty]) === 1, "single hash insert");
    assert(db.command("hget", [a, b]).length === 0, "empty hash field");
    assert(db.command("hget", [a, a]) === null, "missing hash field");
    db.delete(a);
    db.command("mset", [a, b, b, empty]);
    const batch = db.command("mget", [a, b]);
    assert(String(batch[0]) === String(b) && !batch[1].length, "raw command batch");
    db.delete(a);
    db.delete(b);
}

export async function check() {
    const [store, nested] = await Promise.all([open({ encoding: "bytes" }), open({ encoding: "bytes" })]);
    const commands = new Set();
    for (let proto = store; proto; proto = Object.getPrototypeOf(proto)) {
        for (const name of Object.getOwnPropertyNames(proto))
            if (name.startsWith("x") && typeof store[name] === "function") commands.add(name);
    }
    assert(commands.size > 0 && [...commands].sort().join() === methods.filter(m => m.startsWith("x")).sort().join(),
        "shared and local stream methods");
    checkTransfers(store);
    checkTransactions(store);
    // A nested call during conversion must not overwrite the outer key.
    const value = { valueOf() { nested.set([8], [9]); return 10; } };
    store.set([7], [value]);
    assert(store.get([7])[0] === 10 && nested.get([8])[0] === 9, "nested transfer");
    assert(store.get([8]) === undefined, "independent stores");
    nested.close();
    const key = Uint8Array.of(0, 255);
    const bytes = Uint8Array.of(3, 0, 128);
    store.set(key, bytes);
    bytes[0] = 42;
    assert(String(store.get(key)) === "3,0,128", "binary round trip");
    assert(store.delete(key) && store.get(key) === undefined, "delete");
    store.set(key, bytes, 250);
    assert(store.get(key)?.[0] === 42, "early expiry");
    await new Promise(resolve => setTimeout(resolve, 350));
    assert(store.get(key) === undefined, "missed expiry");

    const users = await open();
    const text = await open({ encoding: "utf8" });
    users.set("用户", { name: "Nazo", roles: ["a", "b"], active: true });
    assert(users.get("用户").roles[1] === "b" && users.get("用户").active, "default JSON");
    users.set("用户", null);
    assert(users.get("用户") === null && users.delete("用户") && users.get("用户") === undefined, "missing vs null");
    rejects(() => users.set("bad", undefined), "undefined JSON");
    text.set("txt", "\uFEFF你好");
    assert(text.get("txt") === "\uFEFF你好", "text round trip");
    rejects(() => text.xadd(utf8.encode("txt"), [key, bytes]), "wrong type");
    assert(text.get("txt") === "\uFEFF你好", "unchanged after error");
    for (const key of ["", "键".repeat(2730), "键".repeat(2731), "😀".repeat(3000)]) {
        users.set(key, "value");
        assert(users.get(key) === "value" && users.delete(key), "UTF-8 key boundary");
    }
    const large = "x".repeat(131073);
    users.set("large", large);
    assert(users.get("large") === large, "large JSON fallback");
    users.close();
    users.close();
    rejects(() => users.get("closed"), "closed store");
    text.close();
    const custom = await open({ encoding: {
        encode: n => Uint8Array.of(n),
        decode: bytes => bytes[0],
    } });
    custom.set("count", 42);
    assert(custom.get("count") === 42, "custom encoding");
    custom.close();
    const field = utf8.encode("f");
    const group = utf8.encode("g");
    const user = utf8.encode("u");
    rejects(() => store.xadd(key, [field]), "incomplete field");
    const first = store.xadd(key, [field, bytes, field, key], "9007199254740993-1");
    const last = store.xadd(key, [field, bytes]);
    rejects(() => store.get(key), "wrong type on buffered GET");
    const [[id, fields]] = store.xrange(key, "-", "+", 1);
    assert(id === "9007199254740993-1" && fields.length === 4 &&
        String(fields[1]) === "42,0,128" && String(fields[3]) === "0,255", "ordered fields");
    assert(store.xlen(key) === 2 && store.xread([field, key], ["0", first])[0][1][0][0] === last, "cursor");
    store.xgroup_create(key, group, "0", false);
    assert(store.xreadgroup(key, group, user, ">", 1)[0][0] === first, "delivery");
    assert(store.xpending_count(key, group) === 1, "pending");
    assert(store.xreadgroup(key, group, user, "0")[0][0] === first, "replay");
    const other = utf8.encode("other");
    const [next, claimed, deleted] = store.xautoclaim(key, group, other, 0, "0-0", 10);
    assert(next === "0-0" && claimed[0][0] === first && !deleted.length, "claim");
    assert(!store.xreadgroup(key, group, user, "0").length, "transferred");
    assert(store.xack(key, group, [first]) === 1, "ack");
    assert(store.xreadgroup(key, group, user, ">", 1, true)[0][0] === last, "no ack");
    assert(store.xpending_count(key, group) === 0 && store.xgroup_destroy(key, group), "group cleanup");
    assert(store.xtrim(key, 1) === 1 && store.xdel(key, [last]) === 1, "trim and delete");
    store.close();

    const bus = new PubSub();
    const messages = [];
    const sub = bus.subscriber(4096, () => {
        let message;
        while ((message = sub.tryRecv()) !== undefined) messages.push(message);
    });
    const glob = bus.subscriber(4096);
    const pattern = utf8.encode("*");
    sub.subscribe(key);
    glob.psubscribe(pattern);
    assert(bus.publish(key, bytes) === 2 && bus.publish(key, field) === 2, "fan out");
    bytes[0] = 0;
    assert(!messages.length, "deferred notification");
    await Promise.resolve();
    assert(messages.length === 2 && String(messages[0][1]) === "42,0,128" &&
        messages[0][2] === undefined && String(messages[1][1]) === String(field), "FIFO");
    const [channel, , matched] = glob.tryRecv();
    assert(String(channel) === String(key) && String(matched) === String(pattern), "pattern");
    sub.unsubscribe(key);
    glob.punsubscribe(pattern);
    assert(bus.publish(key, bytes) === 0, "unsubscribe");
    const slow = bus.subscriber(1);
    slow.subscribe(key);
    assert(bus.publish(key, bytes) === 0, "budget");
    rejects(() => slow.tryRecv(), "overflow");
    slow.free();
    sub.free();
    glob.free();
    bus.free();
    if (typeof document === "undefined") await checkPersistence();
}

if (typeof document === "undefined") {
    await check();
    postMessage("Passed");
}

async function checkPersistence() {
    const name = crypto.randomUUID();
    const key = Uint8Array.of(0, 255);
    const stream = utf8.encode("s");
    const group = utf8.encode("g");
    const directory = await (await navigator.storage.getDirectory()).getDirectoryHandle("nazo-state", {create:true});
    const options = { encoding: "bytes" };
    try {
        const users = await open(name);
        users.set("alice", { name: "Alice" });
        const busy = await open(name).then(() => false, e => e.message.includes("already open"));
        assert(busy, "same name lock");
        const saved = users.checkpoint();
        await Promise.all([saved, users.close(), users.close()]);
        rejects(users.checkpoint, "closed checkpoint");
        const restored = await open(name);
        assert(restored.get("alice").name === "Alice", "persistent JSON");
        await restored.close();
        const raw = await open(name, options);
        assert(utf8.decode(raw.get(utf8.encode("alice"))) === '{"name":"Alice"}', "plain JSON bytes");
        await raw.close();
        {
            const db = await open(name, { ...options, durability: "sync" });
            checkTransfers(db);
            checkTransactions(db);
            db.set(key, new Uint8Array(131073).fill(251));
            db.set(group, key, 250);
            db.xadd(stream, [key, group], "1-0");
            db.xgroup_create(stream, group, "0", false);
            db.xreadgroup(stream, group, key, ">");
            await db.close();
        }
        const original = await directory.getFileHandle(name);
        const length = (await original.getFile()).size;
        const handle = await original.createSyncAccessHandle();
        handle.write(Uint8Array.of(1, 2, 3), { at: length });
        handle.close();
        {
            const db = await open(name, { ...options, durability: "everysec" });
            assert(db.get(key)?.[131072] === 251, "WAL without checkpoint");
            assert((await original.getFile()).size === length, "repair torn tail");
            db.set(key.subarray(0, 1), group);
            db.flush();
            const delta = (await original.getFile()).size - length;
            assert(delta > 0 && delta < 64, "incremental WAL");
            const saved = db.checkpoint();
            rejects(db.checkpoint, "overlapping checkpoint");
            await saved;
            await db.close();
        }
        await new Promise(resolve => setTimeout(resolve, 350));
        {
            const db = await open(name, options);
            assert(db.get(key)?.[131072] === 251, "checkpoint cut");
            assert(db.get(group) === undefined, "offline expiry");
            assert(db.xpending_count(stream, group) === 1, "pending after restore");
            assert(db.xack(stream, group, ["1-0"]) === 1, "ack after restore");
            db.delete(key);
            await db.checkpoint();
            await db.close();
        }
        {
            const db = await open(name, options);
            assert(db.get(key) === undefined && db.xpending_count(stream, group) === 0, "replaced checkpoint");
            assert(db.xrange(stream, "-", "+")[0][0] === "1-0", "event after restore");
            await db.close();
        }
        const file = await directory.getFileHandle(name);
        const proto = FileSystemSyncAccessHandle.prototype;
        const write = proto.write;
        {
            const db = await open(name, options);
            try {
                proto.write = () => 0;
                await db.checkpoint().then(
                    () => { throw Error("checkpoint unexpectedly succeeded"); },
                    error => assert(error.message.includes("no progress"), "checkpoint write failed"),
                );
            } finally { proto.write = write; }
            db.set(key, group);
            await db.close();
        }
        {
            const db = await open(name, options);
            assert(String(db.get(key)) === String(group), "continued on original WAL");
            assert(db.xlen(stream) === 1, "failed checkpoint preserved stream");
            db.delete(key);
            try {
                proto.write = () => 0;
                rejects(() => db.set(key, group), "write failure");
            } finally { proto.write = write; }
            rejects(() => db.set(key, group), "failed handle fenced");
            assert(await db.close().then(() => false, () => true), "failed write reported at close");
        }
        {
            const db = await open(name, options);
            db.set(utf8.encode("pending-close"), group);
            const original = proto.flush;
            let flushed = false;
            try {
                proto.flush = function () { original.call(this); flushed = true; };
                proto.write = () => 0;
                const results = await Promise.allSettled([db.checkpoint(), db.close()]);
                assert(results.every(r => r.status === "rejected"
                    && r.reason.message.includes("no progress")), "checkpoint error reaches close");
                assert(flushed, "close flushes the surviving writer");
            } finally {
                proto.write = write;
                proto.flush = original;
            }
        }
        for (const fault of ["timer", "move", "reopen"]) await checkFencing(name, fault);
        const failing = await open(name);
        failing.set("closing", true);
        const flush = proto.flush;
        try {
            proto.flush = () => { throw Error("flush failed"); };
            await failing.close().then(
                () => { throw Error("close unexpectedly succeeded"); },
                error => assert(error.message === "flush failed", "close reports flush error"),
            );
        } finally { proto.flush = flush; }
        const reopened = await open(name, options);
        assert(String(reopened.get(utf8.encode("pending-close"))) === String(group), "surviving writer persisted");
        assert(reopened.get(key) === undefined, "failed write absent");
        await reopened.close();
        const writer = await file.createWritable();
        const data = new Uint8Array(await (await file.getFile()).arrayBuffer());
        data[data.length-1] ^= 1;
        await writer.write(data);
        await writer.close();
        let rejected = false;
        try { await open(name); } catch (error) {
            rejected = error.message.includes("checksum");
        }
        assert(rejected, "corrupt checkpoint");
    } finally {
        await directory.removeEntry(name);
    }
}

async function checkFencing(name, fault) {
    const db = await open(name, { durability: fault === "timer" ? "everysec" : "write" });
    db.set("cut", fault);
    const fail = () => { throw Error(fault); };
    if (fault === "timer") {
        const proto = FileSystemSyncAccessHandle.prototype;
        const flush = proto.flush;
        try {
            await new Promise(resolve => {
                proto.flush = () => { resolve(); fail(); };
            });
        } finally { proto.flush = flush; }
    } else {
        const proto = FileSystemFileHandle.prototype;
        const method = fault === "move" ? "move" : "createSyncAccessHandle";
        const original = proto[method];
        let opened = 0;
        try {
            proto[method] = function (...args) {
                if (fault === "move" || ++opened === 2) fail();
                return original.apply(this, args);
            };
            await db.checkpoint().then(
                () => { throw Error("expected " + fault); },
                error => assert(error.message === fault, "injected " + fault),
            );
        } finally { proto[method] = original; }
    }
    rejects(() => db.get("cut"), fault + " allowed read");
    rejects(() => db.xlen(utf8.encode("s")), fault + " allowed stream read");
    rejects(() => db.set("cut", "late"), fault + " allowed write");
    rejects(db.flush, fault + " allowed flush");
    assert(await db.close().then(() => false, () => true), fault + " close");
    const restored = await open(name);
    assert(restored.get("cut") === fault, fault + " recovery");
    await restored.close();
}
