// Minimal Wasm module with one zero-page i64 memory (memory section, flags = 4).
const memory64 = WebAssembly.validate(Uint8Array.of(
    0, 97, 115, 109, 1, 0, 0, 0, 5, 3, 1, 4, 0
));

export let Store, WalStore, PubSub, Subscription;

export default async function init(options) {
    const bindings = memory64
        ? await import("./wasm64/browser.js")
        : await import("./wasm32/browser.js");
    const wasm = await bindings.default(options);
    ({ Store, WalStore, PubSub, Subscription } = bindings);
    return wasm;
}
