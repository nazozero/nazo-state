import { Store } from "./browser.js";

async function existingFile(directory, name) {
    try {
        return await directory.getFileHandle(name);
    } catch (error) {
        if (error.name !== "NotFoundError") throw error;
    }
}

async function save(handle, bytes) {
    const writer = await handle.createWritable();
    try {
        await writer.write(bytes);
        await writer.close();
    } catch (error) {
        await writer.abort().catch(() => {});
        throw error;
    }
}

// Serialize the entire read-modify-checkpoint session across windows and workers.
export async function withOPFS(name, run) {
    return navigator.locks.request("nazo-state:" + name, async () => {
        const root = await navigator.storage.getDirectory();
        const directory = await root.getDirectoryHandle("nazo-state", { create: true });
        let handle = await existingFile(directory, name);
        const file = await handle?.getFile();
        const store = file ? Store.restore(new Uint8Array(await file.arrayBuffer())) : new Store();

        async function commit(bytes) {
            if (handle) return save(handle, bytes);
            const first = await directory.getFileHandle(name, { create: true });
            try {
                await save(first, bytes);
                handle = first;
            } catch (error) {
                // A failed first write otherwise leaves an empty, invalid image.
                await directory.removeEntry(name);
                throw error;
            }
        }

        let pending;
        function checkpoint() {
            if (pending) throw new Error("Checkpoint already in progress");
            pending = commit(store.snapshot()).finally(() => { pending = undefined; });
            return pending;
        }
        try {
            return await run(store, checkpoint);
        } finally {
            store.free();
            await pending;
        }
    });
}
