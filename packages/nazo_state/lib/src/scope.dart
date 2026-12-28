part of '../nazo_state.dart';

/// Adds only [nazo] to an owner, without requiring a widget or a base class.
mixin NazoScope {
  late final NazoContext nazo = NazoContext();
}

/// One controller lifetime across the default and all named databases.
final class NazoContext {
  NazoContext() : _root = null;
  NazoContext._(this._root, this._db);

  final NazoContext? _root;
  NazoContext get _owner => _root ?? this;
  late final _named = <String, NazoContext>{};
  NazoState? _db;

  void _checkActive() {
    if (_owner._closing != null) throw StateError('Scope is disposed');
  }

  static NazoState _resolve(String name) =>
      NazoState._databases[name]?.db ??
      (throw StateError('Database "$name" is not open'));

  /// Pin the original handle so reopening a name cannot switch accounts.
  NazoContext call(String name) {
    _checkActive();
    final owner = _owner;
    if (name.isEmpty) return owner;
    return owner._named[name] ??= NazoContext._(owner, _resolve(name));
  }

  /// Full database API, including batches, search and raw streams.
  NazoState get db {
    _checkActive();
    return _db ??= _resolve('');
  }

  Future<T?> get<T extends Object>(Object key) => db.get<T>(key);
  Future<void> set<T extends Object>(Object key, T value, {Duration? ttl}) =>
      db.set(key, value, ttl: ttl);
  Future<bool> delete(Object key) => db.delete(key);
  Future<int> publish<T extends Object>(String channel, T value) =>
      db.publish(channel, value);
  Future<T> transaction<T>(FutureOr<T> Function(NazoTransaction tx) body) =>
      db.transaction(body);

  /// With a callback the scope has already listened to this stream.
  Stream<T?> watch<T extends Object>(Object key, [void Function(T?)? onData]) =>
      _bind(db.watch<T>(key), onData);

  Stream<T> subscribe<T extends Object>(
    String channel, [
    void Function(T)? onData,
  ]) => _bind(db.subscribe<T>(channel), onData);

  Stream<T> subscribeIndependent<T extends Object>(
    String channel, [
    void Function(T)? onData,
  ]) => _bind(db.subscribeIndependent<T>(channel), onData);

  Stream<T> _bind<T>(Stream<T> stream, void Function(T)? onData) {
    if (onData != null) listen(stream, onData);
    return stream;
  }

  late final _bindings = <_Binding>{};
  Future<void>? _closing;

  void listen<T>(
    Stream<T> stream,
    void Function(T) onData, {
    void Function(Object, StackTrace)? onError,
  }) {
    _checkActive();
    final binding = _Binding<T>(_owner, onData, onError);
    _owner._bindings.add(binding);
    try {
      binding.start(stream);
    } catch (_) {
      _owner._bindings.remove(binding);
      rethrow;
    }
  }

  /// Stop delivery synchronously, then wait for upstream cancellation.
  Future<void> dispose() {
    if (_root != null) return _root.dispose();
    final closing = _closing;
    if (closing != null) return closing;
    final done = Completer<void>();
    _closing = done.future;
    final bindings = _bindings.toList();
    _bindings.clear();
    done.complete(
      Future.wait([for (final b in bindings) b.cancel()]).then<void>((_) {}),
    );
    return done.future;
  }
}

// The subscription and finalizer token must never hold a callback that
// captures the controller. Only the scope strongly owns the bindings.
final class _Binding<T> {
  _Binding(this.scope, this.data, this.error);
  final NazoContext scope;
  final void Function(T) data;
  final void Function(Object, StackTrace)? error;
  StreamSubscription<T>? _subscription;
  static final _cleanup = Finalizer<StreamSubscription>((sub) {
    sub.cancel().ignore();
  });

  void start(Stream<T> stream) {
    final relay = _Relay<T>(this);
    final sub = stream.listen(
      relay.data,
      onError: relay.error,
      onDone: relay.done,
    );
    _subscription = sub;
    if (scope._closing == null) _cleanup.attach(this, sub, detach: this);
  }

  void done() {
    _cleanup.detach(this);
    scope._bindings.remove(this);
  }

  Future<void> cancel() async {
    _cleanup.detach(this);
    // A synchronous onListen can dispose the scope before listen returns.
    if (_subscription == null) await Future<void>.value();
    await _subscription?.cancel();
  }
}

final class _Relay<T> {
  _Relay(_Binding<T> binding) : _target = WeakReference(binding);
  final WeakReference<_Binding<T>> _target;

  void data(T value) {
    final binding = _target.target;
    if (binding != null && binding.scope._closing == null) binding.data(value);
  }

  void error(Object error, StackTrace stack) {
    final binding = _target.target;
    if (binding == null || binding.scope._closing != null) return;
    final handler = binding.error;
    if (handler == null) {
      Zone.current.handleUncaughtError(error, stack);
    } else {
      handler(error, stack);
    }
  }

  void done() => _target.target?.done();
}
