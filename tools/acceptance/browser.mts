import * as NazoState from "@nazozero/nazo-state";

interface User { name: string }
using users = await NazoState.open<User>();
users.set("alice", { name: "Alice" }, 1000);
const user: User | undefined = users.get("alice");
// @ts-expect-error invalid record
users.set("bob", 42);
using names = await NazoState.open({ encoding: "utf8" });
names.set("id", "Nazo");
const name: string | undefined = names.get("id");

const byte: NazoState.Codec<number> = {
    encode: n => Uint8Array.of(n),
    decode: bytes => bytes[0],
};
using counters = await NazoState.open({ encoding: byte });
counters.set("count", 7);
const count: number | undefined = counters.get("count");

await using db = await NazoState.open("events", { encoding: "bytes", durability: "everysec" });
const key = NazoState.utf8.encode("events");
await db.set(key, key, 1000);
const exists: NazoState.Reply = await db.command("exists", [key]);
const fieldCount: NazoState.Reply = users.command("hlen", [key]);
const result: typeof globalThis extends { window: unknown } ? Promise<string> : string =
    db.xadd(key, [key, key]);
const id = await result;
await db.xrange(key, id, id);
await db.flush();
await db.checkpoint();
await db.close();
const bus = new NazoState.PubSub();
const sub = bus.subscriber(1024);
sub.subscribe(key);
bus.publish(key, key);
sub.tryRecv();
sub.free();
bus.free();

// @ts-expect-error bytes require binary keys
db.get("events");
// @ts-expect-error the input buffer belongs to the loader
db.getFrom(null, 0);
// @ts-expect-error the adapter owns the output file
db.writeCheckpoint(null);
// @ts-expect-error close owns the file and Wasm allocation
db.free();
// @ts-expect-error invalid WAL mode
NazoState.open("events", { durability: "async" });
// @ts-expect-error memory stores do not flush
users.flush();

declare const shared: NazoState.SharedStore<User>;
const stop = await shared.subscribe("login", user => user.name);
const sent: number = await shared.publish("login", { name: "Alice" });
await stop();
// @ts-expect-error page reads return promises
const immediate: User | undefined = shared.get("alice");
