// Module worker served beside the browser example by the acceptance job.
import init from "./browser.js";
import { withOPFS } from "./opfs.js";
import { typed, utf8 } from "./values.js";

onmessage = ({data}) => exchange(data).catch(error => postMessage(error.stack));

async function exchange({wal, phase}) {
    await init();
    const directory = await (await navigator.storage.getDirectory()).getDirectoryHandle("nazo-state", {create:true});
    const name = crypto.randomUUID();
    const handle = await directory.getFileHandle(name, {create:true});
    const writer = await handle.createWritable();
    await writer.write(wal);
    await writer.close();
    const stream = utf8.encode("events"), group = utf8.encode("group");
    await withOPFS(name, async (db, checkpoint) => {
        const text = typed(db, utf8);
        if (text.get("ttl") !== "live" || db.get(utf8.encode("blob"))?.[131072] !== 165 ||
            db.xpending_count(stream, group) !== 1) throw Error("native WAL mismatch");
        if (phase === "ack") {
            if (text.get("web") !== "native" || db.xack(stream, group, ["9007199254740993-1"]) !== 1)
                throw Error("native checkpoint mismatch");
            text.delete("gone");
        } else if (phase === "relay") {
            if (text.get("web") !== "checkpoint") throw Error("browser checkpoint mismatch");
            text.put("web", "tail");
        } else {
            text.put("web", "checkpoint");
            await checkpoint();
        }
    }, phase === "ack" ? "sync" : "write");
    const file = await directory.getFileHandle(name);
    const result = await (await file.getFile()).arrayBuffer();
    await directory.removeEntry(name);
    postMessage(result);
}
