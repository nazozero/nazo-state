# NazoState for browsers

Install with `npm install @nazozero/nazo-state`. The ESM package includes TypeScript
declarations and loads only the matching WebAssembly module after a Memory64 probe.

```js
import init, { Store, typed, utf8 } from "@nazozero/nazo-state";

await init();
const db = new Store();
try {
    const names = typed(db, utf8);
    names.put("user:1", "Nazo", 60_000);
    console.log(names.get("user:1"));
} finally {
    db.free();
}
```

Use a bundler that handles dynamic imports and asset URLs relative to
`import.meta.url`, or serve the unpacked directory intact and import `./index.js`.
For persistence, call `withOPFS` after initialization in a dedicated worker
on a secure origin. See the [browser guide](https://github.com/nazozero/nazo-state/blob/main/docs/integration/embedded.md)
for WAL modes, checkpoints, streams and Pub/Sub.
