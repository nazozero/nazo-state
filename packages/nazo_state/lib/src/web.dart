import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import 'backend.dart';

bool borrowsInput(Backend backend) => false;

Future<Backend> openBackend(NazoOptions options) async {
  if (options.mode == NazoMode.disk || options.mode == NazoMode.tiered) {
    throw UnsupportedError(
      'Disk and tiered storage require a native platform.',
    );
  }
  final module = await importModule(options.webModule.toJS).toDart;
  final search = (module['supportsSearch'] as JSBoolean).toDart;
  final config = JSObject()..['encoding'] = 'bytes'.toJS;
  final persistent = options.mode == NazoMode.persistent;
  if (persistent) {
    config['durability'] = (options.sync ? 'sync' : 'write').toJS;
  }
  final store = await module
      .callMethod<JSPromise<JSObject>>(
        'open'.toJS,
        persistent ? options.path!.toJS : config,
        persistent ? config : null,
      )
      .toDart;
  return _WebBackend(store, persistent, search);
}

// The Wasm bindings use u32 milliseconds and wasm32 counts. Never silently
// truncate an out-of-range number at the JavaScript boundary.
JSNumber _number(Uint8List bytes, {int min = 0}) {
  final n = int.parse(utf8.decode(bytes), radix: 10);
  RangeError.checkValueInInterval(n, min, 0xffffffff);
  return n.toJS;
}

List<Uint8List> _entry(List<JSAny> row) => [
  utf8.encode((row[0] as JSString).toDart),
  for (final field in (row[1] as JSArray<JSUint8Array>).toDart) field.toDart,
];

typedef _Stop = Future<void> Function();

final class _WebBackend implements Backend {
  final JSObject _store;
  final bool _persistent;
  final bool _search;

  _WebBackend(this._store, this._persistent, this._search);
  final _stops = <_Stop>{};
  int _next = 0;
  bool _closed = false;

  // Page-owned named stores return promises. In-memory stores and dedicated
  // workers can return the same result synchronously.
  FutureOr<JSAny?> _call(
    String method, [
    JSAny? a,
    JSAny? b,
    JSAny? c,
    JSAny? d,
  ]) {
    final result = _store.callMethod<JSAny?>(method.toJS, a, b, c, d);
    return result.isA<JSPromise>()
        ? (result as JSPromise<JSAny?>).toDart
        : result;
  }

  @override
  Future<Object?> invoke(String method, List<Uint8List> args) async {
    switch (method) {
      case 'hset':
      case 'hget':
      case 'json.set':
      case 'json.get':
      case 'incr':
      case 'ft.create':
      case 'ft.drop':
      case 'ft.list':
      case 'ft.search':
        if (!_search &&
            (method.startsWith('ft.') || method.startsWith('json.'))) {
          throw UnsupportedError(
            'Build the Web module with tools/build-browser.sh --search',
          );
        }
        final result = await _call(
          'command',
          method.toJS,
          [for (final arg in args) arg.toJS].toJS,
        );
        switch (method) {
          case 'incr':
          case 'hset':
            return (result as JSNumber).toDartInt;
          case 'json.set':
            return (result as JSBoolean).toDart;
          case 'hget':
          case 'json.get':
            return (result as JSUint8Array?)?.toDart;
          case 'ft.list':
            return [
              for (final name in (result as JSArray<JSUint8Array>).toDart)
                name.toDart,
            ];
          case 'ft.search':
            final rows = (result as JSArray).toDart;
            return [
              (rows.first as JSNumber).toDartInt,
              for (final hit in rows.skip(1).cast<JSArray>())
                [(hit[0] as JSUint8Array).toDart, (hit[1] as JSString).toDart],
            ];
          default:
            return null;
        }
      case 'commit':
      case 'mset':
      case 'mget':
        if (args.isEmpty) break;
        final parts = [for (final arg in args) arg.toJS].toJS;
        final result = await _call(method, parts);
        if (method == 'mset') return null;
        if (method == 'commit') return (result as JSBoolean).toDart;
        return [
          for (final row in (result as JSArray<JSUint8Array?>).toDart)
            row?.toDart,
        ];
      case 'get':
        if (args.length != 1) break;
        final bytes = await _call(method, args.first.toJS);
        return (bytes as JSUint8Array?)?.toDart;
      case 'set':
        if (args.length != 2 && args.length != 3) break;
        await _call(
          method,
          args[0].toJS,
          args[1].toJS,
          args.length == 3 ? _number(args[2], min: 1) : null,
        );
        return null;
      case 'delete':
        if (args.length != 1) break;
        return (await _call(method, args.first.toJS) as JSBoolean).toDart;
      case 'flush':
      case 'checkpoint':
        if (args.isNotEmpty) break;
        if (!_persistent) {
          throw UnsupportedError('$method requires a persistent database.');
        }
        await _call(method);
        return null;
      case 'xadd':
        if (args.length < 4 || args.length.isOdd) break;
        final fields = <JSUint8Array>[
          for (var i = 2; i < args.length; i++) args[i].toJS,
        ];
        final id = await _call(
          method,
          args[0].toJS,
          fields.toJS,
          utf8.decode(args[1]).toJS,
        );
        return (id as JSString).toDart;
      case 'xrange':
        if (args.length != 3 && args.length != 4) break;
        final rows = await _call(
          method,
          args[0].toJS,
          utf8.decode(args[1]).toJS,
          utf8.decode(args[2]).toJS,
          args.length == 4 ? _number(args[3]) : null,
        );
        return [
          for (final row in (rows as JSArray<JSArray<JSAny>>).toDart)
            _entry(row.toDart),
        ];
      case 'xlen':
        if (args.length != 1) break;
        return (await _call(method, args[0].toJS) as JSNumber).toDartInt;
      case 'xtrim':
        if (args.length != 2) break;
        final n = await _call(method, args[0].toJS, _number(args[1]));
        return (n as JSNumber).toDartInt;
      case 'xdel':
        if (args.length < 2) break;
        final ids = <JSString>[
          for (final id in args.skip(1)) utf8.decode(id).toJS,
        ];
        final n = await _call(method, args[0].toJS, ids.toJS);
        return (n as JSNumber).toDartInt;
      default:
        throw UnsupportedError('$method is unavailable on the web.');
    }
    throw ArgumentError('Invalid arguments for $method.');
  }

  @override
  Future<int> publish(String channel, Uint8List data) async {
    return (await _call('publish', channel.toJS, data.toJS) as JSNumber)
        .toDartInt;
  }

  // Registration can finish after a synchronous cancellation on a shared
  // database. Always detach the remote listener before closing its port.
  Stream<T> _listen<T>(
    Future<_Stop> Function(
      StreamController<T> events,
      void Function(Object error) fail,
    )
    attach,
  ) {
    late final StreamController<T> events;
    late final Future<_Stop?> active;
    Future<void>? stopping;
    Future<void> stop() => stopping ??= () async {
      unawaited(events.close());
      try {
        await (await active)?.call();
      } finally {
        _stops.remove(stop);
      }
    }();

    void fail(Object error) {
      if (events.isClosed) return;
      events.addError(error);
      scheduleMicrotask(stop);
    }

    events = StreamController<T>(
      onListen: () {
        if (_closed) {
          events.onCancel = null;
          events.addError(StateError('Database is closed'));
          unawaited(events.close());
          return;
        }
        _stops.add(stop);
        active = attach(events, fail).then<_Stop?>(
          (cancel) => cancel,
          onError: (Object error) {
            fail(error);
            return null;
          },
        );
      },
      onCancel: stop,
    );
    return events.stream;
  }

  @override
  Stream<Uint8List> subscribe(String channel) =>
      _listen<Uint8List>((events, fail) async {
        var buffered = 0;
        events.onResume = () => buffered = 0;
        void receive(JSUint8Array value) {
          if (events.isClosed) return;
          final bytes = value.toDart;
          if (events.isPaused && (buffered += bytes.length + 1) > 1 << 20) {
            fail(StateError('Subscriber exceeded its byte budget'));
            return;
          }
          events.add(bytes);
        }

        final cancel =
            await _call(
                  'subscribe',
                  channel.toJS,
                  receive.toJS,
                  ((JSString message) => fail(StateError(message.toDart))).toJS,
                )
                as JSFunction;
        return () async {
          final result = cancel.callAsFunction();
          if (result.isA<JSPromise>()) await (result as JSPromise).toDart;
        };
      });

  @override
  Stream<void> watchKey(Uint8List key) =>
      _watch(key, keysOnly: true).map<void>((_) {});

  @override
  Stream<Uint8List?> watch(Uint8List key) => _watch(key, keysOnly: false);

  Stream<Uint8List?> _watch(Uint8List key, {required bool keysOnly}) =>
      _listen<Uint8List?>((events, fail) async {
        final id = (++_next).toJS;
        final bytes = key.toJS;
        Timer? expiry;
        bool reading = false, dirty = false;
        late final JSFunction notify;

        Future<void> refresh() async {
          if (events.isClosed) return;
          expiry?.cancel();
          dirty = true;
          if (reading || events.isPaused) return;
          reading = true;
          try {
            while (dirty && !events.isClosed && !events.isPaused) {
              dirty = false;
              final row =
                  await _call('watch', bytes, id, notify, keysOnly.toJS)
                      as JSArray;
              if (events.isClosed) return;
              if (events.isPaused) {
                dirty = true;
                return;
              }
              final parts = row.toDart;
              events.add(
                parts.isEmpty || keysOnly
                    ? null
                    : (parts[0] as JSUint8Array).toDart,
              );
              final ttl = parts.isEmpty ? null : parts[1] as JSNumber?;
              if (!dirty && ttl != null) {
                expiry = Timer(
                  Duration(milliseconds: ttl.toDartInt.clamp(1, 0x7fffffff)),
                  refresh,
                );
              }
            }
          } catch (error) {
            fail(error);
          } finally {
            reading = false;
          }
        }

        notify = (() => unawaited(refresh())).toJS;
        events.onResume = () {
          if (dirty) unawaited(refresh());
        };
        unawaited(refresh());
        return () async {
          expiry?.cancel();
          await _call('unwatch', id);
        };
      });

  @override
  Future<void> close() async {
    _closed = true;
    try {
      await Future.wait([for (final stop in _stops.toList()) stop()]);
    } finally {
      await _call('close');
    }
  }
}
