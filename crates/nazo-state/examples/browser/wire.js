// Keep both ends of each message port bounded, even with a stalled peer.
export const maxPending = 512;
export const busy = "Shared database busy";

// A failed writer election may retry only operations without side effects.
const reads = ["xlen", "xpending_count", "xrange", "xread"];
export const retryable = new Set(["get", ...reads]);

// Operations forwarded without value conversion by the page adapter.
export const methods = [
    "xack", "xadd", "xautoclaim", "xdel", "xgroup_create", "xgroup_destroy",
    ...reads, "xreadgroup", "xtrim", "flush", "checkpoint",
];

export const supported = new Set(["set", "get", "delete", ...methods]);

// GET returns a fresh byte array. Neither worker needs it after replying.
export function transfer(value) {
    return value instanceof Uint8Array ? [value.buffer] : undefined;
}
