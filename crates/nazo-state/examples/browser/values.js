// Explicit codecs keep the raw byte format usable by other clients.
const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export const utf8 = {
    encode: text => encoder.encode(text),
    decode: bytes => decoder.decode(bytes),
};

export const json = {
    encode(value) {
        const text = JSON.stringify(value);
        if (text === undefined) throw new TypeError("Expected a JSON value");
        return utf8.encode(text);
    },
    decode: bytes => JSON.parse(utf8.decode(bytes)),
};

// The caller owns the store. Views share its keys, TTLs and lifetime.
export function typed(store, codec, keys = utf8) {
    return {
        put(key, value, ttlMs) {
            store.put(keys.encode(key), codec.encode(value), ttlMs);
        },
        get(key) {
            const bytes = store.get(keys.encode(key));
            return bytes === undefined ? undefined : codec.decode(bytes);
        },
        delete: key => store.delete(keys.encode(key)),
    };
}
