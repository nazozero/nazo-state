# NazoState for browsers

Install with `npm install @nazozero/nazo-state`. The package includes TypeScript
declarations and automatically loads one WebAssembly module (wasm32 or wasm64).

```js
import * as NazoState from "@nazozero/nazo-state";

const db = await NazoState.open();
db.set("alice", { name: "Alice", age: 27 });
console.log(db.get("alice")); // { name: "Alice", age: 27 }
db.delete("alice");
db.close();
```

For persistence, give the database a name in a dedicated worker on a secure
origin. Keep it open for multiple operations. Await close to flush writes and
release the name before reopening.

```js
import * as NazoState from "@nazozero/nazo-state";

const db = await NazoState.open("app");
try {
    db.set("alice", { name: "Alice" }, 60_000); // optional TTL in milliseconds
} finally {
    await db.close();
}
```

Keys are strings and values use JSON by default. Missing keys return
`undefined`. In TypeScript, use `NazoState.open<User>("app")` for a known
record shape. The type parameter does not validate stored data at runtime.

- Use `open({ encoding: "bytes" })` for Uint8Array keys and values in memory.
- Use `open("app", { encoding: "utf8" })` for plain string values on disk.
- Reopen existing data with its original encoding. The WAL stores bytes
  without added type tags.

Bundle the package with support for dynamic imports and asset URLs relative to
`import.meta.url`, or serve the unpacked directory intact and import `./index.js`.
For a Vite production build with a worker, set `worker: { format: "es" }`
in the Vite config so the worker can load the selected module.
See the [browser guide](https://github.com/nazozero/nazo-state/blob/main/docs/integration/embedded.md)
for durability, checkpoints, streams and Pub/Sub.
