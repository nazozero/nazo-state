# NazoState for Flutter and Dart

Use a local database from Flutter on Android, iOS, macOS, Windows, Linux and
Web. Native builds link the Rust core with Dart FFI. Browser builds load the
[NazoState Wasm package](../../crates/nazo-state/examples/browser/npm/README.md).
The plugin opens no port and has no dependency on the server crate.

## Install

Extract `nazo-state-flutter.tar.gz` from a release or the `release-flutter`
CI artifact next to your app. Keep the extracted workspace intact. The
archive includes the matching browser runtime and the sources used by the
native build hook. Add this dependency to the app's `pubspec.yaml`.

```yaml
dependencies:
  nazo_state:
    path: ../nazo-state/packages/nazo_state
```

### Flutter Web

With the archive, run `flutter pub get` and then `flutter run -d chrome`
or `flutter build web`. Flutter bundles the JS modules, workers, wasm32 and
wasm64 as Web-only package assets. No Rust toolchain or copying into the
app's `web/` directory is needed for this build.

For a Git checkout, run [`bash tools/build-browser.sh`](../../tools/build-browser.sh)
from the repository root before the first Web build and after changing the
browser runtime. Use `--search` for a search-enabled build. The script stages
the assets in `packages/nazo_state/runtime/` automatically.

Serve over HTTPS or localhost with `application/wasm` for Wasm files.
The default loader resolves assets against the document base URI.
For custom hosting or plain Dart Web, set `NazoOptions.webModule` to the
same-origin module URL. Keep the workers and Wasm directories beside it.

### Native

Use Dart 3.10 or newer with native asset hooks, rustup and the normal
toolchain for your target. Android needs the NDK and Apple builds need
Xcode. The native crate pins Rust 1.100.0.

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
import 'package:nazo_state/nazo_state.dart';

Future<String?> saveDraft(String directoryOrName) async {
  final db = await NazoState.open(NazoOptions(
    mode: NazoMode.persistent,
    path: directoryOrName,
  ));
  try {
    await db.set('draft', 'hello', ttl: const Duration(hours: 1));
    return await db.get<String>('draft');
  } finally {
    await db.close();
  }
}
```

Flutter opens file-backed native stores in a long-lived background isolate.
The owner runs blocking operations in request order. Native memory and plain
Dart default to direct calls. Set `background: true` for large in-memory
queries or `false` inside your own worker. Reads and writes cross the isolate
boundary once per call, so use `getMany` and `setMany` for batches. Named Web
stores run in a worker. Browser memory runs in the current JS context.
Always await `close()` to release listeners, the owner and directory handles.

On native platforms, call `sweep()` periodically for idle expired keys. A disk
sweep can also reclaim old log records. Call `checkpoint()` for an explicit
compaction. Both operations may occupy the database owner during a rewrite.
`cacheBytes` limits cached payload only. On native disk and tiered handles,
`await db.execute('residentBytes', [])` estimates the resident index, keys,
cache metadata and cached payload. Allow extra memory for active reads,
temporary buffers, allocator overhead and the OS file cache. Web persistence requires
OPFS, Web Locks and shared-worker support when opened from a window. It inherits
the browser's quota and origin isolation. No mode silently falls back to memory.

## Operations

Use a String or Uint8List key. A text key addresses exactly the same record as
its UTF-8 bytes. Use a type argument or let Dart infer the type from a typed
assignment. A missing key returns null. To remove a value use `delete`.

```dart
await db.set('name', 'Ada');
String? name = await db.get('name');
await db.set('views', 41);
await db.increment('views');
final views = await db.get<int>('views'); // 42
await db.setMany([('enabled', true), ('visible', false)]);
final flags = await db.getMany<bool>(['visible', 'missing']); // [false, null]
await db.set('tags', ['dart', 'rust']);
final tags = await db.get<List<String>>('tags');
```

The caller selects the interpretation of the bytes. A read without a type
argument or type context has static type `Object?` and returns raw bytes.
Use `get<Uint8List>` explicitly when passing the result to a function
expecting `List<int>`, which selects a JSON integer list. Use a non-nullable
type argument. For instance,
`get<User>` returns a nullable result of type `User?`.
There are no per-value Dart type IDs or schema records. A mismatched read may
fail decoding or reinterpret the same bytes, for example `get<String>('views')`
returns `'42'`.

| Value | KV representation |
|---|---|
| Uint8List | Unmodified bytes |
| String | UTF-8 |
| int, double, num | Numeric text. Integer keys can also use `increment` |
| bool | One byte, 0 or 1 |
| DateTime | ISO 8601 text |
| List, Map with String keys, model | UTF-8 JSON, including nested JSON data |

For typed collections, read lists or String-keyed maps of String, int, double,
num or bool, lists of registered models, or JSON shapes such as
`Map<String, dynamic>`. JavaScript scalar int reads and writes require the safe
integer range. For larger identifiers use strings, including inside JSON.
Native reads return independent byte snapshots. Large values may use
external memory managed by Dart. A returned value remains valid after
overwriting its key or closing the database.

Conversions run on the calling isolate. Pass already encoded bytes or run heavy
object conversions in an application worker for large documents.

### Dart models

For an existing class with JSON methods, register its adapter once at open.

```dart
final db = await NazoState.open(NazoOptions(adapters: [
  NazoAdapter<User>(toJson: (user) => user.toJson(), fromJson: User.fromJson),
]));
```

If your model already has a binary codec, add
`binary: (encode: (user) => user.toBytes(), decode: User.fromBytes)` to the
adapter. Both callbacks use `Uint8List`. The encoder result is snapshotted, so
it can be a view into reusable scratch space. Treat decoder input as read-only.
The same adapter handles individual values in batches, transactions, hash
fields, Watch and Pub/Sub. Lists, nested objects and explicit JSON documents
still use the JSON callbacks. Raw reads return the stored bytes without a
format tag. Use the same codec when reopening the database.

Alternatively, put annotated data classes in `lib/models.dart`.

```dart
import 'package:nazo_state/nazo_state.dart';

@NazoModel()
class User {
  const User(this.name, this.age);
  final String name;
  final int age;
}
```

Add the optional development package (Dart 3.13+) to the app's pubspec.

```yaml
dev_dependencies:
  nazo_state_generator:
    path: ../nazo-state/packages/nazo_state_generator
```

Run `dart pub get`, then `dart run nazo_state_generator`
after model changes. Import `models.dart` and `models.nazo.dart` in your app.
The generator maps public fields to matching constructor parameters, including
nullable values, annotated nested models, lists, String-keyed maps, DateTime
and Uint8List. Use a manual adapter for other representations.

```dart
final db = await Nazo.open();
await db.set('user:1', const User('Ada', 27));
final user = await db.get<User>('user:1');
final name = (await db.get<UserView>('user:1'))?.name;
await db.set('team', [user!]);
final team = await db.get<List<User>>('team');
```

The generated `Nazo.open()` automatically associates models declared or exported
by `lib/models.dart` and annotated field types. It accepts the usual
`NazoOptions`. Standalone model values use a positional binary layout.
Keep the same constructor parameter order and types when reopening. Top-level
lists and explicit JSON documents use JSON. See the
[generator guide](../nazo_state_generator/README.md) for schema changes and
multiple libraries.

A generated `UserView` retains the full binary value and decodes each accessed
field once. Choose `User` for complete validation or when reading most fields.
Native `setMany` writes generated models directly into one MSET frame. A
background database receives a single frame reference. Model getters and
encoding still run on the calling isolate.

Ordinary `set` stores a KV value usable with transactions and `watch`. To index
the model as a native JSON document, use `setJson('user:1', user)` and
`getJson<User>('user:1')` with `watchKey`. Enable the Search build on Web for
native JSON. Typed KV works with the lightweight browser build too.

### Callback transactions

```dart
const draft = 'draft';
final saved = await db.transaction((tx) async {
  final text = await tx.get<String>(draft);
  if (text == null) return false;
  tx.set('published', text);
  tx.delete(draft);
  return true;
});
```

Transactions use the same codecs as `get` and `set`. Reads see staged changes.
The first read of each key is cached. At commit the engine atomically checks
the bytes or absence of every key read and applies the last edit per key.
A changed value raises `NazoConflict`. An edit without a prior read is
unconditional. A value restored to the original bytes or a TTL-only change
does not conflict. A positive `ttl` on `tx.set` starts at commit and must fit
in 32-bit milliseconds. Throwing aborts the callback's edits. No lock spans
an `await`, and the callback runs once. Keep external side effects after
the transaction completes. Calls on `db` inside the callback run independently.

### Watch and Pub/Sub

```dart
final changes = db.watch<User>('user:1').listen((u) => print(u?.name));
final messages = db.subscribe<User>('saved').listen((u) => print(u.name));
const user = User('Ada', 28);
await db.set('user:1', user);
await db.publish('saved', user);
await changes.cancel();
await messages.cancel();
```

`watch<T>` emits a decoded KV snapshot on registration and on changes, with
`null` for absence, deletion or expiry. For hashes, JSON or large values use
`watchKey` for initial and subsequent invalidations without fetching a value.
Refresh the view on each event. Fast updates can coalesce. Watch streams
are single-subscription.
Channel messages are ordered. A slow subscriber can receive an error and
disconnect. Use durable streams for replay.
The scope is the open database handle on native and in browser memory. Named
OPFS handles for the same database also share notifications across tabs.

### Controller lifetime and fan-out

Open each database once in the controller's isolate. With generated models:

```dart
final mainDb = await Nazo.open();
final chatDb = await Nazo.open(name: 'chat');

class UserController with NazoScope {
  User? currentUser;

  void init() {
    nazo.watch<User>('me', (user) => currentUser = user);
    nazo('chat').subscribe<User>('saved', (user) => print(user.name));
  }

  Future<void> save(User user) => nazo.set('me', user);
  Future<void> notify(User user) async {
    await nazo('chat').publish('saved', user);
  }
}
```

Without a generator use `NazoState.openScoped()` and
`NazoState.openScoped(name: 'chat', options: ...)`. Plain `NazoState.open()`
creates an independent handle outside the registry. The empty name selects
the default. Named stores work without a default. Use a distinct directory
or OPFS name for each durable store. The registry rejects duplicate names
and identical path strings, including during open and close. It does not
resolve filesystem aliases. Await each handle's `close()` at app shutdown.
A controller pins each handle on first use. After closing and reopening a
name, create a new controller to access its replacement.

The mixin adds only `nazo`. Use `nazo.db` or `nazo('chat').db` for the complete
handle API, including batches and search. Pass callbacks to `watch`,
`subscribe` or `subscribeIndependent` to let the controller own the subscription.
With a callback the stream is already listened to. Without one, use
`nazo.listen(nazo.watch<User>('me').distinct(), onUser)` for managed
transformations. A direct `.listen()` is yours to cancel.

Call `await controller.nazo.dispose()` when the owner stops. This stops
delivery immediately and awaits cancellation across all its databases.
Disposing a named view disposes the same scope. Other owners and databases
stay open. For composition, keep a `final nazo = NazoContext();` field
instead of mixing in `NazoScope` (previously `final scope = NazoScope();`).
Already running asynchronous callbacks finish independently. Unreachable
scopes can be collected even when the listener is an owner method. Finalizers
are best effort and have no deadline. A controller held by a cache or router
stays live. A custom stream or zone that captures the owner can retain it too.

By default, `subscribe<T>` joins a broadcast group on first listen. Within
one database handle, listeners for the same channel and type receive the
same decoded instance. Treat it as immutable, including byte arrays. A
listener joins at Dart delivery time and can see an in-flight message.
There is no replay. The last cancellation releases the backend subscription.
`publish` counts backend deliveries, so a group counts once. Publishing does
not affect a watched key.

```dart
nazo.subscribe<User>('users', updateProfile);
nazo.subscribe<User>('users', updateBadge);
nazo.subscribeIndependent<User>('users', editPrivateCopy);
```

The two shared callbacks above count once and the independent one counts
separately. Use `subscribeIndependent<T>` for a separate inbox, decoder,
or native pause backpressure. Its stream is single-subscription. The former
`subscribeShared` is now `subscribe` on both the handle and the controller.

A paused shared listener has a 1 MiB backlog budget, charged by encoded
length plus 64 bytes per event, including errors. This limits queued input,
not the heap size of decoded objects. On overflow it leaves the group.
When resumed it receives already buffered events, a `StateError`, then done.
Other listeners continue. The backend's own inbox limit still applies to
the group. Slow synchronous callbacks can block the entire Dart isolate.

### Stream retention

An idle listener stays subscribed. Records written with `xadd` belong to
the key and survive the last reader leaving. Use `xtrim` to limit history,
`xdel` for selected IDs or `delete` for the entire key. On the server,
acknowledging a consumer group delivery with `XACK` clears its pending
status and leaves the record available for other readers.

### Search

Run `tools/build-browser.sh --search` to include JSON and Search on Web.
The default browser module omits both to keep the Wasm download small.
To include Search in a native build, add the
following to the consuming application's `pubspec.yaml` and run `dart pub get`.

```yaml
hooks:
  user_defines:
    nazo_state:
      search: true
```

```dart
await db.createIndex('books', prefix: 'book:', fields: {
  'title': NazoField.text,
  'price': NazoField.numeric,
});
await db.setHash('book:1', {
  'title': 'Rust guide',
  'price': 18,
});
final page = await db.search('books', 'rust @price:[0 20]', limit: 5);
for (final hit in page.hits) {
  print((hit.key, hit.score));
}
```

Use `on: NazoDocument.json` with paths such as `r'$.title'` and an alias
map such as `{r'$.title': 'title'}`. Fields support text, numeric, tag and
geo. A search returns the total count and a page of binary keys and scores.
Use `listIndexes()` after reopening and `dropIndex(name)` to remove an index
while keeping the documents. Catalogs and projections persist alongside
the data. The in-memory query index consumes memory outside `cacheBytes`.
Reopen an indexed disk directory with Search enabled. The standalone disk
TCP entry point rejects such a directory.

### Additional commands

Use `execute(method, arguments)` for additional native calls. Methods are
lowercase, arguments are raw bytes, and numeric arguments are decimal UTF-8.
Replies are bytes, text, signed integers, booleans, null or lists. Scores and
stream IDs retain their textual representation. Streams preserve field order
and duplicate names. Unsupported Web operations throw `UnsupportedError`.

```dart
// With import 'dart:convert'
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
| Streams | xadd, xrange, xlen, xdel, xtrim, xread, xgroup_create, xgroup_destroy, xreadgroup, xpending_count, xack, xautoclaim |
| Documents and time series | json.get, json.set, json.merge, json.del, ts.add, ts.get, ts.range, ts.del |
| Probabilistic | pfadd, pfcount, bf.add, bf.exists |
| Maintenance | sweep, flush, checkpoint, cachedBytes, residentBytes and purge for disk-backed handles |
| Search | ft.create, ft.list, ft.search, ft.drop |
| Optional vectors | vadd, vsim, vrem, vcard, vdim |

Native and Web share the [binary command implementation](../../crates/nazo-state/bindings/commands.rs).
Web requires the Search build for JSON documents and indexes. The bindings
support text, numeric, tag and geo fields. Standalone vector commands require
a 64-bit native build with the vector feature enabled. `sweep` requires a native
build. `cachedBytes`, `residentBytes` and `purge` require
native disk or tiered storage. Flush and checkpoint require persistence.
Web TTLs passed to set and stream range counts must fit in unsigned 32 bits.
Web counters use exact JS integers. The binding excludes arbitrary RESP,
Lua and server facilities.

Stream arguments after the method name use the following order. Flags are
decimal 0 or 1. A record contains the ID followed by alternating fields and
values as bytes. A missing pending record contains the ID and null.

- `xread count key... id...` returns key and record-list pairs.
- `xgroup_create key group start mkstream` and `xgroup_destroy key group`.
- `xreadgroup key group consumer after count noAck` returns records.
- `xpending_count key group` and `xack key group id...` return counts.
- `xautoclaim key group consumer minIdleMs start count` returns the next ID,
  claimed records and deleted IDs.

Enable the optional vector operations in a consuming application's pubspec.
Add `vector: true` next to `search: true` to enable both. The hook skips vectors for 32-bit Android. Use `vadd` with key, member and
coordinates, or `vsim` with key, result count and coordinates.

```yaml
hooks:
  user_defines:
    nazo_state:
      vector: true
```

## Regenerate the native bindings

The Rust exports in [native/src/lib.rs](native/src/lib.rs) define the ABI.
After changing them, install libclang with the C headers and run the following
in this directory.

```sh
cargo install --locked --version 0.29.2 cbindgen
dart pub get
dart run tool/ffigen.dart
```

The generator writes its temporary C header under `.dart_tool/`. Commit the
generated [Dart declarations](lib/src/bindings.g.dart) with the Rust change.
Apps use these declarations directly through Native Assets. They do not run
either generator. Web uses the browser module.

## Verify

Run `dart pub get`, `dart analyze`, `dart test -p vm` and
`dart test -p chrome` in this directory. With the Search hook enabled also run
`dart test -p vm test/search_smoke.dart`. For a real browser test compile
[test/web_smoke.dart](test/web_smoke.dart) with `dart compile js` or
`dart compile wasm` and serve it alongside `nazo_state/` on localhost in a
fresh browser profile. When testing the Search build, pass
`-DNAZO_SEARCH=true` to the Dart compiler. The smoke test writes, checkpoints
and reopens OPFS.
