@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:nazo_state/nazo_state.dart';
import 'package:test/test.dart';

Uint8List b(String s) => utf8.encode(s);

void main() {
  test('scope stops delivery immediately and waits for cleanup once', () async {
    final scope = NazoContext();
    final cleaned = Completer<void>();
    final stream = StreamController<int>(
      sync: true,
      onCancel: () => cleaned.future,
    );
    final events = <Object>[];
    scope.listen(
      stream.stream,
      events.add,
      onError: (error, _) => events.add(error),
    );
    stream.add(1);
    stream.addError('bad');
    final closing = scope.dispose();
    expect(scope.dispose(), same(closing));
    stream.add(2);
    expect(events, [1, 'bad']);
    expect(() => scope.listen(stream.stream, events.add), throwsStateError);
    cleaned.complete();
    await closing;
    await stream.close();
  });

  test('dispose during listen cancels the new subscription', () async {
    final scope = NazoContext();
    var cancelled = false;
    final stream = StreamController<int>(
      onListen: scope.dispose,
      onCancel: () {
        cancelled = true;
      },
    );
    scope.listen(stream.stream, (_) => fail('event after disposal'));
    await scope.dispose();
    expect(cancelled, isTrue);
    await stream.close();
  });

  for (final background in [false, true]) {
    test('paused reader cannot overflow a peer ($background)', () async {
      final db = await NazoState.open(NazoOptions(background: background));
      addTearDown(db.close);
      final stream = db.subscribe<Uint8List>('files');
      final errors = <Object>[];
      final done = Completer<void>();
      var buffered = 0;
      final slow = stream.listen(
        (_) => buffered++,
        onError: errors.add,
        onDone: done.complete,
      );
      slow.pause();
      final fast = StreamIterator(stream);
      final chunk = Uint8List(600 * 1024);
      for (var i = 0; i < 3; i++) {
        final next = fast.moveNext();
        chunk.first = i;
        expect(await db.publish('files', chunk), 1);
        expect(await next, isTrue);
        expect(fast.current.first, i);
      }
      await fast.cancel();
      expect(await db.publish('files', chunk), 0);
      final replacement = stream.first;
      slow.resume();
      await done.future;
      expect(buffered, 1);
      expect(errors.single, isA<StateError>());
      expect(await db.publish('files', chunk), 1);
      expect((await replacement).first, 2);
    });

    test('reentrant membership and decode errors ($background)', () async {
      final db = await NazoState.open(NazoOptions(background: background));
      addTearDown(db.close);
      final stream = db.subscribe<int>('n');
      final Function invalidHandler = () {};
      expect(
        () => stream.listen(null, onError: invalidHandler),
        throwsArgumentError,
      );
      expect(await db.publish('n', 0), 0);
      final changes = <int>[];
      final joined = Completer<void>();
      late StreamSubscription<int> second;
      late Future<int> next;
      final first = stream.listen((value) {
        changes.add(value);
        unawaited(second.cancel());
        next = stream.first;
        joined.complete();
      });
      second = stream.listen(changes.add);
      await db.publish('n', 1);
      await joined.future;
      await first.cancel();
      await db.publish('n', 2);
      expect(await next, 2);
      expect(changes, [1]);
      final bad = expectLater(stream.first, throwsFormatException);
      final good = stream.handleError((_) {}).first;
      await db.publish('n', 'bad');
      await bad;
      expect(await db.publish('n', 3), 1);
      expect(await good, 3);
      expect(await db.publish('n', 4), 0);
    });

    test('independent readers get private bytes ($background)', () async {
      final db = await NazoState.openScoped(
        options: NazoOptions(background: background),
      );
      addTearDown(db.close);
      final a = db.subscribe<Uint8List>('raw').first;
      final b = db.subscribe<Uint8List>('raw').first;
      final own = NazoContext();
      final independent = Completer<Uint8List>();
      own.subscribeIndependent<Uint8List>('raw', independent.complete);
      expect(await db.publish('raw', Uint8List(1)), 2);
      expect(await b, same(await a));
      (await independent.future).first = 1;
      expect((await a).first, 0);
      await own.dispose();
      expect(await db.publish('raw', Uint8List(1)), 0);
    });

    test(
      'shared fan-out is lazy, typed and released on last cancel ($background)',
      () async {
        final db = await NazoState.open(NazoOptions(background: background));
        addTearDown(db.close);
        final stream = db.subscribe<int>('users');
        expect(await db.publish('users', 1), 0);
        final a = NazoContext(), b = NazoContext();
        final first = Completer<int>(), second = Completer<int>();
        a.listen(stream, first.complete);
        b.listen(db.subscribe<int>('users'), second.complete);
        final other = db.subscribe<String>('users').first;
        final plain = db.subscribeIndependent<int>('users').first;
        expect(await db.publish('users', 42), 3);
        expect(await other, '42');
        expect(await plain, 42);
        expect(await first.future, 42);
        expect(await second.future, 42);
        await a.dispose();
        await b.dispose();
        expect(await db.publish('users', 2), 0);
        final resumed = stream.first;
        expect(await db.publish('users', 3), 1);
        expect(await resumed, 3);
        final done = stream.drain<void>();
        await db.close();
        await done;
        expect(() => stream.listen(null), throwsStateError);
      },
    );
  }

  test('a direct subscriber yields while draining a backlog', () async {
    final db = await NazoState.open(const NazoOptions(background: false));
    addTearDown(db.close);
    const count = 1024;
    final turn = Completer<int>();
    final done = Completer<void>();
    var received = 0;
    late final StreamSubscription<Uint8List> sub;
    sub = db.subscribe<Uint8List>('burst').listen((_) {
      if (++received == 1) {
        Timer.run(() {
          sub.pause();
          turn.complete(received);
        });
      }
      if (received == count) done.complete();
    });
    addTearDown(sub.cancel);
    sub.pause();
    final value = b('message');
    for (var i = 0; i < count; i++) {
      await db.publish('burst', value);
    }
    sub.resume();
    final pausedAt = await turn.future;
    expect(pausedAt, lessThan(count));
    await Future<void>.delayed(Duration.zero);
    expect(received, pausedAt);
    sub.resume();
    await done.future;
  });

  test(
    'concurrent transactions commit exactly one winner and its marker',
    () async {
      final db = await NazoState.open(const NazoOptions(background: true));
      addTearDown(db.close);
      final key = b('winner');
      final markers = List.generate(32, (i) => b('writer-$i'));
      final allRead = Completer<void>();
      var ready = 0;

      Future<bool> compete(Uint8List marker) async {
        try {
          await db.transaction((tx) async {
            final value = await tx.get(key);
            if (++ready == markers.length) allRead.complete();
            await allRead.future;
            expect(value, isNull);
            tx.set(key, marker);
            tx.set(marker, marker);
          });
          return true;
        } on NazoConflict {
          return false;
        }
      }

      final commits = await Future.wait(markers.map(compete));
      expect(commits.where((ok) => ok), hasLength(1));
      final winner = markers[commits.indexOf(true)];
      expect(await db.get(key), winner);
      expect((await db.getMany(markers)).nonNulls, [winner]);
    },
  );

  for (final mode in NazoMode.values) {
    for (final background in [false, true]) {
      group('$mode background=$background', () {
        late NazoState db;
        late NazoOptions options;
        final k = Uint8List.fromList([255, 0, 254]);
        final other = b('other');

        setUp(() async {
          final dir = await Directory.systemTemp.createTemp('nazo-stream-');
          addTearDown(() => dir.delete(recursive: true));
          options = NazoOptions(
            mode: mode,
            background: background,
            path: mode == NazoMode.memory ? null : dir.path,
            cacheBytes: mode == NazoMode.tiered ? 8192 : 0,
          );
          db = await NazoState.open(options);
          addTearDown(() => db.close());
        });

        test(
          'repeatable reads, read your writes, rollback and reopen',
          () async {
            await db.set(k, k);
            late NazoTransaction captured;
            final result = await db.transaction((tx) async {
              captured = tx;
              final read = (await tx.get<Uint8List>(k))!;
              read[0] = 1;
              expect(await tx.get(k), k);
              tx.set(k, read);
              read[0] = 2;
              expect(await tx.get(k), [1, 0, 254]);
              tx.delete(k);
              expect(await tx.get(k), isNull);
              tx.set(other, k, ttl: const Duration(minutes: 1));
              return 7;
            });
            expect(result, 7);
            expect(() => captured.delete(k), throwsStateError);
            await expectLater(
              db.transaction((tx) {
                tx.set(k, k);
                tx.delete(other);
                throw StateError('rollback');
              }),
              throwsStateError,
            );
            if (mode != NazoMode.memory) {
              await db.close();
              db = await NazoState.open(options);
            }
            expect(await db.getMany([k, other]), [null, k]);
            expect(await db.execute('pttl', [other]), greaterThan(0));
          },
        );

        test(
          'conflicts publish no partial edits and never replay the callback',
          () async {
            int calls = 0;
            await expectLater(
              db.transaction((tx) async {
                calls++;
                tx.set(other, k);
                expect(await tx.get(k), isNull);
                await db.set(k, Uint8List(0));
                expect(await tx.get(k), isNull);
              }),
              throwsA(isA<NazoConflict>()),
            );
            expect(calls, 1);
            expect(await db.getMany([k, other]), [isEmpty, null]);
            await db.set(k, b('old'), ttl: const Duration(milliseconds: 120));
            await expectLater(
              db.transaction((tx) async {
                expect(await tx.get(k), b('old'));
                tx.set(other, k);
                await Future<void>.delayed(const Duration(milliseconds: 150));
              }),
              throwsA(isA<NazoConflict>()),
            );
            expect(await db.get(other), isNull);
          },
        );

        test(
          'watch sees committed values, coalesces while paused and expires',
          () async {
            final it = StreamIterator(db.watch(k));
            Future<void> expectNext(Uint8List? value) async {
              expect(
                await it.moveNext().timeout(const Duration(seconds: 3)),
                isTrue,
              );
              expect(it.current, value);
            }

            await expectNext(null);
            await db.setMany([(other, k), (k, k)]);
            await expectNext(k);
            await db.transaction((tx) => tx.set(k, b('next')));
            await expectNext(b('next'));
            await db.set(k, b('replaced'));
            await db.set(k, b('ttl'), ttl: const Duration(milliseconds: 200));
            await expectNext(b('ttl'));
            await expectNext(null);
            await it.cancel();
            await db.set(k, k);
          },
        );

        test(
          'pub/sub fanout, binary payload, pause, unsubscribe and close',
          () async {
            final a = StreamIterator(db.subscribe('a'));
            final c = StreamIterator(db.subscribe('a'));
            final fa = a.moveNext(), fc = c.moveNext();
            expect(await db.publish('b', k), 0);
            expect(await db.publish('a', k), 1);
            expect(await fa, isTrue);
            expect(await fc, isTrue);
            expect(a.current, k);
            expect(c.current, k);
            await a.cancel();
            expect(await db.publish('a', b('1')), 1);
            expect(await db.publish('a', b('2')), 1);
            expect(await c.moveNext(), isTrue);
            expect(c.current, b('1'));
            expect(await c.moveNext(), isTrue);
            expect(c.current, b('2'));
            final done = c.moveNext();
            await db.close();
            expect(await done, isFalse);
            await expectLater(db.publish('a', k), throwsStateError);
          },
        );

        test(
          'watchKey invalidates typed values and releases cancelled listeners',
          () async {
            final it = StreamIterator(db.watchKey(k));
            expect(await it.moveNext(), isTrue);
            await db.setHash(k, {'name': other});
            expect(await it.moveNext(), isTrue);
            expect(await db.getField(k, 'name'), other);
            await it.cancel();
            final changed = Completer<void>();
            final sub = db.watchKey(k).listen((_) {
              changed.complete();
            });
            await changed.future;
            await sub.cancel();
            await db.delete(k);
            await db.subscribe('cancel').listen((_) {}).cancel();
            expect(await db.publish('cancel', k), 0);
          },
        );

        test(
          'a slow subscriber fails without blocking other channels',
          () async {
            final it = StreamIterator(db.subscribeIndependent('slow'));
            final first = it.moveNext();
            await db.publish('slow', k);
            expect(await first, isTrue);
            await db.publish('slow', Uint8List(1 << 20));
            await db.publish('slow', k);
            await expectLater(it.moveNext(), throwsException);
            await it.cancel();
            expect(await db.publish('slow', k), 0);
            expect(await db.increment(other), 1);
          },
        );

        test('close while listening and waiting for a write', () async {
          final watched = db.watch(k);
          final sub = db.subscribe('x').listen((_) {});
          final work = db.set(k, k);
          await db.close();
          await work;
          await sub.cancel();
          await expectLater(watched, emitsError(isA<StateError>()));
        });
      });
    }
  }
}
