/// Embedded NazoState. Native calls run on the owning isolate.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'src/backend.dart';
import 'src/native.dart' if (dart.library.js_interop) 'src/web.dart';

export 'src/backend.dart' show NazoMode, NazoOptions;

final class NazoStreamEntry {
  const NazoStreamEntry(this.id, this.fields);
  final String id;

  /// Ordered alternating field names and values, preserving repeated names.
  final List<Uint8List> fields;
}

final class NazoState {
  NazoState._(this._backend);
  final Backend _backend;
  bool _closed = false;

  static Future<NazoState> open([
    NazoOptions options = const NazoOptions(),
  ]) async {
    options.validate();
    return NazoState._(await openBackend(options));
  }

  /// Lowercase native operation with binary arguments. Numeric inputs use
  /// decimal UTF-8. On Web, only operations exported by the Wasm binding work.
  Future<Object?> execute(String method, List<Uint8List> args) async {
    if (_closed) throw StateError('Database is closed');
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

  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    await _backend.close();
  }
}

Uint8List _number(int n) => utf8.encode(n.toString());
