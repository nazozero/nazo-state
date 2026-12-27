import 'dart:async';
import 'dart:convert';
import 'dart:isolate';
import 'dart:ffi';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import 'backend.dart';

part 'events.dart';
part 'isolate.dart';

typedef _Ready = Void Function(Int64);
@Native<Void Function(Pointer<Void>, Pointer<NativeFunction<_Ready>>)>(
  symbol: 'nazo_events',
)
external void _events(
  Pointer<Void> handle,
  Pointer<NativeFunction<_Ready>> notify,
);

@Native<Pointer<Void> Function()>(symbol: 'nazo_new')
external Pointer<Void> _create();
@Native<Void Function(Pointer<Void>)>(symbol: 'nazo_drop')
external void _destroy(Pointer<Void> handle);
@Native<Pointer<Uint8> Function(Pointer<Void>, Pointer<Uint8>, Size)>(
  symbol: 'nazo_call',
)
external Pointer<Uint8> _call(
  Pointer<Void> handle,
  Pointer<Uint8> data,
  int length,
);

Future<Backend> openBackend(NazoOptions options) async {
  final background =
      options.background ??
      (const bool.fromEnvironment('dart.library.ui') &&
          options.mode != NazoMode.memory);
  final db = background ? await _Worker.start() : _Direct();
  final mode = switch (options.mode) {
    NazoMode.memory => 'memory',
    NazoMode.persistent => options.sync ? 'sync' : 'write',
    NazoMode.disk || NazoMode.tiered => 'disk',
  };
  try {
    await db.invoke('open', [
      utf8.encode(mode),
      utf8.encode(options.path ?? ''),
      utf8.encode(options.cacheBytes.toString()),
    ]);
    return db;
  } catch (_) {
    await db.close();
    rethrow;
  }
}

final class _Direct extends _Observable {
  late final _session = _Session(ready);

  @override
  Future<Object?> invoke(String method, List<Uint8List> args) async =>
      _session.call(method, args);

  @override
  Future<void> close() async {
    stopListening();
    _session.close();
  }
}

// A handle and its input buffer belong to exactly one isolate.
final class _Session implements Finalizable {
  static final _finalizer = NativeFinalizer(Native.addressOf(_destroy));
  static final _free = NativeFinalizer(malloc.nativeFree);
  final Pointer<Void> _handle = _create();
  final _input = malloc<Uint8>(8192);
  late final _bytes = _input.asTypedList(8192);
  final void Function(int) ready;
  NativeCallable<_Ready>? _notify;

  _Session(this.ready) {
    _finalizer.attach(this, _handle, detach: this);
    _free.attach(this, _input.cast(), detach: this);
  }

  Object? call(String method, List<Uint8List> args) {
    if (_notify == null && method.startsWith('_')) {
      if (method == '_publish') return 0;
      _notify = NativeCallable<_Ready>.listener(ready)
        ..keepIsolateAlive = false;
      _events(_handle, _notify!.nativeFunction);
    }
    var size = 4 + method.length;
    for (final arg in args) {
      size += 4 + arg.length;
    }
    if (size > 0x7fffffff) throw ArgumentError('Request exceeds 2 GiB');
    final small = size <= _bytes.length;
    final input = small ? _input : malloc<Uint8>(size);
    try {
      final bytes = small ? _bytes : input.asTypedList(size);
      final data = ByteData.sublistView(bytes);
      data.setUint32(0, method.length, Endian.little);
      var offset = 4;
      for (var i = 0; i < method.length; i++) {
        final c = method.codeUnitAt(i);
        if (c > 127) throw UnsupportedError(method);
        bytes[offset++] = c;
      }
      for (final part in args) {
        data.setUint32(offset, part.length, Endian.little);
        offset += 4;
        bytes.setRange(offset, offset + part.length, part);
        offset += part.length;
      }
      final reply = _call(_handle, input, size);
      final length = ByteData.sublistView(
        reply.asTypedList(4),
      ).getUint32(0, Endian.little);
      return _Reader(reply.asTypedList(length)).read();
    } finally {
      if (!small) malloc.free(input);
    }
  }

  void close() {
    _finalizer.detach(this);
    _free.detach(this);
    _destroy(_handle);
    _notify?.close();
    malloc.free(_input);
  }
}

final class _Reader {
  _Reader(this.bytes) : data = ByteData.sublistView(bytes);
  final Uint8List bytes;
  final ByteData data;
  int offset = 4;

  int _length() {
    final n = data.getUint32(offset, Endian.little);
    offset += 4;
    return n;
  }

  String _text() {
    final n = _length();
    return utf8.decode(Uint8List.sublistView(bytes, offset, offset += n));
  }

  Object? read() {
    switch (bytes[offset++]) {
      case 0:
        return null;
      case 1:
        return false;
      case 2:
        return true;
      case 3:
        final i = data.getInt64(offset, Endian.little);
        offset += 8;
        return i;
      case 4:
        final n = _length();
        // The next call may reuse the native response buffer.
        return bytes.sublist(offset, offset += n);
      case 5:
        return _text();
      case 6:
        return List<Object?>.generate(
          _length(),
          (_) => read(),
          growable: false,
        );
      case 7:
        throw Exception(_text());
      case 8:
        throw UnsupportedError(_text());
      default:
        throw const FormatException('Unknown native reply type');
    }
  }
}
