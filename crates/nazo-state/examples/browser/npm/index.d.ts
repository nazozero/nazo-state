/// <reference lib="esnext.disposable" />
import type initWasm from "./wasm32/browser.js";
import type { Store as BindingStore } from "./wasm32/browser.js";

export { PubSub, Subscription } from "./wasm32/browser.js";

/** open() initializes Wasm automatically. Use init() for standalone PubSub. */
export default function init(options?: Parameters<typeof initWasm>[0]): Promise<{ readonly memory: WebAssembly.Memory }>;

export interface Codec<T> {
    encode(value: T): Uint8Array;
    decode(bytes: Uint8Array): T;
}
export const utf8: Codec<string>;
export const json: Codec<unknown>;
/** Whether the Flutter Web adapter can use JSON documents and Search. */
export const supportsSearch: boolean;

type Streams = Pick<BindingStore, Extract<keyof BindingStore, `x${string}`>>;
export type Reply = null | boolean | number | string | Uint8Array | Reply[];
interface KV<V, K> extends Streams {
    /** Binary command arguments bypass the handle's value codec. */
    command(method: string, args: Uint8Array[]): Reply;
    mget(keys: Uint8Array[]): (Uint8Array | undefined)[];
    mset(pairs: Uint8Array[]): void;
    set(key: K, value: V, ttlMs?: number): void;
    get(key: K): V | undefined;
    delete(key: K): boolean;
}
export interface Store<V = unknown, K = string> extends KV<V, K>, Disposable {
    close(): void;
}
export interface PersistentStore<V = unknown, K = string> extends KV<V, K>, AsyncDisposable {
    flush(): void;
    checkpoint(): Promise<void>;
    close(): Promise<void>;
}

type AsyncMethods<T> = {
    [P in keyof T]: T[P] extends (...args: infer A) => infer R ? (...args: A) => Promise<Awaited<R>> : never;
};
export interface SharedStore<V = unknown, K = string> extends AsyncMethods<PersistentStore<V, K>> {
    publish(channel: string, message: V): Promise<number>;
    subscribe(channel: string, listener: (message: V) => void, failed?: (message: string) => void): Promise<() => Promise<void>>;
}

/** Windows share a database. A dedicated worker owns a direct synchronous handle. */
type NamedStore<V, K = string> = typeof globalThis extends { window: unknown }
    ? SharedStore<V, K> : PersistentStore<V, K>;
type Persistence = { durability?: "write" | "sync" | "everysec" };
type Encoding<V> = { encoding?: "json" | Codec<V> };
export function open(options: { encoding: "bytes" }): Promise<Store<Uint8Array, Uint8Array>>;
export function open(options: { encoding: "utf8" }): Promise<Store<string>>;
export function open<V = unknown>(options?: Encoding<V>): Promise<Store<V>>;
export function open(name: string, options: Persistence & { encoding: "bytes" }): Promise<NamedStore<Uint8Array, Uint8Array>>;
export function open(name: string, options: Persistence & { encoding: "utf8" }): Promise<NamedStore<string>>;
export function open<V = unknown>(name: string, options?: Persistence & Encoding<V>): Promise<NamedStore<V>>;
