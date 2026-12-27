// Keep both ends of each message port bounded, even with a stalled peer.
export const maxPending = 512;
export const busy = "Shared database busy";

// Operations forwarded without value conversion by the page adapter.
export const methods = [
    "xack", "xadd", "xautoclaim", "xdel", "xgroup_create", "xgroup_destroy",
    "xlen", "xpending_count", "xrange", "xread", "xreadgroup", "xtrim", "flush", "checkpoint",
];

// GET returns a fresh byte array. Neither worker needs it after replying.
export function transfer(value) {
    return value instanceof Uint8Array ? [value.buffer] : undefined;
}
