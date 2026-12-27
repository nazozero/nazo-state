// Compile with dart compile js and serve the output alongside nazo_state/
// from tools/build-browser.sh on localhost or HTTPS. Use a fresh browser profile.
import 'dart:convert';
import 'dart:typed_data';

import 'package:nazo_state/nazo_state.dart';

void check(bool ok, String operation) {
  if (!ok) throw StateError('Web smoke failed at $operation');
}

Future<void> main() async {
  final key = Uint8List.fromList([0xff, 0, 1]);
  final data = Uint8List.fromList([0, 0xff, 17]);
  final stream = utf8.encode('events');
  const id = '9007199254740993-1';
  final fields = [key, data, key, Uint8List(0)];

  Future<void> checkStream(NazoState db) async {
    final entry = (await db.xrange(stream, min: id, count: 1)).single;
    check(entry.id == id, 'stream ID');
    check(entry.fields.join() == fields.join(), 'duplicate stream fields');
    check(await db.execute('xlen', [stream]) == 1, 'stream length');
  }

  for (final options in [
    const NazoOptions(),
    NazoOptions(
      mode: NazoMode.persistent,
      path: 'nazo-smoke-${DateTime.now().microsecondsSinceEpoch}',
    ),
  ]) {
    final db = await NazoState.open(options);
    try {
      check(await db.get(key) == null, 'missing key');
      await db.set(key, data, ttl: const Duration(minutes: 1));
      check(
        (await db.get(key))?.join(',') == data.join(','),
        'binary round trip',
      );
      check(await db.delete(key) && !await db.delete(key), 'delete');
      await db.set(key, data, ttl: const Duration(milliseconds: 2));
      await Future<void>.delayed(const Duration(milliseconds: 30));
      check(await db.get(key) == null, 'TTL expiry');
      await db.set(key, data);
      check(await db.xadd(stream, fields, id: id) == id, 'append');
      await checkStream(db);
      if (options.mode == NazoMode.persistent) {
        await db.flush();
        await db.checkpoint();
      }
    } finally {
      await db.close();
    }
    if (options.mode == NazoMode.persistent) {
      final reopened = await NazoState.open(options);
      try {
        check(
          (await reopened.get(key))?.join(',') == data.join(','),
          'OPFS reopen',
        );
        await checkStream(reopened);
        check(
          await reopened.execute('xdel', [stream, utf8.encode(id)]) == 1,
          'stream delete',
        );
        await reopened.xadd(stream, fields);
        check(
          await reopened.execute('xtrim', [stream, utf8.encode('0')]) == 1,
          'stream trim',
        );
      } finally {
        await reopened.close();
      }
    }
    print('PASS ${options.mode.name}');
  }
}
