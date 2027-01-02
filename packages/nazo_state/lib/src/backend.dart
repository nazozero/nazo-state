import 'dart:async';
import 'dart:typed_data';

import 'adapter.dart';

enum NazoMode { memory, persistent, disk, tiered }

final class NazoOptions {
  const NazoOptions({
    this.mode = NazoMode.memory,
    this.path,
    this.cacheBytes = 0,
    this.sync = true,
    this.background,
    this.adapters = const [],
    this.webModule = defaultWebModule,
  });

  final NazoMode mode;

  /// Dedicated native directory, or the OPFS database name in a browser.
  final String? path;

  /// Encoded resident value bytes, used only with NazoMode.tiered.
  final int cacheBytes;

  /// For NazoMode.persistent, wait for the WAL sync on each commit.
  final bool sync;

  /// Use a dedicated owner isolate on native platforms. Flutter defaults to
  /// this for file-backed stores. Set false inside an existing worker.
  final bool? background;
  final List<NazoAdapter> adapters;
  static const defaultWebModule = 'assets/packages/nazo_state/runtime/index.js';

  /// Override for a custom same-origin deployment of the browser module.
  final String webModule;

  void validate() {
    if (mode == NazoMode.memory
        ? path != null
        : (path == null || path!.isEmpty)) {
      throw ArgumentError(
        'Only persistent, disk and tiered stores require a path',
      );
    }
    if (mode == NazoMode.tiered ? cacheBytes <= 0 : cacheBytes != 0) {
      throw ArgumentError('Only tiered storage requires a positive cacheBytes');
    }
    if (!sync && mode != NazoMode.persistent) {
      throw ArgumentError('sync can only be disabled for persistent storage');
    }
  }
}

abstract interface class Backend {
  // A direct FFI call already has the result. Only the public boundary
  // needs to wrap it in a Future, while workers return their pending reply.
  FutureOr<Object?> invoke(String method, List<Uint8List> args);
  Stream<Uint8List> subscribe(String channel);
  Future<int> publish(String channel, Uint8List data);
  Stream<Uint8List?> watch(Uint8List key);
  Stream<void> watchKey(Uint8List key);
  Future<void> close();
}

abstract interface class BatchBackend {
  Future<void> writeBatch(List<(Object, Object)> pairs, ValueCodec codec);
}
