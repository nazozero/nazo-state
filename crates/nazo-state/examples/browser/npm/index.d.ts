/// <reference lib="esnext.disposable" />
import type initWasm from "./wasm32/browser.js";
import type { Store as BindingStore, WalStore } from "./wasm32/browser.js";

export { PubSub, Subscription } from "./wasm32/browser.js";

/** Await initialization before reading any exported constructor. */
export default function init(options?: Parameters<typeof initWasm>[0]): Promise<{ readonly memory: WebAssembly.Memory }>;

type BufferedMethods = "putFrom" | "getFrom" | "deleteFrom";
export type Store = Omit<BindingStore, BufferedMethods>;
export const Store: new () => Store;
export function open(): Promise<Store>;

export interface Codec<T> {
    encode(value: T): Uint8Array;
    decode(bytes: Uint8Array): T;
}
export const utf8: Codec<string>;
export const json: Codec<unknown>;

export interface TypedStore<K, V> {
    put(key: K, value: V, ttlMs?: number | null): void;
    get(key: K): V | undefined;
    delete(key: K): boolean;
}
type KV = Pick<Store, "put" | "get" | "delete">;
export function typed<V>(store: KV, codec: Codec<V>): TypedStore<string, V>;
export function typed<V, K>(store: KV, codec: Codec<V>, keys: Codec<K>): TypedStore<K, V>;

export type OPFSStore = Omit<WalStore, BufferedMethods | "writeCheckpoint" | "free" | typeof Symbol.dispose> & {
    flush(): void;
    checkpoint(): Promise<void>;
};

/** The dedicated worker owns the database only for the duration of run. */
export function withOPFS<T>(
    name: string,
    run: (db: OPFSStore) => T,
    mode?: "write" | "sync" | "everysec",
): Promise<Awaited<T>>;
