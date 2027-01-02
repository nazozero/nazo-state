import 'dart:async';
import 'dart:convert';
import 'dart:isolate';
import 'dart:ffi';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../model_codec.dart';
import 'adapter.dart';
import 'backend.dart';
import 'bindings.g.dart' as native;

part 'batch.dart';
part 'events.dart';
part 'isolate.dart';

typedef _Ready = Void Function(Int64);

// A worker would copy the entire backing store of a scratch-buffer view.
bool borrowsInput(Backend backend) => backend is _Direct;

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
  Object? _batch(Pointer<Uint8> input, int size) =>
      _session.request(input, size);

  @override
  Object? invoke(String method, List<Uint8List> args) =>
      _session.call(method, args);

  @override
  Future<void> close() async {
    stopListening();
    _session.close();
  }
}

// A handle and its input buffer belong to exactly one isolate.
final class _Session implements Finalizable {
  static final _finalizer = NativeFinalizer(native.addresses.nazo_drop.cast());
  static final _free = NativeFinalizer(malloc.nativeFree);
  final _handle = native.nazo_new();
  final _input = malloc<Uint8>(8192);
  late final _bytes = _input.asTypedList(8192);
  late final _inputData = ByteData.sublistView(_bytes);
  final void Function(int) ready;
  NativeCallable<_Ready>? _notify;

  _Session(this.ready) {
    _finalizer.attach(this, _handle.cast(), detach: this);
    _free.attach(this, _input.cast(), detach: this);
  }

  Object? call(String method, List<Uint8List> args, {bool sending = false}) {
    if (_notify == null && method.startsWith('_')) {
      if (method == '_publish') return 0;
      _notify = NativeCallable<_Ready>.listener(ready)
        ..keepIsolateAlive = false;
      native.nazo_events(_handle, _notify!.nativeFunction);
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
      final data = small ? _inputData : ByteData.sublistView(bytes);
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
      return request(input, size, sending: sending);
    } finally {
      if (!small) malloc.free(input);
    }
  }

  Object? request(Pointer<Uint8> input, int size, {bool sending = false}) {
    final reply = native.nazo_call(_handle, input, size);
    // SET, MSET and misses carry only the null tag after the length.
    if (reply[4] == 0) return null;
    // Read the little-endian prefix without a second pair of typed views.
    final length = reply[0] | reply[1] << 8 | reply[2] << 16 | reply[3] << 24;
    return _Reader(reply.asTypedList(length), sending ? reply : null).read();
  }

  void close() {
    _finalizer.detach(this);
    _free.detach(this);
    native.nazo_drop(_handle);
    _notify?.close();
    malloc.free(_input);
  }
}

final class _Reader {
  _Reader(this.bytes, this.sendBuffer) : data = ByteData.sublistView(bytes);
  final Pointer<Uint8>? sendBuffer;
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

  Uint8List _largeBytes(int n) {
    final start = offset;
    offset += n;
    // SendPort copies mutable data synchronously. Expose exactly this
    // value to the port, never a view of the surrounding batch.
    if (sendBuffer case final base?) {
      return (base + start).asTypedList(n);
    }
    return malloc<Uint8>(n).asTypedList(n, finalizer: malloc.nativeFree)
      ..setRange(0, n, bytes, start);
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
        // Small snapshots are cheaper on the Dart heap. Large payloads
        // cause frequent old-space collections when copied into it.
        if (n < 128 * 1024) return bytes.sublist(offset, offset += n);
        return _largeBytes(n);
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
