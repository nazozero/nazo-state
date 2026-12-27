# NazoState for browsers

Install with `npm install @nazozero/nazo-state`. The ESM package includes TypeScript
declarations and loads only the matching WebAssembly module after a Memory64 probe.

```js
import { open, typed, utf8 } from "@nazozero/nazo-state";

const db = await open();
try {
    const names = typed(db, utf8);
    names.put("user:1", "Nazo", 60_000);
    console.log(names.get("user:1"));
} finally {
    db.free();
}
```

If your runtime supports `Symbol.dispose`, use `using db = await open()` in
place of the explicit `try` and `finally` block.

Use a bundler that handles dynamic imports and asset URLs relative to
`import.meta.url`, or serve the unpacked directory intact and import `./index.js`.
For persistence, run this in a dedicated worker on a secure origin. The session
flushes and closes automatically.

```js
import { withOPFS, typed, json } from "@nazozero/nazo-state";

await withOPFS("app", db => {
    typed(db, json).put("user:1", { name: "Nazo" });
});
```

See the [browser guide](https://github.com/nazozero/nazo-state/blob/main/docs/integration/embedded.md)
for WAL modes, checkpoints, streams and Pub/Sub.
