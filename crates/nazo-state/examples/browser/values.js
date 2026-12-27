// Explicit codecs keep the raw byte format usable by other clients.
export const encoder = new TextEncoder();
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
