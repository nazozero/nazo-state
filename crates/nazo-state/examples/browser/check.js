import { open, PubSub, json, typed, utf8, withOPFS } from "./index.js";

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
    db.put(empty, empty);
    assert(db.get(empty).length === 0 && db.delete(empty), "empty key and value");
    for (const size of [8191, 8192, 131073, 2]) {
        const value = new Uint8Array(size).fill(23);
        db.put(key, value);
        value[0] = 0;
        const result = db.get(key);
        assert(result.length === size && result[0] === 23 && result.at(-1) === 23, "input ownership");
        result[0] = 1;
        assert(db.get(key)[0] === 23 && db.delete(key), "output ownership");
    }
    const longKey = new Uint8Array(8193).fill(5);
    db.put(longKey, key);
    assert(db.get(longKey)[0] === 17 && db.delete(longKey), "large key fallback");
}

export async function check() {
    const [store, nested] = await Promise.all([open(), open()]);
    checkTransfers(store);
    // A nested call during conversion must not overwrite the outer key.
    const value = { valueOf() { nested.put([8], [9]); return 10; } };
    store.put([7], [value]);
    assert(store.get([7])[0] === 10 && nested.get([8])[0] === 9, "nested transfer");
    assert(store.get([8]) === undefined, "independent stores");
    nested.free();
    const key = Uint8Array.of(0, 255);
    const bytes = Uint8Array.of(3, 0, 128);
    store.put(key, bytes);
    bytes[0] = 42;
    assert(String(store.get(key)) === "3,0,128", "binary round trip");
    assert(store.delete(key) && store.get(key) === undefined, "delete");
    store.put(key, bytes, 250);
    assert(store.get(key)?.[0] === 42, "early expiry");
    await new Promise(resolve => setTimeout(resolve, 350));
    assert(store.get(key) === undefined, "missed expiry");

    const users = typed(store, json);
    const text = typed(store, utf8);
    users.put("用户", { name: "Nazo", roles: ["a", "b"], active: true });
    assert(users.get("用户").roles[1] === "b" && JSON.parse(text.get("用户")).active, "shared codecs");
    users.put("用户", null);
    assert(users.get("用户") === null && users.delete("用户") && users.get("用户") === undefined, "missing vs null");
    rejects(() => users.put("bad", undefined), "undefined JSON");
    text.put("txt", "\uFEFF你好");
    assert(text.get("txt") === "\uFEFF你好", "text round trip");
    rejects(() => store.xadd(utf8.encode("txt"), [key, bytes]), "wrong type");
    assert(text.get("txt") === "\uFEFF你好", "unchanged after error");
    const field = utf8.encode("f");
    const group = utf8.encode("g");
    const user = utf8.encode("u");
    rejects(() => store.xadd(key, [field]), "incomplete field");
    const first = store.xadd(key, [field, bytes, field, key], "9007199254740993-1");
    const last = store.xadd(key, [field, bytes]);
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
    store.free();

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
    try {
        await withOPFS(name, db => {
            checkTransfers(db);
            db.put(key, new Uint8Array(131073).fill(251));
            db.put(group, key, 250);
            db.xadd(stream, [key, group], "1-0");
            db.xgroup_create(stream, group, "0", false);
            db.xreadgroup(stream, group, key, ">");
        }, "sync");
        const original = await directory.getFileHandle(name);
        const length = (await original.getFile()).size;
        const handle = await original.createSyncAccessHandle();
        handle.write(Uint8Array.of(1, 2, 3), { at: length });
        handle.close();
        await withOPFS(name, async db => {
            assert(db.get(key)?.[131072] === 251, "WAL without checkpoint");
            assert((await original.getFile()).size === length, "repair torn tail");
            db.put(key.subarray(0, 1), group);
            db.flush();
            const delta = (await original.getFile()).size - length;
            assert(delta > 0 && delta < 64, "incremental WAL");
            const saved = db.checkpoint();
            rejects(db.checkpoint, "overlapping checkpoint");
            await saved;
        }, "everysec");
        await new Promise(resolve => setTimeout(resolve, 350));
        await withOPFS(name, async db => {
            assert(db.get(key)?.[131072] === 251, "checkpoint cut");
            assert(db.get(group) === undefined, "offline expiry");
            assert(db.xpending_count(stream, group) === 1, "pending after restore");
            assert(db.xack(stream, group, ["1-0"]) === 1, "ack after restore");
            db.delete(key);
            await db.checkpoint();
        });
        await withOPFS(name, db => {
            assert(db.get(key) === undefined && db.xpending_count(stream, group) === 0, "replaced checkpoint");
            assert(db.xrange(stream, "-", "+")[0][0] === "1-0", "event after restore");
        });
        const file = await directory.getFileHandle(name);
        const proto = FileSystemSyncAccessHandle.prototype;
        const write = proto.write;
        await withOPFS(name, async db => {
            try {
                proto.write = () => 0;
                await db.checkpoint().then(
                    () => { throw Error("checkpoint unexpectedly succeeded"); },
                    error => assert(error.message.includes("no progress"), "checkpoint write failed"),
                );
            } finally { proto.write = write; }
            db.put(key, group);
        });
        await withOPFS(name, db => {
            assert(String(db.get(key)) === String(group), "continued on original WAL");
            assert(db.xlen(stream) === 1, "failed checkpoint preserved stream");
            db.delete(key);
            try {
                proto.write = () => 0;
                rejects(() => db.put(key, group), "write failure");
            } finally { proto.write = write; }
            rejects(() => db.put(key, group), "failed handle fenced");
        });
        await withOPFS(name, db => assert(db.get(key) === undefined, "failed write absent"));
        const writer = await file.createWritable();
        const data = new Uint8Array(await (await file.getFile()).arrayBuffer());
        data[data.length-1] ^= 1;
        await writer.write(data);
        await writer.close();
        let rejected = false;
        try { await withOPFS(name, () => {}); } catch (error) {
            rejected = error.message.includes("checksum");
        }
        assert(rejected, "corrupt checkpoint");
    } finally {
        await directory.removeEntry(name);
    }
}
