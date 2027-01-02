@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:nazo_state/model_codec.dart';
import 'package:nazo_state/nazo_state.dart';
import 'package:test/test.dart';

final class _User {
  _User(this.name, this.points);
  final String name;
  int points;

  Map<String, dynamic> toJson() => {'name': name, 'points': points};
  factory _User.fromJson(Map<String, dynamic> json) =>
      _User(json['name'] as String, json['points'] as int);
}

final _adapter = NazoAdapter<_User>(
  toJson: (user) => user.toJson(),
  fromJson: _User.fromJson,
);

void main() {
  test('reentrant encoders cannot overwrite a record or its snapshot', () {
    final bytes = ModelWriter.encode('start', (writer, value) {
      writer.text(value);
      final nested = ModelWriter.encode(42, (w, n) => w.integer(n));
      writer.blob(nested);
      writer.text('深圳' * 200);
    }, borrow: false);
    ModelWriter.encode('replacement', (w, text) => w.text(text));
    final reader = ModelReader(bytes);
    expect(reader.text(), 'start');
    expect(ModelReader(reader.blob()).integer(), 42);
    expect(reader.finish(reader.text()), '深圳' * 200);
  });

  test('a failed encode leaves the next writer usable', () {
    expect(
      () => ModelWriter.encode(1, (w, value) {
        w.integer(value);
        throw StateError('stop');
      }),
      throwsStateError,
    );
    final snapshot = ModelWriter.encode(
      7,
      (w, v) => w.integer(v),
      borrow: false,
    );
    ModelWriter.encode(9, (w, v) => w.integer(v));
    expect(ModelReader(snapshot).integer(), 7);
  });

  test(
    'worker replies preserve caller zone and allow reentrant close',
    () async {
      final db = await NazoState.open(const NazoOptions(background: true));
      addTearDown(db.close);
      final zone = Zone.current.fork(
        specification: ZoneSpecification(
          handleUncaughtError: (self, parent, zone, error, stack) {
            parent.handleUncaughtError(zone, error, stack);
          },
        ),
      );
      await zone.run(() async {
        await db.set('k', 'not a number');
        await expectLater(db.increment('k'), throwsA(isA<Exception>()));
        expect(Zone.current, same(zone));
        final reads = [for (var i = 0; i < 128; i++) db.get<String>('k')];
        await reads.first;
        final closed = db.close();
        expect(await Future.wait(reads), everyElement('not a number'));
        await closed;
        expect(Zone.current, same(zone));
      });
    },
  );

  for (final background in [false, true]) {
    test(
      'binary model snapshots and JSON boundaries (background=$background)',
      () async {
        final scratch = Uint8List(32);
        final adapter = NazoAdapter<_User>(
          toJson: (v) => v.toJson(),
          fromJson: _User.fromJson,
          binary: (
            encode: (v) {
              final name = utf8.encode(v.name);
              scratch[0] = v.points;
              scratch.setAll(1, name);
              return Uint8List.sublistView(scratch, 0, name.length + 1);
            },
            decode: (b) => _User(utf8.decode(b.sublist(1)), b.first),
          ),
        );
        final db = await NazoState.open(
          NazoOptions(background: background, adapters: [adapter]),
        );
        addTearDown(db.close);
        final a = _User('甲', 255);
        final b = _User('B', 7);
        await db.setMany([('a', a), ('b', b)]);
        expect(await db.get('a'), [255, ...utf8.encode('甲')]);
        final users = await db.getMany<_User>(['b', 'missing', 'a']);
        expect(users.map((v) => v?.name), ['B', null, '甲']);
        expect((await db.watch<_User>('a').first)?.points, 255);
        final message = db.subscribe<_User>('users').first;
        await db.publish('users', b);
        expect((await message).points, 7);
        await db.transaction((tx) async {
          tx.set('a', b);
          tx.set('b', a);
          expect((await tx.get<_User>('a'))?.name, 'B');
        });
        expect((await db.get<_User>('b'))?.points, 255);
        await db.set('list', [a]);
        expect((await db.get<List<_User>>('list'))?.single.name, '甲');
        await db.setJson('doc', a);
        expect(await db.getJson('doc'), a.toJson());
        expect((await db.getJson<_User>('doc'))?.points, 255);
      },
    );
  }

  test(
    'type context selects the codec without changing the native bytes',
    () async {
      final db = await NazoState.open();
      addTearDown(db.close);
      await db.set('名字', '\ufeffAda😀');
      String? name = await db.get('名字');
      expect(name, '\ufeffAda😀');
      expect(await db.get(utf8.encode('名字')), utf8.encode(name!));
      expect(await db.get<String>('missing'), isNull);
      await db.set('literal', 'null');
      String? literal = await db.get('literal');
      expect(literal, 'null');
      await db.set('counter', -3);
      expect(await db.increment('counter', 5), 2);
      int? count = await db.get('counter');
      expect(count, 2);
      expect(await db.get<String>('counter'), '2');
      expect(await db.get('counter'), utf8.encode('2'));
      await db.set('counter', 'not a number');
      await expectLater(db.get<int>('counter'), throwsFormatException);
      await db.set('zero', -0.0);
      expect((await db.get<double>('zero'))!.isNegative, isTrue);
      final time = DateTime.utc(2026, 1, 2, 3, 4, 5, 6, 7);
      await db.set('time', time);
      expect(await db.get<DateTime>('time'), time);
      await db.set('flag', false);
      expect(await db.get<bool>('flag'), isFalse);
      await db.set('flag', Uint8List.fromList([2]));
      await expectLater(db.get<bool>('flag'), throwsFormatException);
      await expectLater(db.get(123), throwsArgumentError);
      await db.set('blob', Uint8List.fromList([0, 255]));
      expect(await db.get<Uint8List>('blob'), [0, 255]);
      await expectLater(db.get<String>('blob'), throwsFormatException);
      await db.set('list', [1, 512, -1]);
      expect(await db.get<List<int>>('list'), [1, 512, -1]);
      await db.set('map', {'a': 1, 'b': 2});
      expect(await db.get<Map<String, int>>('map'), {'a': 1, 'b': 2});
      await db.set('mixed', {
        'user': 'Ada',
        'flags': [true, null],
      });
      expect(await db.get<Map<String, dynamic>>('mixed'), {
        'user': 'Ada',
        'flags': [true, null],
      });
      await db.setHash('hash', {'count': 42, 'title': 'Title'});
      expect(await db.getField<int>('hash', 'count'), 42);
      expect(await db.getField<String>('hash', 'title'), 'Title');
    },
  );

  test('a failed conversion cannot publish a partial batch or edit', () async {
    final db = await NazoState.open();
    addTearDown(db.close);
    await expectLater(
      db.setMany([('a', 'new'), ('b', Object())]),
      throwsA(isA<JsonUnsupportedObjectError>()),
    );
    expect(await db.get<String>('a'), isNull);
    await db.set('a', 3);
    await expectLater(
      db.transaction((tx) async {
        tx.set('a', 'bad');
        await tx.get<int>('a');
      }),
      throwsFormatException,
    );
    expect(await db.get<int>('a'), 3);
    await expectLater(
      NazoState.open(NazoOptions(adapters: [_adapter, _adapter])),
      throwsArgumentError,
    );
  });

  test(
    'JSON methods, collection conversion and typed streams share codecs',
    () async {
      final db = await NazoState.open();
      addTearDown(db.close);
      await db.setJson('people', [_User('Ada', 27)]);
      expect(await db.getJson('people'), [
        {'name': 'Ada', 'points': 27},
      ]);
      await db.set('prices', {'a': 1, 'b': 2.5});
      expect(await db.get<Map<String, double>>('prices'), {'a': 1.0, 'b': 2.5});
      await db.set('ids', [1, 2.5]);
      expect(await db.get<List<double>>('ids'), [1.0, 2.5]);
      final messages = expectLater(
        db.subscribe<int>('scores'),
        emitsInOrder([emitsError(isA<FormatException>()), 42]),
      );
      await db.publish('scores', 'bad');
      await db.publish('scores', 42);
      await messages;
      await expectLater(
        db.publish('scores', Object()),
        throwsA(isA<JsonUnsupportedObjectError>()),
      );
    },
  );

  test('a decoding error cannot expose writable transaction bytes', () async {
    final db = await NazoState.open();
    addTearDown(db.close);
    await db.set('read', Uint8List.fromList([255]));
    await db.transaction((tx) async {
      tx.set('write', 'bad');
      for (final key in ['read', 'write']) {
        try {
          await tx.get<_User>(key);
          fail('Accepted invalid JSON');
        } on FormatException catch (error) {
          if (error.source case Uint8List bytes) {
            expect(() => bytes[0] = 65, throwsUnsupportedError);
          }
        }
      }
    });
    expect(await db.get<Uint8List>('read'), [255]);
    expect(await db.get<String>('write'), 'bad');
  });

  test(
    'worker snapshots sparse and shared views without editing inputs',
    () async {
      final db = await NazoState.open(const NazoOptions(background: true));
      addTearDown(db.close);
      final slab = Uint8List(1 << 20)..[42] = 'a'.codeUnitAt(0);
      final key = Uint8List.sublistView(slab, 42, 43);
      final data = utf8.encode('1b23');
      final parts = List<Uint8List>.unmodifiable([
        key,
        Uint8List.sublistView(data, 0, 1),
        Uint8List.sublistView(data, 1, 2),
        Uint8List.sublistView(data, 2, 4),
      ]);
      final write = db.execute('mset', parts);
      slab[42] = 0;
      data.fillRange(0, data.length, 0);
      await write;
      expect(await db.getMany<String>(['a', 'b']), ['1', '23']);
      expect(parts.first, same(key));
    },
  );

  for (final background in [false, true]) {
    test('independent large read snapshots, background=$background', () async {
      final db = await NazoState.open(NazoOptions(background: background));
      addTearDown(db.close);
      final a = Uint8List(64 * 1024)..first = 1;
      final b = Uint8List(256 * 1024)..last = 2;
      await db.setMany([('a', a), ('b', b)]);
      final watched = await db.watch<Uint8List>('b').first;
      final message = db.subscribe<Uint8List>('bytes').first;
      expect(await db.publish('bytes', b), 1);
      final delivered = await message;
      final first = db.get<Uint8List>('a');
      final second = db.get<Uint8List>('b');
      final batch = await db.getMany<Uint8List>(['b', 'b']);
      final bytes = batch.first!.buffer.asUint8List();
      bytes.fillRange(0, bytes.length, 0);
      expect((await db.get<Uint8List>('b'))!.last, 2);
      await db.close();
      expect(await first, a);
      expect(await second, b);
      expect(batch.last, b);
      expect(watched, b);
      expect(delivered, b);
    });
  }

  test('a model encoder can close the handle before publish', () async {
    late NazoState db;
    final adapter = NazoAdapter<_User>(
      toJson: (user) {
        unawaited(db.close());
        return user.toJson();
      },
      fromJson: _User.fromJson,
    );
    db = await NazoState.open(NazoOptions(adapters: [adapter]));
    addTearDown(db.close);
    await expectLater(db.publish('users', _User('Ada', 1)), throwsStateError);
  });

  test('a reentrant model decoder preserves the rest of the batch', () async {
    late NazoState db;
    late Future<Uint8List?> nested;
    final adapter = NazoAdapter<_User>(
      toJson: (user) => user.toJson(),
      fromJson: (json) {
        if (json['name'] == 'Ada') nested = db.get<Uint8List>('blob');
        return _User.fromJson(json);
      },
    );
    db = await NazoState.open(NazoOptions(adapters: [adapter]));
    addTearDown(db.close);
    await db.set('blob', Uint8List(4096));
    await db.setMany([('a', _User('Ada', 1)), ('b', _User('Ben', 2))]);
    final users = await db.getMany<_User>(['a', 'b']);
    expect(await nested, hasLength(4096));
    expect(users.map((u) => u?.name), ['Ada', 'Ben']);
  });

  test('invalid UTF-8 errors retain no borrowed bytes', () async {
    final db = await NazoState.open();
    addTearDown(db.close);
    final bad = Uint8List.fromList([65, 255, 66]);
    await db.setMany([('bad', bad), ('good', utf8.encode('abc'))]);
    try {
      await db.get<String>('bad');
      fail('Accepted invalid UTF-8');
    } on FormatException catch (error) {
      await db.get<Uint8List>('good');
      await db.close();
      expect(error.source, anyOf(isNull, equals(bad)));
    }
  });

  for (final mode in NazoMode.values) {
    test(
      '$mode typed values, messages, transaction snapshots and reopen',
      () async {
        final dir = await Directory.systemTemp.createTemp('nazo-typed-');
        addTearDown(() => dir.delete(recursive: true));
        final options = NazoOptions(
          mode: mode,
          path: mode == NazoMode.memory ? null : dir.path,
          background: mode != NazoMode.memory,
          cacheBytes: mode == NazoMode.tiered ? 4096 : 0,
          adapters: [_adapter],
        );
        var db = await NazoState.open(options);
        addTearDown(() => db.close());
        const key = 'user:1';
        final bytes = utf8.encode(key);
        final watch = StreamIterator(db.watch<_User>(key));
        addTearDown(watch.cancel);
        expect(await watch.moveNext(), isTrue);
        expect(watch.current, isNull);
        final user = _User('Anna', 1);
        await db.set(key, user);
        user.points = 99;
        expect(await watch.moveNext(), isTrue);
        expect(watch.current?.points, 1);
        final message = db.subscribe<_User>('chat').first;
        expect(await db.publish('chat', user), 1);
        expect((await message).points, 99);
        expect(
          await db.transaction((tx) async {
            final u = (await tx.get<_User>(bytes))!;
            u.points++;
            expect((await tx.get<_User>(key))!.points, 1);
            tx.set(key, u);
            u.points = 42;
            return (await tx.get<_User>(bytes))!.points;
          }),
          2,
        );
        expect(await watch.moveNext(), isTrue);
        expect(watch.current?.points, 2);
        await watch.cancel();
        await expectLater(
          db.transaction((tx) async {
            await tx.get<_User>(key);
            await db.set(key, user);
            tx.set('stale', true);
          }),
          throwsA(isA<NazoConflict>()),
        );
        expect(await db.get<bool>('stale'), isNull);
        await db.setMany([(key, user), ('user:2', _User('Ben', 2))]);
        final rows = await db.getMany<_User>([key, 'unknown', bytes, 'user:2']);
        expect(rows.map((u) => u?.points), [99, null, 99, 2]);
        await db.set('friends', [user, _User('Ben', 2)]);
        await db.set('tags', ['dart', 'rust']);
        final large = _User('状态😀' * 14000, 42);
        await db.set('large', large);
        expect((await db.get<_User>('large'))!.name, large.name);
        await db.setJson('document', user);
        expect((await db.getJson<_User>('document'))!.points, 99);
        if (mode != NazoMode.memory) {
          await db.close();
          db = await NazoState.open(options);
        }
        final friends = await db.get<List<_User>>('friends');
        expect(friends!.map((u) => u.name), ['Anna', 'Ben']);
        expect(await db.get<List<String>>('tags'), ['dart', 'rust']);
        _User? restored = await db.get(key);
        expect(restored?.points, 99);
        expect(await db.delete(key), isTrue);
        expect(await db.get<_User>(bytes), isNull);
      },
    );
  }
}
