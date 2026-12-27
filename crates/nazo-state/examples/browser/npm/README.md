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

## Share a named database across tabs

Open the same name on pages of the same origin and storage partition. Run
the subscriber first. Each page can close its own connection independently.

```js
// Page B
import * as NazoState from "@nazozero/nazo-state";

const db = await NazoState.open("app");
const unsubscribe = await db.subscribe("login", user => console.log(user));
// Later, await unsubscribe() or await db.close().
```

```js
// Page A
import * as NazoState from "@nazozero/nazo-state";

const db = await NazoState.open("app");
const user = { name: "Alice" };
await db.set("alice", user, 60_000); // optional TTL in milliseconds
await db.publish("login", user);
await db.close();
```

Page B can now read `await db.get("alice")`. Use Stream commands for events
that must survive a disconnect. Named databases require a secure context
with OPFS and Web Locks. Pages also require module SharedWorker support.

| Where | Open | Operations |
| --- | --- | --- |
| Window or worker | `open()` | Local memory, synchronous |
| Window | `open("app")` | Shared OPFS, asynchronous |
| Dedicated worker | `open("app")` | Direct OPFS, synchronous KV and Stream |

Use either shared or direct access for a given name at a time. Always
`await db.close()` on named handles.

Batch concurrent calls with `await`. A shared handle permits 512 outstanding
requests and 512 undelivered notifications. Each database admits 2,048 requests.
Overload rejects with `Shared database busy` before execution or broadcast.
Close remains available. After a WAL failure, close the handle and reopen
the database to recover.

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
