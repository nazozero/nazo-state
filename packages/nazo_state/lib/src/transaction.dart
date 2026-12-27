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

  _Edit _edit(Uint8List key) {
    if (_finished) throw StateError('Transaction is closed');
    return _changes.putIfAbsent(String.fromCharCodes(key), () => _Edit(key));
  }

  Future<Uint8List?> get(Uint8List key) async {
    final edit = _edit(key);
    final value = edit.written
        ? edit.value
        : await (edit.read ??= _db.get(edit.key));
    return value == null ? null : Uint8List.fromList(value);
  }

  void set(Uint8List key, Uint8List value, {Duration? ttl}) {
    final ms = ttl?.inMilliseconds;
    if (ms != null) RangeError.checkValueInInterval(ms, 1, 0xffffffff, 'ttl');
    _edit(key)
      ..written = true
      ..value = Uint8List.fromList(value)
      ..ttl = ms;
  }

  void delete(Uint8List key) {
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
