part of 'native.dart';

// Keep a single native wire frame alive until the direct call or the worker
// acknowledgement completes. Never retain row buffers or split the MSET.
mixin _Batches implements BatchBackend {
  bool get _closed;
  FutureOr<Object?> _batch(Pointer<Uint8> input, int size);

  @override
  Future<void> writeBatch(
    List<(Object, Object)> pairs,
    ValueCodec codec,
  ) async {
    final frame = _Frame();
    try {
      final size = ModelWriter.writeTo(frame.grow(8192, 0), frame.grow, (w) {
        w.text('mset');
        for (final (key, value) in pairs) {
          if (key is String) {
            w.text(key);
          } else {
            w.blob(keyBytes(key));
          }
          codec.writeValue(w, value);
        }
      });
      // User code can close the database during encoding.
      if (_closed) throw StateError('Database is closed');
      final reply = _batch(frame.input, size);
      if (reply is Future) await reply;
    } finally {
      frame.free();
    }
  }
}

final class _Frame {
  Pointer<Uint8> input = nullptr;

  ByteData grow(int required, int used) {
    if (required > 0x7fffffff) throw ArgumentError('Request exceeds 2 GiB');
    final capacity = (required + used).clamp(required, 0x7fffffff);
    final next = malloc<Uint8>(capacity);
    final bytes = next.asTypedList(capacity);
    if (used != 0) bytes.setRange(0, used, input.asTypedList(used));
    free();
    input = next;
    return ByteData.sublistView(bytes);
  }

  void free() {
    if (input != nullptr) malloc.free(input);
  }
}
