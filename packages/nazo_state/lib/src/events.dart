part of 'native.dart';

// Only the first buffered message or an invalidated key generation signals
// Dart. A paused listener leaves the bounded inbox in Rust until it resumes.
abstract base class _Observable with _Batches implements Backend {
  final _listeners = <int, _Listener>{};
  int _nextId = 0;
  bool _closed = false;

  void ready(int id) => _listeners[id]?.wake();

  @override
  Stream<Uint8List> subscribe(String channel) =>
      _listen<Uint8List>(utf8.encode(channel), '_subscribe');

  @override
  Future<int> publish(String channel, Uint8List data) async =>
      await invoke('_publish', [utf8.encode(channel), data]) as int;

  @override
  Stream<Uint8List?> watch(Uint8List key) => _listen<Uint8List?>(key, '_watch');

  @override
  Stream<void> watchKey(Uint8List key) => _listen<void>(key, '_changes');

  Stream<T> _listen<T>(Uint8List name, String method) {
    final id = ++_nextId;
    final controller = StreamController<T>();
    final listener = _Listener(this, id, controller, method);
    controller.onListen = () {
      if (_closed) {
        controller.addError(StateError('Database is closed'));
        controller.close();
        return;
      }
      _listeners[id] = listener;
      listener.start(name);
    };
    controller.onResume = listener.wake;
    controller.onCancel = listener.cancel;
    return controller.stream;
  }

  void stopListening() {
    _closed = true;
    for (final listener in _listeners.values.toList()) {
      listener.stop();
    }
    _listeners.clear();
  }
}

final class _Listener {
  _Listener(this.db, this.id, this.out, this.method);
  final _Observable db;
  final int id;
  final StreamController<dynamic> out;
  final String method;
  bool get watch => method != '_subscribe';
  late final _id = utf8.encode(id.toString());
  Timer? _expiry;
  bool _busy = true;
  bool _pending = false;
  bool get _active => !out.isClosed && db._listeners.containsKey(id);

  Future<void> start(Uint8List name) async {
    try {
      final first = await db.invoke(method, [_id, name]);
      if (watch && _active) _snapshot(first as List);
    } catch (error, stack) {
      _fail(error, stack);
    } finally {
      _busy = false;
      if (_pending) wake();
    }
  }

  void _snapshot(List row) {
    _arm(row[1] as int);
    out.add(row[0]);
  }

  void _arm(int micros) {
    _expiry?.cancel();
    if (micros >= 0) {
      _expiry = Timer(Duration(milliseconds: micros ~/ 1000 + 1), wake);
    }
  }

  void wake() {
    if (!_active || out.isPaused) return;
    _pending = true;
    if (!_busy) _drain();
  }

  Future<void> _drain() async {
    _busy = true;
    var batch = 0;
    try {
      while (_pending && _active && !out.isPaused) {
        _pending = false;
        final next = await db.invoke('_next', [_id]);
        if (!_active) return;
        if (next == null) continue;
        if (next is int) {
          _arm(next);
        } else if (watch) {
          _snapshot(next as List);
        } else {
          out.add(next);
          _pending = true;
          // Direct calls complete in microtasks. Give frames and timers a
          // turn during long bursts. Worker replies already use the event loop.
          if (db is _Direct && ++batch == 256) {
            batch = 0;
            await Future<void>.delayed(Duration.zero);
          }
        }
      }
    } catch (error, stack) {
      _fail(error, stack);
    } finally {
      _busy = false;
    }
  }

  void _fail(Object error, StackTrace stack) {
    if (!_active) return;
    out.addError(error, stack);
    stop();
  }

  void stop() {
    _expiry?.cancel();
    out.close();
  }

  Future<void> cancel() async {
    _expiry?.cancel();
    db._listeners.remove(id);
    if (!db._closed) await db.invoke('_cancel', [_id]);
  }
}
