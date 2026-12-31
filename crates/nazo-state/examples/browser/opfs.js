// A single dedicated worker owns this cursor and the exclusive access handle.
class WalFile {
    end = 0;
    dirty = false;
    constructor(handle, sync) {
        this.handle = handle;
        this.sync = sync;
    }
    size() { return this.handle.getSize(); }
    read(at, dst) {
        return this.handle.read(dst, { at });
    }
    position(end) {
        if (this.size() !== end) this.handle.truncate(end);
        this.end = end;
        this.handle.flush();
        this.dirty = false;
    }
    append(bytes) {
        let offset = 0;
        while (offset < bytes.length) {
            const n = this.handle.write(bytes.subarray(offset), { at: this.end });
            if (!n) throw Error("OPFS write made no progress");
            offset += n;
            this.end += n;
        }
        this.dirty = true;
        if (this.sync) this.flush();
    }
    flush() {
        if (this.dirty) {
            this.handle.flush();
            this.dirty = false;
        }
    }
}

async function compact(root, directory, name, wal, db) {
    const staging = await root.getDirectoryHandle("nazo-state-tmp", { create: true });
    const temp = await staging.getFileHandle(name, { create: true });
    try {
        if (!temp.move) throw Error("OPFS checkpoint requires FileSystemHandle.move");
        const output = await temp.createSyncAccessHandle();
        try {
            output.truncate(0);
            db.writeCheckpoint(new WalFile(output, false));
            output.flush();
        } finally {
            output.close();
        }
        // The cut and closing the retired writer share a synchronous worker turn.
        db.flush();
    } catch (error) {
        await staging.removeEntry(name);
        throw error;
    }
    let moved = false;
    try {
        wal.handle.close();
        wal.handle = null;
        await temp.move(directory, name);
        moved = true;
        wal.handle = await temp.createSyncAccessHandle();
        wal.end = wal.size();
    } catch (error) {
        // After retiring the writer, only reopening can establish a valid cursor.
        db.fence();
        if (!moved) await staging.removeEntry(name);
        throw error;
    }
}

export function openFile(name, Store, mode = "write") {
    if (typeof FileSystemSyncAccessHandle === "undefined") throw Error("OPFS requires a dedicated worker");
    if (!["write", "sync", "everysec"].includes(mode)) throw Error("Unknown WAL mode");
    // Hold the name across checkpoint's close/move/reopen window.
    let done;
    return new Promise((resolve, reject) => {
        done = navigator.locks.request("nazo-state:" + name, { ifAvailable: true }, lock =>
            session(lock, resolve));
        done.catch(reject);
    });

    async function session(lock, ready) {
        if (!lock) throw Error("Database already open");
        const root = await navigator.storage.getDirectory();
        const directory = await root.getDirectoryHandle("nazo-state", { create: true });
        let file, fresh = false;
        try { file = await directory.getFileHandle(name); }
        catch (error) {
            if (error.name !== "NotFoundError") throw error;
            file = await directory.getFileHandle(name, { create: true });
            fresh = true;
        }
        let wal, db, timer, pending, closing = false;
        function flush() {
            db.healthy();
            try { wal.flush(); }
            catch (error) { db.fence(); throw error; }
        }
        function checkpoint() {
            if (closing) throw Error("Database closed");
            if (pending) throw Error("Checkpoint already in progress");
            pending = compact(root, directory, name, wal, db).finally(() => { pending = undefined; });
            return pending;
        }
        try {
            wal = new WalFile(await file.createSyncAccessHandle(), mode === "sync");
            if (!fresh && !wal.size()) throw Error("Incomplete WAL header");
            db = new Store(wal);
            db.checkpoint = checkpoint;
            db.flush = flush;
            if (mode === "everysec") {
                timer = setInterval(() => {
                    try { flush(); }
                    catch { clearInterval(timer); }
                }, 1000);
            }
            await new Promise(release => {
                db.close = () => {
                    closing = true;
                    release();
                    return done;
                };
                if (Symbol.asyncDispose) db[Symbol.asyncDispose] = db.close;
                if (Symbol.dispose) db[Symbol.dispose] = undefined;
                ready(db);
            });
        } finally {
            clearInterval(timer);
            try {
                if (pending) {
                    // Preserve a failed move/reopen. If the writer was never
                    // retired, its outstanding writes still need a flush.
                    await pending.finally(() => { if (wal.handle) flush(); });
                } else if (db) {
                    // Also report a previously fenced store with no live handle.
                    flush();
                }
            } finally {
                db?.free();
                wal?.handle?.close();
                if (fresh && !db) await directory.removeEntry(name);
            }
        }
    }
}
