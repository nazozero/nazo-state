@TestOn('browser')
library;

import 'dart:typed_data';

import 'package:nazo_state/model_codec.dart';
import 'package:nazo_state/nazo_state.dart';
import 'package:test/test.dart';

// Exercise the actual dynamic import and both JS calling conventions without
// requiring Wasm artifacts, OPFS permissions or a worker in this unit test.
final _module = Uri.dataFromString(
  r'''
export const supportsSearch = true;
export async function open(name, options) {
  const shared = typeof name === "string";
  if (!shared) options = name;
  if (options.encoding !== "bytes" ||
      (shared ? name !== options.durability : "durability" in options)) {
    throw Error("wrong options");
  }
  let value, fields, id;
  const store = {
    command(method, args) {
      if (method === 'ft.search' && args.length === 4) return [1,[new Uint8Array([255,0]),'1.25']];
      if (method === 'ft.list') return [new Uint8Array([239,187,191,120]), new Uint8Array([120])];
      if (method === 'incr') return 42;
      throw Error('unexpected method');
    },
    get(key) {
      if (!(key instanceof Uint8Array) || key.join() !== "255,0") throw Error("key");
      return value;
    },
    set(key, input, ttl) {
      if (!(input instanceof Uint8Array) || ttl !== 5000) throw Error("value/ttl");
      value = input.slice();
    },
    delete(key) {
      const existed = value !== undefined;
      value = undefined;
      return existed;
    },
    xadd(key, pairs, entry) {
      if (!(key instanceof Uint8Array) || !Array.isArray(pairs)) throw Error("stream");
      fields = pairs;
      return id = entry;
    },
    xrange(key, min, max, count) {
      if (min !== id || max !== "+" || count !== 1) throw Error("range");
      return [[id, fields]];
    },
    close() {}
  };
  if (!shared) return store;
  store.flush = () => {};
  store.checkpoint = () => {};
  return Object.fromEntries(Object.entries(store).map(([name, fn]) =>
    [name, async (...args) => fn(...args)]));
}
''',
  mimeType: 'text/javascript',
  base64: true,
).toString();

final class _Color {
  const _Color(this.alpha);
  final int alpha;
}

class _Owner with NazoScope {}

void main() {
  test('browser scoped databases isolate the same key', () async {
    final options = NazoOptions(webModule: _module);
    final a = await NazoState.openScoped(options: options);
    addTearDown(a.close);
    final b = await NazoState.openScoped(name: 'b', options: options);
    addTearDown(b.close);
    final owner = _Owner();
    final key = Uint8List.fromList([255, 0]);
    const ttl = Duration(seconds: 5);
    await owner.nazo.set(key, 1, ttl: ttl);
    await owner.nazo('b').set(key, 2, ttl: ttl);
    expect(await owner.nazo.get<int>(key), 1);
    expect(await owner.nazo('b').get<int>(key), 2);
    await owner.nazo.dispose();
  });

  test(
    'generated field format preserves JS integer limits and negative zero',
    () {
      final bytes = ModelWriter.encode(-9007199254740991, (w, low) {
        w.integer(low);
        w.integer(-low);
        w.number(-0.0);
      });
      final reader = ModelReader(bytes);
      expect(reader.integer(), -9007199254740991);
      expect(reader.integer(), 9007199254740991);
      expect(reader.finish(reader.number()).isNegative, isTrue);
    },
  );

  test('binary model callbacks survive the browser byte boundary', () async {
    final adapter = NazoAdapter<_Color>(
      toJson: (c) => {'alpha': c.alpha},
      fromJson: (m) => _Color(m['alpha'] as int),
      binary: (
        encode: (c) => Uint8List.fromList([c.alpha]),
        decode: (b) => _Color(b.single),
      ),
    );
    final db = await NazoState.open(
      NazoOptions(webModule: _module, adapters: [adapter]),
    );
    addTearDown(db.close);
    final key = Uint8List.fromList([255, 0]);
    await db.set(key, const _Color(255), ttl: const Duration(seconds: 5));
    expect(await db.get(key), [255]);
    expect((await db.get<_Color>(key))?.alpha, 255);
  });

  for (final (mode, path) in [
    (NazoMode.memory, null),
    (NazoMode.persistent, 'sync'),
    (NazoMode.persistent, 'write'),
  ]) {
    test(
      'web ${path ?? mode.name} keeps binary keys, stream IDs and duplicate fields',
      () async {
        final persistent = mode == NazoMode.persistent;
        final db = await NazoState.open(
          NazoOptions(
            mode: mode,
            path: path,
            sync: path != 'write',
            webModule: _module,
          ),
        );
        addTearDown(db.close);

        final key = Uint8List.fromList([255, 0]);
        final data = Uint8List.fromList([0, 1, 255]);
        expect(await db.increment(key), 42);
        expect(await db.listIndexes(), ['\ufeffx', 'x']);
        final result = await db.search('x', '*');
        expect(result.total, 1);
        expect(result.hits.single.key, key);
        expect(result.hits.single.score, 1.25);
        expect(await db.get(key), isNull);
        await db.set(key, data, ttl: const Duration(seconds: 5));
        expect(await db.get(key), data);
        await expectLater(
          db.execute('delete', [key, key]),
          throwsArgumentError,
        );
        await expectLater(
          db.set(key, data, ttl: const Duration(milliseconds: 4294967296)),
          throwsRangeError,
        );
        expect(await db.get(key), data);
        expect(await db.delete(key), isTrue);
        expect(await db.delete(key), isFalse);

        const id = '9007199254740993-1';
        final fields = [key, data, key, Uint8List(0)];
        expect(await db.xadd(key, fields, id: id), id);
        final row = (await db.xrange(key, min: id, count: 1)).single;
        expect(row.id, id);
        expect(row.fields, fields);

        if (persistent) {
          await db.flush();
          await db.checkpoint();
        } else {
          await expectLater(db.flush, throwsUnsupportedError);
          await expectLater(db.checkpoint, throwsUnsupportedError);
        }
      },
    );
  }

  test('streams created before close cannot register after close', () async {
    final db = await NazoState.open(NazoOptions(webModule: _module));
    final pending = db.watchKey(Uint8List(0));
    await db.close();
    await expectLater(pending, emitsError(isStateError));
  });

  test(
    'browser rejects native storage modes before loading any module',
    () async {
      for (final mode in [NazoMode.disk, NazoMode.tiered]) {
        await expectLater(
          () => NazoState.open(
            NazoOptions(
              mode: mode,
              path: 'test',
              cacheBytes: mode == NazoMode.tiered ? 4096 : 0,
            ),
          ),
          throwsUnsupportedError,
        );
      }
    },
  );
}
