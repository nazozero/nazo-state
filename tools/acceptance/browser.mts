import init, { PubSub, Store, json, typed, utf8, withOPFS, type Codec } from "@nazozero/nazo-state";

await init();
const db = new Store();
const key = utf8.encode("events");
db.put(key, key, 1000);
const id: string = db.xadd(key, [key, key]);
db.xrange(key, id, id);
const bus = new PubSub();
const sub = bus.subscriber(1024);
sub.subscribe(key);
bus.publish(key, key);
sub.tryRecv();
sub.free();
bus.free();

const byte: Codec<number> = {
    encode: n => Uint8Array.of(n),
    decode: bytes => bytes[0],
};
const names = typed(db, utf8, byte);
names.put(1, "Nazo");
const name: string | undefined = names.get(1);
// @ts-expect-error custom key codec requires numbers
names.get("1");
// @ts-expect-error the input buffer belongs to the loader
db.getFrom(null, 0);
db.free();

const count: number = await withOPFS("events", async (store, checkpoint, flush) => {
    typed(store, json).put("record", { name });
    flush();
    await checkpoint();
    // @ts-expect-error withOPFS owns this handle
    store.free();
    return store.xlen(key);
}, "everysec");
// @ts-expect-error invalid WAL mode
withOPFS("events", () => {}, "async");
