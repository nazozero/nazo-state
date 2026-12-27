/// Embedded NazoState. Native calls run on the owning isolate.
library;

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'src/backend.dart';
import 'src/native.dart' if (dart.library.js_interop) 'src/web.dart';

export 'src/backend.dart' show NazoMode, NazoOptions;

part 'src/transaction.dart';
part 'src/search.dart';

final class NazoStreamEntry {
  const NazoStreamEntry(this.id, this.fields);
  final String id;

  /// Ordered alternating field names and values, preserving repeated names.
  final List<Uint8List> fields;
}

final class NazoState {
  NazoState._(this._backend);
  final Backend _backend;
  Future<void>? _closing;
  bool get _closed => _closing != null;

  static Future<NazoState> open([
    NazoOptions options = const NazoOptions(),
  ]) async {
    options.validate();
    return NazoState._(await openBackend(options));
  }

  /// Lowercase native operation with binary arguments. Numeric inputs use
  /// decimal UTF-8. On Web, only operations exported by the Wasm binding work.
  Future<Object?> execute(String method, List<Uint8List> args) {
    if (_closed) return Future.error(StateError('Database is closed'));
    if (method.startsWith('_') || method == 'open' || method == 'commit')
      return Future.error(UnsupportedError(method));
    return _backend.invoke(method, args);
  }

  Future<Uint8List?> get(Uint8List key) async =>
      await execute('get', [key]) as Uint8List?;

  Future<void> set(Uint8List key, Uint8List value, {Duration? ttl}) async {
    if (ttl != null && ttl.inMilliseconds <= 0) {
      throw ArgumentError.value(ttl, 'ttl', 'Must be at least one millisecond');
    }
    await execute('set', [
      key,
      value,
      if (ttl != null) _number(ttl.inMilliseconds),
    ]);
  }

  Future<bool> delete(Uint8List key) async =>
      await execute('delete', [key]) as bool;

  Future<int> increment(Uint8List key, [int delta = 1]) async =>
      await execute('incr', [key, _number(delta)]) as int;

  Future<List<Uint8List?>> getMany(List<Uint8List> keys) async =>
      (await execute('mget', keys) as List).cast<Uint8List?>();

  Future<void> setMany(List<(Uint8List, Uint8List)> pairs) async {
    await execute('mset', [
      for (final (k, v) in pairs) ...[k, v],
    ]);
  }

  Future<int> setHash(Uint8List key, Map<String, Uint8List> fields) async =>
      await execute('hset', [
            key,
            for (final field in fields.entries) ...[
              utf8.encode(field.key),
              field.value,
            ],
          ])
          as int;

  Future<Uint8List?> getField(Uint8List key, String field) async =>
      await execute('hget', [key, utf8.encode(field)]) as Uint8List?;

  Future<bool> setJson(
    Uint8List key,
    Object? value, {
    String path = r'$',
  }) async =>
      await execute('json.set', [
            key,
            utf8.encode(path),
            utf8.encode(jsonEncode(value)),
          ])
          as bool;

  Future<Object?> getJson(Uint8List key, {String? path}) async {
    final bytes =
        await execute('json.get', [key, if (path != null) utf8.encode(path)])
            as Uint8List?;
    return bytes == null ? null : jsonDecode(utf8.decode(bytes));
  }

  Future<String> xadd(
    Uint8List key,
    List<Uint8List> fields, {
    String id = '*',
  }) async {
    if (fields.isEmpty || fields.length.isOdd) {
      throw ArgumentError('Expected one or more field/value pairs');
    }
    return await execute('xadd', [key, utf8.encode(id), ...fields]) as String;
  }

  Future<List<NazoStreamEntry>> xrange(
    Uint8List key, {
    String min = '-',
    String max = '+',
    int? count,
  }) async {
    if (count != null && count <= 0) throw ArgumentError.value(count, 'count');
    final rows =
        await execute('xrange', [
              key,
              utf8.encode(min),
              utf8.encode(max),
              if (count != null) _number(count),
            ])
            as List;
    return [
      for (final row in rows.cast<List>())
        NazoStreamEntry(
          utf8.decode(row.first as Uint8List),
          row.sublist(1).cast<Uint8List>(),
        ),
    ];
  }

  /// The current string value followed by committed snapshots, or null when
  /// absent. Rapid changes can coalesce. Cancel the subscription when unused.
  Stream<Uint8List?> watch(Uint8List key) {
    if (_closed) throw StateError('Database is closed');
    return _backend.watch(Uint8List.fromList(key));
  }

  /// Invalidations for any data type, including hashes and JSON. The initial
  /// event lets the subscriber read a snapshot after registration.
  Stream<void> watchKey(Uint8List key) {
    if (_closed) throw StateError('Database is closed');
    return _backend.watchKey(Uint8List.fromList(key));
  }

  Stream<Uint8List> subscribe(String channel) {
    if (_closed) throw StateError('Database is closed');
    return _backend.subscribe(channel);
  }

  Future<int> publish(String channel, Uint8List data) {
    if (_closed) return Future.error(StateError('Database is closed'));
    return _backend.publish(channel, data);
  }

  /// Optimistic binary KV transaction. A conflict never retries the callback.
  /// Do not perform external side effects that assume the commit succeeded.
  Future<T> transaction<T>(
    FutureOr<T> Function(NazoTransaction tx) body,
  ) async {
    if (_closed) throw StateError('Database is closed');
    final tx = NazoTransaction._(this);
    try {
      final result = await body(tx);
      tx._finished = true;
      if (tx._changes.isNotEmpty && !await tx._commit()) {
        throw const NazoConflict();
      }
      return result;
    } finally {
      tx._finished = true;
    }
  }

  Future<void> flush() async {
    await execute('flush', const []);
  }

  Future<void> checkpoint() async {
    await execute('checkpoint', const []);
  }

  /// Run periodically on a disk/tiered owner outside UI work.
  Future<void> sweep() async {
    await execute('sweep', const []);
  }

  Future<void> close() => _closing ??= _backend.close();
}

Uint8List _number(int n) => utf8.encode(n.toString());
