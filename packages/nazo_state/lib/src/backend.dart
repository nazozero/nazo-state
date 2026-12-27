import 'dart:typed_data';

enum NazoMode { memory, persistent, disk, tiered }

final class NazoOptions {
  const NazoOptions({
    this.mode = NazoMode.memory,
    this.path,
    this.cacheBytes = 0,
    this.sync = true,
    this.webModule = './nazo_state/index.js',
  });

  final NazoMode mode;

  /// Dedicated native directory, or the OPFS database name in a browser.
  final String? path;

  /// Encoded resident value bytes, used only with NazoMode.tiered.
  final int cacheBytes;

  /// For NazoMode.persistent, wait for the WAL sync on each commit.
  final bool sync;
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
  Future<Object?> invoke(String method, List<Uint8List> args);
  Future<void> close();
}
