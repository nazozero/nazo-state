@TestOn('vm')
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:nazo_state/nazo_state.dart';
import 'command_contract.dart';
import 'package:test/test.dart';

Uint8List bytes(String s) => utf8.encode(s);

void main() {
  for (final (mode, sync) in [
    (NazoMode.memory, true),
    (NazoMode.persistent, true),
    (NazoMode.persistent, false),
    (NazoMode.disk, true),
    (NazoMode.tiered, true),
  ]) {
    group(sync ? mode.name : 'persistent write', () {
      late NazoOptions options;
      late NazoState db;

      Future<void> open() async {
        db = await NazoState.open(options);
        addTearDown(db.close);
      }

      Future<Object?> run(String method, List<String> args) =>
          db.execute(method, args.map(bytes).toList());

      setUp(() async {
        String? path;
        if (mode != NazoMode.memory) {
          final dir = await Directory.systemTemp.createTemp('nazo-dart-');
          addTearDown(() => dir.delete(recursive: true));
          path = dir.path;
        }
        options = NazoOptions(
          mode: mode,
          path: path,
          cacheBytes: mode == NazoMode.tiered ? 4096 : 0,
          sync: sync,
        );
        await open();
      });

      test('shared binary commands', () => checkCommands(db));
      test('binary snapshots, missing and empty values, and expiry', () async {
        final key = Uint8List.fromList([255, 0, 128]);
        final storage = Uint8List.fromList([7, 255, 0, 254, 8]);
        final value = Uint8List.sublistView(storage, 1, 4);
        final empty = Uint8List(0);
        expect(await db.get(key), isNull);
        await expectLater(
          () => db.set(key, value, ttl: Duration.zero),
          throwsArgumentError,
        );
        await db.set(key, value, ttl: const Duration(minutes: 5));
        final snapshot = await db.get(key);
        expect(await db.execute('pttl', [key]), greaterThan(0));
        expect(await db.execute('persist', [key]), isTrue);
        expect(await db.execute('pttl', [key]), -1);
        await db.setMany([(empty, value), (key, empty)]);
        expect(await db.getMany([key, bytes('missing'), empty, key]), [
          empty,
          null,
          value,
          empty,
        ]);
        expect(snapshot, [255, 0, 254]);
        expect(await db.delete(empty), isTrue);
        expect(await db.delete(empty), isFalse);
        expect(await db.execute('pexpire', [key, bytes('0')]), isTrue);
        expect(await db.execute('pttl', [key]), -2);
        await db.set(key, value, ttl: const Duration(milliseconds: 10));
        await Future<void>.delayed(const Duration(milliseconds: 50));
        expect(await db.get(key), isNull);
      });

      test('binary keys cannot alias catalog or DB 0 keys', () async {
        final catalog = Uint8List.fromList([0xff, ...bytes('FT')]);
        final prefix = [0xff, ...Uint8List(8)];
        final nested = Uint8List.fromList([...prefix, ...catalog]);
        final ff = Uint8List.fromList([0xff]);
        final doc = Uint8List.fromList([...prefix, ...ff]);
        await db.set(catalog, bytes('catalog'));
        await db.setMany([(nested, bytes('nested')), (ff, bytes('ff'))]);
        expect(await run('hset', ['hash', 'field', 'value']), 1);
        expect(
          await db.execute('json.set', [doc, bytes(r'$'), bytes('{"x":1}')]),
          isTrue,
        );
        expect(await db.getMany([nested, catalog, ff]), [
          bytes('nested'),
          bytes('catalog'),
          bytes('ff'),
        ]);
        expect(await db.delete(catalog), isTrue);
        expect(await db.get(nested), bytes('nested'));
        final json = await db.execute('json.get', [doc]) as Uint8List;
        expect(jsonDecode(utf8.decode(json)), {'x': 1});
      });

      test('typed and raw counters share signed 64-bit state', () async {
        final counter = bytes('n');
        await db.set(counter, bytes('9007199254740992'));
        expect(await db.increment(counter), 9007199254740993);
        expect(await run('decr', ['n', '9007199254740995']), -2);
        expect(await db.increment(counter, -3), -5);
        expect(await db.get(counter), bytes('-5'));

        final rejected = throwsA(
          anyOf(isA<Exception>(), isA<UnsupportedError>()),
        );
        await expectLater(() => run('get', []), rejected);
        await expectLater(() => run('mset', ['n', '9', 'orphan']), rejected);
        await expectLater(() => run('incr', ['n', 'abc']), rejected);
        await expectLater(() => run('hset', ['n', 'f', 'v']), rejected);
        await expectLater(() => run('unknown', ['n']), rejected);
        expect(await db.get(counter), bytes('-5'));
      });

      test('collection operations preserve order and reply types', () async {
        final a = bytes('a');
        final b = bytes('b');
        expect(await run('hset', ['h', 'x', 'a', 'y', 'b']), 2);
        expect(await run('hmget', ['h', 'y', '?', 'x']), [b, null, a]);
        expect(await run('rpush', ['l', 'a', 'b']), 2);
        expect(await run('lrange', ['l', '0', '-1']), [a, b]);
        expect(await run('lpop', ['l']), a);
        expect(await run('sadd', ['s', 'a', 'a', 'b']), 2);
        expect(await run('smismember', ['s', 'b', 'c']), [true, false]);
        expect(await run('zadd', ['z', '1.5', 'a', '-0.25', 'b']), 2);
        expect(await run('zrange_withscores', ['z', '0', '-1']), [
          [b, '-0.25'],
          [a, '1.5'],
        ]);
        expect(await run('setbit', ['bits', '23', '1']), isFalse);
        expect(await run('getbit', ['bits', '23']), isTrue);
        expect(await run('bitcount', ['bits']), 1);
        expect(await run('arset', ['ar', '99', 'a', 'b']), 2);
        expect(await run('arget', ['ar', '100']), b);
        expect(await run('bf.add', ['bf', 'a']), isTrue);
        expect(await run('bf.exists', ['bf', 'a']), isTrue);
        expect(await run('json.set', ['doc', r'$', '{"x":1}']), isTrue);
        final json = await run('json.get', ['doc']) as Uint8List;
        expect(jsonDecode(utf8.decode(json)), {'x': 1});
        expect(await run('ts.add', ['ts', '1', '-2.5']), 1);
        expect(await run('ts.add', ['ts', '2', '7.25']), 2);
        expect(await run('ts.range', ['ts', '1', '2']), [
          [1, '-2.5'],
          [2, '7.25'],
        ]);
      });

      test(
        'reopening preserves only durable streams, deadlines and writes',
        () async {
          final stream = Uint8List.fromList([0xff, ...bytes('events')]);
          const id = '9007199254740993-7';
          final f = Uint8List.fromList([255, 0]);
          final fields = [
            f,
            Uint8List(0),
            f,
            Uint8List.fromList([128, 255]),
          ];
          final range = [stream, bytes(id), bytes('+'), bytes('1')];
          final first = [bytes(id), ...fields];
          expect(await db.xadd(stream, fields, id: id), id);
          await db.execute('xadd', [
            stream,
            bytes('9007199254740993-8'),
            bytes('key'),
            bytes('value'),
          ]);
          expect(await db.execute('xrange', range), [first]);
          final key = bytes('count');
          await db.set(key, bytes('41'), ttl: const Duration(minutes: 5));
          if (mode == NazoMode.disk || mode == NazoMode.tiered) {
            expect(await db.get(key), bytes('41'));
            final cached = await run('cachedBytes', []);
            expect(cached, mode == NazoMode.disk ? equals(0) : greaterThan(0));
            final resident = await run('residentBytes', []) as int;
            expect(resident, greaterThan(cached as int));
            await run('purge', []);
            expect(await run('residentBytes', []), lessThanOrEqualTo(resident));
            expect(await run('cachedBytes', []), 0);
            await db.sweep();
            expect(await db.get(key), bytes('41'));
          }
          if (mode == NazoMode.memory) {
            await expectLater(db.flush, throwsUnsupportedError);
            await expectLater(db.checkpoint, throwsUnsupportedError);
          } else {
            await db.flush();
            await db.checkpoint();
          }
          expect(await db.increment(key), 42);
          if (mode != NazoMode.memory) await db.flush();
          await db.close();
          await db.close();
          await expectLater(() => db.get(key), throwsStateError);
          await open();
          if (mode == NazoMode.memory) {
            expect(await db.get(key), isNull);
            expect(await db.execute('xlen', [stream]), 0);
          } else {
            expect(await db.get(key), bytes('42'));
            expect(await db.execute('pttl', [key]), greaterThan(0));
            expect(await db.execute('xlen', [stream]), 2);
            final row = (await db.xrange(stream, min: id, count: 1)).single;
            expect(row.id, id);
            expect(row.fields, fields);
          }
        },
      );
    });
  }
}
