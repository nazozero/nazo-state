part of '../nazo_state.dart';

final class NazoConflict implements Exception {
  const NazoConflict();
  @override
  String toString() => 'A value read by the transaction has changed';
}

final class _Edit {
  _Edit(Uint8List key) : key = Uint8List.fromList(key);
  final Uint8List key;
  Future<Uint8List?>? read;
  bool written = false;
  Uint8List? value;
  int? ttl;
}

/// Reads are repeatable per key and see staged edits. A successful commit
/// validates all values read, including absent keys, in one storage operation.
final class NazoTransaction {
  NazoTransaction._(this._db);
  final NazoState _db;
  final _changes = <String, _Edit>{};
  bool _finished = false;

  _Edit _edit(Object key) {
    if (_finished) throw StateError('Transaction is closed');
    final bytes = keyBytes(key);
    return _changes.putIfAbsent(
      String.fromCharCodes(bytes),
      () => _Edit(bytes),
    );
  }

  Future<T?> get<T extends Object>(Object key) async {
    final edit = _edit(key);
    final value = edit.written
        ? edit.value
        : await (edit.read ??= _db.get<Uint8List>(edit.key));
    if (value == null) return null;
    if (rawBytes<T>()) return Uint8List.fromList(value) as T;
    // A decoder may expose its input as FormatException.source. Keep both
    // the expected bytes and staged edits immutable through that reference.
    return _db._values.decode<T>(value.asUnmodifiableView());
  }

  void set<T extends Object>(Object key, T value, {Duration? ttl}) {
    final ms = ttl?.inMilliseconds;
    if (ms != null) RangeError.checkValueInInterval(ms, 1, 0xffffffff, 'ttl');
    final bytes = value is Uint8List
        ? Uint8List.fromList(value)
        : _db._values.encode(value);
    _edit(key)
      ..written = true
      ..value = bytes
      ..ttl = ms;
  }

  void delete(Object key) {
    _edit(key)
      ..written = true
      ..value = null
      ..ttl = null;
  }

  Future<bool> _commit() async {
    final empty = Uint8List(0);
    final args = <Uint8List>[];
    for (final edit in _changes.values) {
      final expected = edit.read == null ? null : await edit.read;
      final flags = Uint8List(edit.ttl == null ? 1 : 5);
      flags[0] =
          (edit.read == null
              ? 0
              : expected == null
              ? 1
              : 2) |
          (!edit.written
              ? 0
              : edit.value == null
              ? 8
              : 4);
      if (edit.ttl case final ms?) {
        ByteData.sublistView(flags).setUint32(1, ms, Endian.little);
      }
      args.addAll([edit.key, flags, expected ?? empty, edit.value ?? empty]);
    }
    if (_db._closed) throw StateError('Database is closed');
    return await _db._backend.invoke('commit', args) as bool;
  }
}
