part of '../nazo_state.dart';

// Resolve on listen so a saved stream can rejoin after the last cancellation.
final class _Shared<T extends Object> extends Stream<T> {
  _Shared(this.db, this.channel);
  final NazoState db;
  final String channel;

  @override
  bool get isBroadcast => true;

  @override
  StreamSubscription<T> listen(
    void Function(T)? onData, {
    Function? onError,
    void Function()? onDone,
    bool? cancelOnError,
  }) {
    if (db._closed) throw StateError('Database is closed');
    final reader = _Reader<T>();
    final subscription = reader.out.stream.listen(
      onData,
      onError: onError,
      onDone: onDone,
      cancelOnError: cancelOnError,
    );
    final key = (channel, T);
    final group =
        db._shared.putIfAbsent(key, () => _Channel<T>(db, key)) as _Channel<T>;
    group.add(reader);
    return subscription;
  }
}

final class _Reader<T> {
  final out = StreamController<T>(sync: true);
  // Null while active. Charge a fixed allowance for each queue entry so
  // even a stream of empty messages has a bounded backlog.
  int? pending;

  bool overBudget(int used, int length) {
    final total = used + length + 64;
    pending = total;
    return total > 1 << 20;
  }
}

final class _Channel<T extends Object> {
  _Channel(this.db, this.key) {
    _upstream = db._backend
        .subscribe(key.$1)
        .listen(
          _send,
          onError: (Object error, StackTrace stack) =>
              _send(null, error, stack),
          onDone: _done,
        );
  }

  final NazoState db;
  final (String, Type) key;
  late final StreamSubscription<Uint8List> _upstream;
  final _readers = <_Reader<T>>{};
  // Callbacks may join or leave during delivery. Snapshot only on membership
  // changes. Cancelled controllers ignore events in the current snapshot.
  List<_Reader<T>>? _snapshot;

  void add(_Reader<T> reader) {
    _readers.add(reader);
    _snapshot = null;
    reader.out.onPause = () => reader.pending = 0;
    reader.out.onResume = () => reader.pending = null;
    reader.out.onCancel = () => _remove(reader);
  }

  Future<void>? _remove(_Reader<T> reader) {
    if (!_readers.remove(reader)) return null;
    _snapshot = null;
    if (_readers.isEmpty) {
      db._shared.remove(key);
      return _upstream.cancel();
    }
    return null;
  }

  void _send(Uint8List? bytes, [Object? error, StackTrace? stack]) {
    final readers = _snapshot ??= _readers.toList(growable: false);
    T? value;
    if (bytes != null) {
      try {
        value = db._values.decode<T>(bytes);
      } catch (e, trace) {
        error = e;
        stack = trace;
      }
    }
    for (final reader in readers) {
      final out = reader.out;
      final pending = reader.pending;
      if (pending != null && reader.overBudget(pending, bytes?.length ?? 0)) {
        unawaited(_remove(reader));
        out.addError(StateError('Subscriber exceeded its byte budget'));
        unawaited(out.close());
      } else if (error != null) {
        out.addError(error, stack);
      } else {
        out.add(value!);
      }
    }
  }

  void _done() {
    db._shared.remove(key);
    final readers = _snapshot ?? _readers.toList();
    _readers.clear();
    _snapshot = null;
    for (final reader in readers) {
      unawaited(reader.out.close());
    }
  }
}
