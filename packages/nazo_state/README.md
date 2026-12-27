# NazoState for Flutter and Dart

Use a local database from Flutter on Android, iOS, macOS, Windows, Linux and
Web. Native builds link the Rust core with Dart FFI. Browser builds load the
[NazoState Wasm package](../../crates/nazo-state/examples/browser/npm/README.md).
The plugin opens no port and has no dependency on the server crate.

## Install from the repository

Keep the checkout intact. The build hook resolves the core and Cargo lockfile
from this workspace. Use Dart 3.10 or newer with native asset hooks, rustup,
and the normal Flutter toolchain for your target. Android needs the NDK and
Apple builds need Xcode. The native crate pins Rust 1.100.0.

```yaml
dependencies:
  nazo_state:
    path: ../nazo-state/packages/nazo_state
```

For Web, copy the contents of the built `target/web/` from
[tools/build-browser.sh](../../tools/build-browser.sh) into the application's
`web/nazo_state/`, preserving the worker scripts and both Wasm directories.
The published `@nazozero/nazo-state` 0.2.0 package has the same layout.
Serve Wasm with the `application/wasm` MIME type. Use localhost or HTTPS.
Change `webModule` for another same-origin module location.

## Choose storage

| Mode | Native | Web |
|---|---|---|
| `memory` | ByteStore | Wasm memory |
| `persistent` | Resident store backed by a WAL | Named OPFS store |
| `disk` | Resident keys and offsets, on-demand values | Unsupported |
| `tiered` | Disk plus a bounded cache of hot values | Unsupported |

Leave `path` unset for memory. Otherwise supply an app-writable native directory
or a browser database name. Use a private application support directory on phones.
On Windows, opening a persistent store also requires permission to open
and flush the directory's ancestors. An ACL or filesystem that denies these
operations will cause the open to fail.
Persistent mode waits for sync by default. Setting `sync: false` acknowledges
writes after the complete OS write. Call `flush()` for a sync barrier. Disk and
tiered stores always sync changes. Use a separate directory for each file format.
The same [disk directory](../../docs/integration/embedded.md#disk-resident-values)
can alternate between disk and tiered after close.

```dart
import 'dart:convert';
import 'package:nazo_state/nazo_state.dart';

Future<String?> saveDraft(String directoryOrName) async {
  final db = await NazoState.open(NazoOptions(
    mode: NazoMode.persistent,
    path: directoryOrName,
  ));
  try {
    final key = utf8.encode('draft');
    await db.set(key, utf8.encode('hello'), ttl: const Duration(hours: 1));
    final value = await db.get(key);
    return value == null ? null : utf8.decode(value);
  } finally {
    await db.close();
  }
}
```

The API returns futures on all platforms. **Native work runs synchronously on
the isolate that owns the handle.** Open and use write-heavy or persistent
databases off the UI isolate. For a bounded job use Flutter's `compute` with
the top-level function above, for example `await compute(saveDraft, path)`.
Keep a long-lived handle on its owning isolate for repeated operations. Avoid
opening a directory per frame. Explicitly await `close()` before reopening.

On native platforms, call `sweep()` periodically for idle expired keys. A disk
sweep can also reclaim old log records. Call `checkpoint()` for an explicit
compaction. `cacheBytes` limits encoded resident payload only. The key index,
active reads and OS file cache use additional memory. Web persistence requires
OPFS, Web Locks and shared-worker support when opened from a window. It inherits
the browser's quota and origin isolation. No mode silently falls back to memory.

## Operations

Keys, fields and payloads are `Uint8List`. A missing value returns `null`,
distinct from an empty value. The typed interface includes `get`, `set` with
optional millisecond TTL, `delete`, `xadd` and `xrange` on both backends.
Native also provides `increment`, `getMany` and atomic `setMany`.

Use `execute(method, arguments)` for additional native calls. Methods are
lowercase, arguments are raw bytes, and numeric arguments are decimal UTF-8.
Replies are bytes, text, signed integers, booleans, null or lists. Scores and
stream IDs retain their textual representation. Streams preserve field order
and duplicate names. Unsupported Web operations throw `UnsupportedError`.

```dart
final key = utf8.encode('profile');
await db.execute('hset', [key, utf8.encode('name'), utf8.encode('Ada')]);
final name = await db.execute('hget', [key, utf8.encode('name')]);
```

| Family | Methods |
|---|---|
| Values | get, set, delete, exists, type, mget, mset, setnx, getset, getdel, incr, decr, incrbyfloat, append, strlen, setrange, getrange |
| Expiry | ttl, pttl, expire, pexpire, persist |
| Hashes | hget, hset, hsetnx, hexists, hlen, hdel, hmget, hgetall |
| Lists and sets | lpush, rpush, llen, lpop, rpop, lindex, lrange, lrem, ltrim, lset, sadd, srem, scard, sismember, smismember, smembers |
| Sorted sets and geo | zadd, zrem, zcard, zscore, zrange, zrange_withscores, zpopmin, zpopmax, geoadd, geopos |
| Bits and arrays | getbit, setbit, bitcount, arset, arget, arcount, ardel |
| Streams | xadd, xrange, xlen, xdel, xtrim |
| Documents and time series | json.get, json.set, json.merge, json.del, ts.add, ts.get, ts.range, ts.del |
| Probabilistic | pfadd, pfcount, bf.add, bf.exists |
| Maintenance | sweep, flush, checkpoint, cachedBytes and purge for disk-backed handles |
| Optional vectors | vadd, vsim, vrem, vcard, vdim |

Web supports the stream methods, get, set, delete and persistent flush and
checkpoint. Browser TTLs and range counts must fit in unsigned 32 bits.
The [native mapping](native/src/commands.rs) specifies each argument list.
For example, `xadd` takes key, ID, then field/value pairs. `zadd` takes key,
then score/member pairs. The binding does not expose arbitrary RESP, Lua,
Search, Pub/Sub subscriptions or general callback transactions.

Enable the optional vector operations in a consuming application's pubspec.
The hook skips them for 32-bit Android. Use `vadd` with key, member and
coordinates, or `vsim` with key, result count and coordinates.

```yaml
hooks:
  user_defines:
    nazo_state:
      vector: true
```

## Verify

Run `dart pub get`, `dart analyze`, `dart test -p vm` and
`dart test -p chrome` in this directory. For a real browser test compile
[test/web_smoke.dart](test/web_smoke.dart) with `dart compile js` or
`dart compile wasm` and serve it alongside `nazo_state/` on localhost in a
fresh browser profile. The smoke test writes, checkpoints and reopens OPFS.
