# NazoState for the browser

Save a draft offline, pick it up after a reload, and tell another tab it changed.
NazoState is an embedded key-value database for JavaScript and TypeScript.
It runs inside the browser using WebAssembly. You don't need a database server
or a network connection to read and write local data.

- **Temporary state** — use synchronous reads and writes with optional per-key expiry.
- **Persistent data** — open a named database in the browser's Origin Private File System (OPFS).
- **Multiple tabs** — share a database and send live updates with Pub/Sub.
- **Event history** — append to a stream and read it back later, even if nobody was listening.

## Install

```sh
npm install @nazozero/nazo-state
```

The package includes ES modules, TypeScript declarations, and both WebAssembly
builds. `open()` loads the one your browser supports (wasm32 or wasm64).
Run the examples in a browser module. For Vite, see [Bundling](#bundling).

## Save a draft across reloads

Run this example on HTTPS or localhost in a browser with OPFS, Web Locks, and
module SharedWorker support. Reload the page to see the previous draft.

```js
import { open } from "@nazozero/nazo-state";

const db = await open("notebook");
try {
  const draft = await db.get("draft:1");
  console.log(draft?.text ?? "No draft yet");
  await db.set("draft:1", { text: "Meet at the library", savedAt: Date.now() });
} finally {
  await db.close();
}
```

In an editor, keep the handle open across edits and close it when you're done.
A named database is local to the browser's storage partition. It doesn't sync
across devices. Browser quotas, eviction, and clearing site data still apply.

## Choose where the data lives

| Open with | Where it runs | Reads and writes | Lifetime |
| --- | --- | --- | --- |
| `await open()` | Page or worker | Synchronous | Private to this handle |
| `await open("notebook")` | Page | Asynchronous | Persistent, shared across tabs |
| `await open("notebook")` | Dedicated worker | Synchronous | Persistent, exclusive access |

Use either shared page access or direct worker access for a given name at a
time. If persistent storage is unavailable, opening a named database rejects
so you can decide whether to offer an in-memory session.

### Cache a result for one minute

```js
import { open } from "@nazozero/nazo-state";

const cache = await open();
try {
  cache.set("search:maps", ["Atlas", "Street map"], 60_000);
  console.log(cache.get("search:maps")); // ["Atlas", "Street map"]
  cache.delete("search:maps");
  console.log(cache.get("search:maps")); // undefined
} finally {
  cache.close();
}
```

The third argument to `set` is an optional TTL in milliseconds.
Missing, deleted, and expired keys return `undefined`.

## Use the Flutter Web adapter

Deploy the complete browser module built from the same revision as the
[nazo_state package](https://github.com/nazozero/nazo-state/tree/main/packages/nazo_state).
Point `NazoOptions.webModule` at its `index.js`. The default build includes
binary keys and values, hashes, counters, streams, transactions, watches and
Pub/Sub. JSON as a JavaScript value codec works in both builds.

For JSON document operations and Search, run `tools/build-browser.sh --search`
in the repository and serve the resulting `target/web/` directory. The module
exports `supportsSearch` so the adapter can identify this build. Use it every
time you open an indexed database. Indexes survive checkpoint and reopen.

`getMany` reads a batch in one
snapshot. `setMany` and the final validation and writes of a `transaction`
each run in one storage operation. A conflicting value aborts the entire
transaction. No storage lock spans the Dart callback.

`watch` streams the current value and subsequent snapshots. `watchKey`
sends an initial signal and invalidations without transferring the value.
A watch can coalesce rapid changes. Expiry refreshes use the remaining TTL
and are subject to browser timer throttling. Cancel unused subscriptions.
In memory, each handle owns its listeners. On a named page database,
watches and Pub/Sub work across tabs connected to the same SharedWorker.

## Notify another tab

Open two tabs on the same origin, in the same storage partition, using the
same worker URL. Run the listener first.

**Tab A** — listen for saves. Leave the connection open.

```js
import { open } from "@nazozero/nazo-state";

const db = await open("notebook");
const unsubscribe = await db.subscribe("draft:saved", ({ key }) => {
  console.log("Draft changed", key);
});

// When the view closes, call await unsubscribe() and await db.close().
```

**Tab B** — save the draft before sending the notification.

```js
import { open } from "@nazozero/nazo-state";

const db = await open("notebook");
try {
  const key = "draft:1";
  await db.set(key, { text: "Meet at noon", savedAt: Date.now() });
  await db.publish("draft:saved", { key });
} finally {
  await db.close();
}
```

Tab A logs `Draft changed draft:1` and can read the new value with
`await db.get("draft:1")`. Pub/Sub delivers live notifications. A tab that was
closed can still read the saved draft, but it won't receive old notifications.

## Keep a replayable event log

When you need every edit, append events to a named stream. Stream keys,
field names, and values are bytes. The included `utf8` and `json` codecs
handle conversion. Entry IDs are strings to preserve precision.

```js
import { open, utf8, json } from "@nazozero/nazo-state";

const db = await open("notebook");
try {
  const stream = utf8.encode("edits");
  const id = await db.xadd(stream, [
    utf8.encode("edit"), json.encode({ key: "draft:1", action: "save" }),
  ]);
  const [[, fields]] = await db.xrange(stream, id, id);
  console.log(json.decode(fields[1])); // { key: "draft:1", action: "save" }
} finally {
  await db.close();
}
```

Use `xread` to read from several streams, `xtrim` to cap history, and
`xreadgroup` with `xack` to track work across consumers.

## Binary commands

Use `command(name, args)` for the shared embedded commands. Arguments are
Uint8Arrays even on JSON or UTF-8 handles. Results are null, booleans, exact
integers, strings, byte arrays or nested arrays. Named stores opened from a
window return promises. Keep using get, set and batch methods for hot paths.

```js
const key = utf8.encode("tasks");
await db.command("rpush", [key, utf8.encode("review")]);
const rows = await db.command("lrange", [key, utf8.encode("0"), utf8.encode("-1")]);
```

See the [command families](https://github.com/nazozero/nazo-state/blob/main/packages/nazo_state/README.md#operations)
for the shared API. Browser builds omit vectors and native disk maintenance.
Use the Search build for JSON document operations and indexes.

## TypeScript and value formats

String keys and JSON values are the default. Give `open` a type parameter
for editor completion and compile-time checks.

```ts
import { open } from "@nazozero/nazo-state";

type Draft = { text: string; savedAt: number };
const db = await open<Draft>("notebook");
try {
  const draft: Draft | undefined = await db.get("draft:1");
  console.log(draft?.text);
} finally {
  await db.close();
}
```

The type parameter doesn't validate stored values at runtime. Reopen a database
with the same encoding you used to write it. JSON, UTF-8 and byte codecs all
store native strings. The database does not record the choice of codec.

| Option | Keys | Values |
| --- | --- | --- |
| `{ encoding: "json" }` | `string` | JSON-serializable values |
| `{ encoding: "utf8" }` | `string` | `string` |
| `{ encoding: "bytes" }` | `Uint8Array` | `Uint8Array` |
| `{ encoding: myCodec }` | `string` | Your type, via `encode(value)` and `decode(bytes)` |

**Upgrading a named database from a build without `command()`**
The new storage format escapes a leading `0xff` in keys and string values.
If your byte keys or encoded values can start with that byte, read the data
with the previous build and write it to a fresh database with this build.
The built-in JSON and UTF-8 codecs need no conversion.

## Durability and maintenance

Named databases write changes to a local write-ahead log. Choose a policy
with `await open("notebook", { durability: "sync" })`. All connections to
the same database must agree on the policy.

| Policy | When a write completes |
| --- | --- |
| `"write"` (default) | After the OPFS write. Use `await db.flush()` for an explicit flush. |
| `"sync"` | After the write and its flush. |
| `"everysec"` | After the write. A timer flushes dirty data about once a second, subject to browser scheduling. |

- `await db.close()` flushes pending writes and releases your connection.
- `await db.checkpoint()` compacts the log. It requires OPFS `move()` support
  and enough free space for a temporary snapshot.
- If the writer disappears during a mutation, check the stored result before
  retrying. After a log write or flush failure, close and reopen the database.
- Keep concurrent requests bounded. A shared handle allows 512 pending requests
  and 512 undelivered notifications. A database admits 2,048 requests.
  If you get `Shared database busy`, let outstanding work finish.

## Bundling

Use a bundler that preserves dynamic imports and asset URLs relative to
`import.meta.url`. For Vite production builds, enable ES module workers in
`vite.config.js`.

```js
export default {
  worker: { format: "es" },
};
```

Without a bundler, serve the unpacked package directory intact over HTTP(S)
and import `open` from its `index.js`. Serve `.wasm` files as `application/wasm`.

[Browser API types](https://github.com/nazozero/nazo-state/blob/main/crates/nazo-state/examples/browser/npm/index.d.ts) · [Report an issue](https://github.com/nazozero/nazo-state/issues) · [Apache-2.0](https://github.com/nazozero/nazo-state/blob/main/LICENSE)
