import 'dart:async';

/// Owns controller callbacks without tying their lifetime to a widget.
/// Keep this scope on the owner and dispose it when the owner stops.
final class NazoScope {
  final _bindings = <_Binding>{};
  Future<void>? _closing;

  void listen<T>(
    Stream<T> stream,
    void Function(T) onData, {
    void Function(Object, StackTrace)? onError,
  }) {
    if (_closing != null) throw StateError('Scope is disposed');
    final binding = _Binding<T>(this, onData, onError);
    _bindings.add(binding);
    try {
      binding.start(stream);
    } catch (_) {
      _bindings.remove(binding);
      rethrow;
    }
  }

  /// Stop delivery synchronously, then wait for upstream cancellation.
  Future<void> dispose() {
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
  final NazoScope scope;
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
