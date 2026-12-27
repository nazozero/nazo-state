// Module worker served beside the browser example by the acceptance job.
import { open, utf8 } from "./index.js";

onmessage = ({data}) => exchange(data).catch(error => postMessage(error.stack));

async function exchange({wal, phase}) {
    const directory = await (await navigator.storage.getDirectory()).getDirectoryHandle("nazo-state", {create:true});
    const name = crypto.randomUUID();
    const handle = await directory.getFileHandle(name, {create:true});
    const writer = await handle.createWritable();
    await writer.write(wal);
    await writer.close();
    const stream = utf8.encode("events"), group = utf8.encode("group");
    const raw = await open(name, { encoding: "bytes" });
    try {
        if (utf8.decode(raw.get(utf8.encode("ttl"))) !== "live" || raw.get(utf8.encode("blob"))?.[131072] !== 165 ||
            raw.xpending_count(stream, group) !== 1) throw Error("native WAL mismatch");
    } finally {
        await raw.close();
    }
    const db = await open(name, { durability: phase === "ack" ? "sync" : "write" });
    try {
        if (phase === "ack") {
            if (db.get("web").source !== "native" || db.xack(stream, group, ["9007199254740993-1"]) !== 1)
                throw Error("native checkpoint mismatch");
            db.delete("gone");
        } else if (phase === "relay") {
            if (db.get("web").source !== "checkpoint") throw Error("browser checkpoint mismatch");
            db.set("web", { source: "tail" });
        } else {
            db.set("web", { source: "checkpoint" });
            await db.checkpoint();
        }
    } finally {
        await db.close();
    }
    const file = await directory.getFileHandle(name);
    const result = await (await file.getFile()).arrayBuffer();
    await directory.removeEntry(name);
    postMessage(result);
}
