part of 'native.dart';

// One long-lived owner for blocking work. Requests run to completion in
// port order. Async transaction callbacks stay on the caller's isolate.
final class _Worker extends _Observable {
  final _port = RawReceivePort();
  final _pending = <int, Completer<Object?>>{};
  final _stopped = Completer<void>();
  late final SendPort _owner;
  int _sequence = 0;

  static Future<_Worker> start() async {
    final worker = _Worker();
    final opened = Completer<void>();
    worker._port.handler = (message) {
      switch (message) {
        case SendPort port:
          worker._owner = port;
          opened.complete();
        case int id:
          worker.ready(id);
        case (int id, Object? value, Object? error):
          final request = worker._pending.remove(id)!;
          if (error != null) {
            request.completeError(error);
          } else {
            request.complete(value);
          }
        case null:
          final error = StateError('Database isolate stopped');
          if (!opened.isCompleted) opened.completeError(error);
          worker._stopped.complete();
          for (final request in worker._pending.values) {
            request.completeError(error);
          }
          worker._pending.clear();
          worker.stopListening();
          worker._port.close();
      }
    };
    try {
      await Isolate.spawn(
        _run,
        worker._port.sendPort,
        onExit: worker._port.sendPort,
        debugName: 'nazo_state',
      );
      await opened.future;
      return worker;
    } catch (_) {
      worker._port.close();
      rethrow;
    }
  }

  static void _run(SendPort client) {
    final requests = RawReceivePort();
    final session = _Session(client.send);
    requests.handler = (message) {
      if (message == null) {
        requests.close();
        session.close();
        return;
      }
      final (id, method, args) = message as (int, Object, Object);
      try {
        // The borrowed reply stays live until the next request or close.
        final result = method is int
            ? session.request(Pointer<Uint8>.fromAddress(method), args as int)
            : session.call(
                method as String,
                args as List<Uint8List>,
                sending: true,
              );
        client.send((id, result, null));
      } catch (error) {
        client.send((id, null, error));
      }
    };
    client.send(requests.sendPort);
  }

  @override
  Future<Object?> invoke(String method, List<Uint8List> args) {
    for (var i = 0; i < args.length; i++) {
      final part = args[i];
      if (part.buffer.lengthInBytes > 2 * part.length) {
        args = _compact(args);
        break;
      }
    }
    return _send(method, args);
  }

  // SendPort copies each backing store once. Compact sparse views only when
  // copying their bytes twice costs less than sending the shared buffer.
  static List<Uint8List> _compact(List<Uint8List> args) {
    final used = <ByteBuffer, int>{};
    for (final part in args) {
      final buffer = part.buffer;
      used[buffer] = (used[buffer] ?? 0) + part.length;
    }
    return List.generate(args.length, (i) {
      final part = args[i];
      final buffer = part.buffer;
      return buffer.lengthInBytes > 2 * used[buffer]!
          ? Uint8List.fromList(part)
          : part;
    }, growable: false);
  }

  @override
  Future<Object?> _batch(Pointer<Uint8> input, int size) =>
      _send(input.address, size);

  Future<Object?> _send(Object method, Object args) {
    if (_stopped.isCompleted)
      return Future.error(StateError('Database isolate stopped'));
    final id = ++_sequence;
    // A port reply always arrives in a later event. Resume the caller
    // directly after removing its entry, without another microtask.
    final request = Completer<Object?>.sync();
    _owner.send((id, method, args));
    _pending[id] = request;
    return request.future;
  }

  @override
  Future<void> close() {
    stopListening();
    _owner.send(null);
    return _stopped.future;
  }
}
