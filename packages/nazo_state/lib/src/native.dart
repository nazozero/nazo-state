import 'dart:convert';
import 'dart:ffi';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import 'backend.dart';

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
  final db = _NativeBackend();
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

// An owning handle stays in a single isolate. There is no per-call channel,
// global handle table or cross-isolate synchronization.
final class _NativeBackend implements Backend, Finalizable {
  static final _finalizer = NativeFinalizer(Native.addressOf(_destroy));
  final Pointer<Void> _handle = _create();

  _NativeBackend() {
    _finalizer.attach(this, _handle, detach: this);
  }

  @override
  Future<Object?> invoke(String method, List<Uint8List> args) async {
    final parts = [utf8.encode(method), ...args];
    final size = parts.fold<int>(0, (n, bytes) => n + 4 + bytes.length);
    if (size > 0x7fffffff) throw ArgumentError('Request exceeds 2 GiB');
    final input = malloc<Uint8>(size);
    try {
      final bytes = input.asTypedList(size);
      final data = ByteData.sublistView(bytes);
      var offset = 0;
      for (final part in parts) {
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
      malloc.free(input);
    }
  }

  @override
  Future<void> close() async {
    _finalizer.detach(this);
    _destroy(_handle);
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
