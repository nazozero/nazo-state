/// Embedded NazoState. Native calls run on the owning isolate.
library;

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'src/adapter.dart';
import 'src/backend.dart';
import 'src/native.dart' if (dart.library.js_interop) 'src/web.dart';

export 'src/adapter.dart' show NazoModel, NazoAdapter;
export 'src/backend.dart' show NazoMode, NazoOptions;

part 'src/transaction.dart';
part 'src/search.dart';
part 'src/shared.dart';
part 'src/scope.dart';

final class NazoStreamEntry {
  const NazoStreamEntry(this.id, this.fields);
  final String id;

  /// Ordered alternating field names and values, preserving repeated names.
  final List<Uint8List> fields;
}

final class NazoState {
  NazoState._(this._backend, this._values);
  final ValueCodec _values;
  final Backend _backend;
  Future<void>? _closing;
  bool get _closed => _closing != null;

  static Future<NazoState> open([
    NazoOptions options = const NazoOptions(),
    List<NazoAdapter> models = const [],
  ]) async {
    options.validate();
    final values = ValueCodec(
      models.isEmpty ? options.adapters : [...models, ...options.adapters],
    );
    return NazoState._(await openBackend(options), values);
  }

  static final _databases = <String, ({String? path, NazoState? db})>{};
  String? _name;

  /// Register a database for controllers in this isolate. The empty name
  /// denotes the default. Independent [open] handles are never registered.
  static Future<NazoState> openScoped({
    String name = '',
    NazoOptions options = const NazoOptions(),
    List<NazoAdapter> models = const [],
  }) async {
    if (_databases.containsKey(name)) {
      throw StateError('Database "$name" is already registered');
    }
    final path = options.path;
    if (path != null && _databases.values.any((entry) => entry.path == path)) {
      throw StateError('Database path "$path" is already registered');
    }
    // Reserve both identifiers across asynchronous open.
    _databases[name] = (path: path, db: null);
    try {
      final db = await open(options, models);
      db._name = name;
      _databases[name] = (path: path, db: db);
      return db;
    } catch (_) {
      _databases.remove(name);
      rethrow;
    }
  }

  /// Lowercase native operation with binary arguments. Numeric inputs use
  /// decimal UTF-8. On Web, only operations exported by the Wasm binding work.
  Future<Object?> execute(String method, List<Uint8List> args) {
    if (method.startsWith('_') || method == 'open' || method == 'commit') {
      return Future.error(UnsupportedError(method));
    }
    return Future.sync(() => _invoke(method, args));
  }

  FutureOr<Object?> _invoke(String method, List<Uint8List> args) {
    if (_closed) throw StateError('Database is closed');
    return _backend.invoke(method, args);
  }

  /// Pass a type argument or use a typed assignment. Unconstrained reads
  /// return raw bytes. Missing keys return null for every type.
  Future<T?> get<T extends Object>(Object key) async {
    final reply = _invoke('get', [keyBytes(key)]);
    final bytes = (reply is Future ? await reply : reply) as Uint8List?;
    return bytes == null ? null : _values.decode<T>(bytes);
  }

  Future<void> set<T extends Object>(
    Object key,
    T value, {
    Duration? ttl,
  }) async {
    if (ttl != null && ttl.inMilliseconds <= 0) {
      throw ArgumentError.value(ttl, 'ttl', 'Must be at least one millisecond');
    }
    final reply = _invoke('set', [
      keyBytes(key),
      _values.encode(value, borrow: ttl == null && borrowsInput(_backend)),
      if (ttl != null) _number(ttl.inMilliseconds),
    ]);
    if (reply is Future) await reply;
  }

  Future<bool> delete(Object key) async =>
      await execute('delete', [keyBytes(key)]) as bool;

  Future<int> increment(Object key, [int delta = 1]) async =>
      await execute('incr', [keyBytes(key), _number(delta)]) as int;

  Future<List<T?>> getMany<T extends Object>(List<Object> keys) async {
    final args = keys is List<Uint8List>
        ? keys
        : List<Uint8List>.generate(
            keys.length,
            (i) => keyBytes(keys[i]),
            growable: false,
          );
    final reply = _invoke('mget', args);
    final values = (reply is Future ? await reply : reply) as List;
    if (rawBytes<T>()) return values.cast<T?>();
    return [
      for (final v in values)
        v == null ? null : _values.decode<T>(v as Uint8List),
    ];
  }

  Future<void> setMany<T extends Object>(List<(Object, T)> pairs) async {
    // Pack worker input once instead of cloning every key and value across
    // isolates. Direct calls can already borrow ordinary byte arguments.
    if (_backend is BatchBackend &&
        (!borrowsInput(_backend) ||
            (_values.hasModels && pairs is! List<(Object, Uint8List)>))) {
      if (_closed) throw StateError('Database is closed');
      return (_backend as BatchBackend).writeBatch(pairs, _values);
    }
    final args = List<Uint8List>.filled(pairs.length * 2, Uint8List(0));
    var index = 0;
    for (final (key, value) in pairs) {
      args[index++] = keyBytes(key);
      args[index++] = _values.encode(value);
    }
    final reply = _invoke('mset', args);
    if (reply is Future) await reply;
  }

  Future<int> setHash(Object key, Map<String, Object> fields) async =>
      await execute('hset', [
            keyBytes(key),
            for (final field in fields.entries) ...[
              utf8.encode(field.key),
              _values.encode(field.value),
            ],
          ])
          as int;

  Future<T?> getField<T extends Object>(Object key, String field) async {
    final value =
        await execute('hget', [keyBytes(key), utf8.encode(field)])
            as Uint8List?;
    return value == null ? null : _values.decode<T>(value);
  }

  Future<bool> setJson(Object key, Object? value, {String path = r'$'}) async =>
      await execute('json.set', [
            keyBytes(key),
            utf8.encode(path),
            _values.encodeJson(value),
          ])
          as bool;

  Future<T?> getJson<T extends Object>(Object key, {String? path}) async {
    final bytes =
        await execute('json.get', [
              keyBytes(key),
              if (path != null) utf8.encode(path),
            ])
            as Uint8List?;
    if (bytes == null) return null;
    final json = jsonBytes.convert(bytes);
    return json == null ? null : _values.fromJson<T>(json);
  }

  Future<String> xadd(
    Object key,
    List<Uint8List> fields, {
    String id = '*',
  }) async {
    if (fields.isEmpty || fields.length.isOdd) {
      throw ArgumentError('Expected one or more field/value pairs');
    }
    return await execute('xadd', [keyBytes(key), utf8.encode(id), ...fields])
        as String;
  }

  Future<List<NazoStreamEntry>> xrange(
    Object key, {
    String min = '-',
    String max = '+',
    int? count,
  }) async {
    if (count != null && count <= 0) throw ArgumentError.value(count, 'count');
    final rows =
        await execute('xrange', [
              keyBytes(key),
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

  /// Emit the current snapshot first. Deletion and expiry emit null.
  /// Rapid changes can coalesce. Cancel the subscription when unused.
  Stream<T?> watch<T extends Object>(Object key) {
    if (_closed) throw StateError('Database is closed');
    final stream = _backend.watch(_snapshotKey(key));
    if (rawBytes<T>()) return stream as Stream<T?>;
    return stream.map((v) => v == null ? null : _values.decode<T>(v));
  }

  /// Invalidations for any data type, including hashes and JSON. The initial
  /// event lets the subscriber read a snapshot after registration.
  Stream<void> watchKey(Object key) {
    if (_closed) throw StateError('Database is closed');
    return _backend.watchKey(_snapshotKey(key));
  }

  late final _shared = <(String, Type), _Channel<Object>>{};

  /// Share one subscription and decoded value per handle, channel and type.
  /// Treat messages (including byte arrays) as immutable.
  Stream<T> subscribe<T extends Object>(String channel) {
    if (_closed) throw StateError('Database is closed');
    return _Shared<T>(this, channel);
  }

  /// A separate inbox and decoder for each subscription.
  Stream<T> subscribeIndependent<T extends Object>(String channel) {
    if (_closed) throw StateError('Database is closed');
    final stream = _backend.subscribe(channel);
    if (rawBytes<T>()) return stream as Stream<T>;
    return stream.map(_values.decode<T>);
  }

  /// Returns the number of backend subscriptions, counting a shared group once.
  Future<int> publish<T extends Object>(String channel, T data) async {
    // A model adapter can close this handle while encoding the message.
    final bytes = _values.encode(data, borrow: borrowsInput(_backend));
    if (_closed) throw StateError('Database is closed');
    return _backend.publish(channel, bytes);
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

  Future<void> close() => _closing ??= _name == null
      ? _backend.close()
      : _backend.close().whenComplete(() {
          _databases.remove(_name);
        });
}

Uint8List _snapshotKey(Object key) =>
    key is Uint8List ? Uint8List.fromList(key) : keyBytes(key);

Uint8List _number(int n) => utf8.encode(n.toString());
