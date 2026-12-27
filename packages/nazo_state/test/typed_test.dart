@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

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
