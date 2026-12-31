import 'dart:convert';
import 'dart:typed_data';

import 'package:nazo_state/nazo_state.dart';

// Run the same binary contract on FFI, Wasm memory and SharedWorker OPFS.
Future<void> checkCommands(NazoState db) async {
  Future<Object?> call(String name, List<String> args) =>
      db.execute(name, args.map(utf8.encode).toList());
  void check(bool ok, String name) {
    if (!ok) throw StateError('Command mismatch: $name');
  }

  final key = Uint8List.fromList([255, 0, 42]);
  await db.set(key, 'ab');
  check(await db.execute('append', [key, utf8.encode('c')]) == 3, 'append');
  check(await db.get<String>(key) == 'abc', 'binary key');
  check(
    await db.execute('pexpire', [key, utf8.encode('60000')]) == true,
    'pexpire',
  );
  check((await db.execute('pttl', [key]) as int) > 0, 'pttl');
  check(await db.execute('persist', [key]) == true, 'persist');
  try {
    await db.transaction((tx) async {
      check(await tx.get<String>(key) == 'abc', 'transaction read');
      tx.set(key, 'stale');
      await db.delete(key);
      await db.setHash(key, {'f': 'new'});
    });
    throw StateError('Transaction overwrote a hash');
  } on NazoConflict {
    check(await db.getField<String>(key, 'f') == 'new', 'type change');
  }
  check(await call('decr', ['num', '3']) == -3, 'decr');
  check(await call('rpush', ['list', 'a', 'b']) == 2, 'rpush');
  final values = await call('lrange', ['list', '0', '-1']) as List;
  check(utf8.decode(values.last as Uint8List) == 'b', 'lrange');
  await call('sadd', ['set', 'a']);
  check(await call('sismember', ['set', 'a']) == true, 'sismember');
  await call('zadd', ['sorted', '2', 'a']);
  final ranked = await call('zrange_withscores', ['sorted', '0', '-1']) as List;
  check((ranked.single as List).last == '2', 'zrange');
  await call('hset', ['hash', 'f', 'v']);
  final fields = await call('hmget', ['hash', 'missing', 'f']) as List;
  check(
    fields.first == null && utf8.decode(fields.last as Uint8List) == 'v',
    'hmget',
  );
  check(await call('setbit', ['bits', '3', '1']) == false, 'setbit');
  check(await call('getbit', ['bits', '3']) == true, 'getbit');
  await call('arset', ['arr', '1', 'x']);
  check(await call('arcount', ['arr']) == 1, 'arcount');
  await call('bf.add', ['bf', 'x']);
  check(await call('bf.exists', ['bf', 'x']) == true, 'bf.exists');
  await call('pfadd', ['pf', 'x']);
  check(await call('pfcount', ['pf']) == 1, 'pfcount');
  await call('ts.add', ['ts', '123', '2.5']);
  check((await call('ts.get', ['ts']) as List).last == '2.5', 'ts.get');
  await call('geoadd', ['geo', '10', '20', 'm']);
  check((await call('geopos', ['geo', 'm']) as List).length == 2, 'geopos');
  await call('xgroup_create', ['jobs', 'g', '0', '1']);
  await call('xadd', ['jobs', '1-0', 'f', 'v']);
  check((await call('xread', ['2', 'jobs', '0']) as List).length == 1, 'xread');
  final rows =
      await call('xreadgroup', ['jobs', 'g', 'a', '>', '2', '0']) as List;
  check(
    utf8.decode((rows.single as List).first as Uint8List) == '1-0',
    'xreadgroup',
  );
  check(await call('xpending_count', ['jobs', 'g']) == 1, 'pending');
  final claim =
      await call('xautoclaim', ['jobs', 'g', 'b', '0', '0-0', '2']) as List;
  check((claim[1] as List).length == 1, 'claim');
  check(await call('xack', ['jobs', 'g', '1-0']) == 1, 'ack');
  check(await call('xgroup_destroy', ['jobs', 'g']) == true, 'destroy');
}
