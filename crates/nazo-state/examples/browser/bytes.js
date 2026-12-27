// Each Wasm instance has its own memory, even when it imports the same JS module.
export class Reader {
    constructor(memory) {
        this.memory = memory;
    }

    copy(ptr, len) {
        if (!this.bytes?.byteLength) this.bytes = new Uint8Array(this.memory.buffer);
        return this.bytes.slice(ptr, ptr + len);
    }
}
