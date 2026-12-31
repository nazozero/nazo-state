// Explicit codecs keep the raw byte format usable by other clients.
export const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export function stringKey(key) {
    if (typeof key !== "string") throw TypeError("Expected a string key");
    return key;
}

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

export function codecFor(encoding = "json") {
    if (encoding === "bytes") return null;
    if (encoding === "json") return json;
    if (encoding === "utf8") return utf8;
    if (typeof encoding?.encode !== "function" || typeof encoding?.decode !== "function")
        throw TypeError("Unknown value encoding");
    return encoding;
}
