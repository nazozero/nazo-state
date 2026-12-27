import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import 'backend.dart';

Future<Backend> openBackend(NazoOptions options) async {
  if (options.mode == NazoMode.disk || options.mode == NazoMode.tiered) {
    throw UnsupportedError(
      'Disk and tiered storage require a native platform.',
    );
  }
  final module = await importModule(options.webModule.toJS).toDart;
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
  return _WebBackend(store, persistent);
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

final class _WebBackend implements Backend {
  final JSObject _store;
  final bool _persistent;

  _WebBackend(this._store, this._persistent);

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
  Future<void> close() async {
    await _call('close');
  }
}
