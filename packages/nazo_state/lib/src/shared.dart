part of '../nazo_state.dart';

// Resolve at listen time: an unused stream owns no database resources and
// a retained stream can rejoin after the previous group has been cancelled.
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
    final key = (channel, T);
    final stream = db._shared.putIfAbsent(key, () => _open(key)) as Stream<T>;
    return stream.listen(
      onData,
      onError: onError,
      onDone: onDone,
      cancelOnError: cancelOnError,
    );
  }

  Stream<T> _open((String, Type) key) {
    late final StreamSubscription<T> upstream;
    final group = StreamController<T>.broadcast(
      sync: true,
      onCancel: () {
        db._shared.remove(key);
        unawaited(upstream.cancel());
      },
    );
    // A listener may rejoin during synchronous delivery, before onCancel.
    // Subscribe once per group, even across that transient zero count.
    upstream = db
        .subscribe<T>(channel)
        .listen(group.add, onError: group.addError, onDone: group.close);
    return group.stream;
  }
}
