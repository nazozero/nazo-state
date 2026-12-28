// Compile with dart compile js and serve the output alongside nazo_state/
// from tools/build-browser.sh on localhost or HTTPS. Use a fresh browser profile.
// With tools/build-browser.sh --search, compile with -DNAZO_SEARCH=true.
import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:nazo_state/nazo_state.dart';
import 'command_contract.dart';

void check(bool ok, String operation) {
  if (!ok) throw StateError('Web smoke failed at $operation');
}

final class _User {
  const _User(this.name);
  final String name;
}

final _adapter = NazoAdapter<_User>(
  toJson: (user) => {'name': user.name},
  fromJson: (data) => _User(data['name'] as String),
);

Future<void> _checkTyped(NazoState db, NazoState peer) async {
  final key = utf8.encode('用户');
  await db.set('用户', const _User('Ada'));
  final updates = StreamIterator(db.watch<_User>(key));
  check(
    await updates.moveNext() && updates.current?.name == 'Ada',
    'typed key',
  );
  await peer.transaction((tx) async {
    final user = (await tx.get<_User>(key))!;
    tx.set('用户', _User('${user.name}!'));
  });
  check(
    await updates.moveNext() && updates.current?.name == 'Ada!',
    'typed transaction',
  );
  await updates.cancel();

  await db.set('visits', 40);
  check(await peer.increment('visits', 2) == 42, 'typed increment');
  final message = db.subscribe<_User>('users').first;
  final duplicate = db.subscribe<_User>('users').first;
  // Complete registration on this port before publishing from the other.
  check(await db.get<int>(utf8.encode('visits')) == 42, 'typed counter');
  check(await peer.publish('users', const _User('Lin')) == 1, 'typed publish');
  check((await message).name == 'Lin', 'typed message');
  check(identical(await message, await duplicate), 'shared decode');

  await db.set('samples', [1, 2.5]);
  final samples = (await db.get<List<double>>('samples'))!;
  check(samples.first == 1.0 && samples.last == 2.5, 'JSON doubles');
  const large = '9007199254740993';
  await db.set('large', large);
  try {
    check((await db.get<int>('large')).toString() == large, 'exact integer');
  } on RangeError {
    check(identical(1, 1.0), 'only JavaScript should reject this integer');
  }
}

Future<void> main() async {
  const search = bool.fromEnvironment('NAZO_SEARCH');
  final key = Uint8List.fromList([0xff, 0, 1]);
  final data = Uint8List.fromList([0xff, 0, 17]);
  final stream = Uint8List.fromList([255, ...utf8.encode('events')]);
  final doc = utf8.encode('docs:1');
  final book = Uint8List.fromList([...utf8.encode('books:'), 255, 0]);
  const id = '9007199254740993-1';
  final fields = [key, data, key, Uint8List(0)];

  Future<void> checkStream(NazoState db) async {
    final entry = (await db.xrange(stream, min: id, count: 1)).single;
    check(entry.id == id, 'stream ID');
    check(entry.fields.join() == fields.join(), 'duplicate stream fields');
    check(await db.execute('xlen', [stream]) == 1, 'stream length');
  }

  Future<void> checkIndexes(NazoState db, NazoState peer) async {
    final invalidations = StreamIterator(db.watchKey(book));
    check(await invalidations.moveNext(), 'initial hash watch');
    check(
      await peer.setHash(book, {
            'title': utf8.encode('rust book'),
            'price': utf8.encode('12'),
          }) ==
          2,
      'hash set',
    );
    check(await invalidations.moveNext(), 'hash watch');
    await invalidations.cancel();
    check(
      utf8.decode((await peer.getField<Uint8List>(book, 'price'))!) == '12',
      'hash read',
    );
    check(await peer.increment(utf8.encode('counter'), -5) == -5, 'counter');
    if (!search) {
      try {
        await db.listIndexes();
        throw StateError('unexpected Search support');
      } on UnsupportedError {
        return;
      }
    }
    await db.createIndex(
      'books',
      prefix: 'books:',
      fields: {'title': NazoField.text, 'price': NazoField.numeric},
    );
    final hit = (await peer.search('books', '@price:[10 20]')).hits.single;
    check(hit.key.join() == book.join() && hit.score.isFinite, 'hash index');
    await peer.transaction((tx) => tx.set(book, data));
    check(
      (await db.search('books', 'rust')).total == 0,
      'transaction updates index',
    );
    await db.setHash(utf8.encode('books:2'), {'title': utf8.encode('rust')});

    await db.createIndex(
      'docs',
      on: NazoDocument.json,
      prefix: 'docs:',
      fields: {r'$.title': NazoField.text},
      aliases: {r'$.title': 'title'},
    );
    check(await peer.setJson(doc, {'title': 'hello'}), 'JSON set');
    check((await db.getJson(doc) as Map)['title'] == 'hello', 'JSON read');
    check((await db.search('docs', '@title:hello')).total == 1, 'JSON index');
    await db.dropIndex('docs');
    check((await peer.listIndexes()).single == 'books', 'index catalog');
  }

  Future<void> checkLive(NazoState db, NazoState peer) async {
    final other = utf8.encode('other');
    final empty = Uint8List(0);
    final messages = db.subscribe<Uint8List>('events').first;
    // Register on the first port before publishing from a different one.
    await db.get(other);
    check(await peer.publish('events', data) == 1, 'subscriber');
    check((await messages).join() == data.join(), 'binary message');

    final changes = StreamIterator(db.watch<Uint8List>(other));
    Future<void> expectValue(Uint8List? expected) async {
      check(
        await changes.moveNext().timeout(const Duration(seconds: 3)),
        'watch closed',
      );
      check(changes.current?.join() == expected?.join(), 'watch value');
    }

    await expectValue(null);
    await peer.setMany([(key, data), (other, empty)]);
    await expectValue(empty);
    final values = await db.getMany<Uint8List>([other, key, other, stream]);
    check(
      values.length == 4 &&
          values[0]!.isEmpty &&
          values[1]!.join() == data.join() &&
          values[2]!.isEmpty &&
          values[3] == null,
      'batched snapshot',
    );

    await peer.transaction((tx) async {
      check((await tx.get<Uint8List>(other))!.isEmpty, 'read empty');
      tx.set(other, data);
      tx.delete(key);
      check(
        (await tx.get<Uint8List>(other))?.join() == data.join(),
        'staged read',
      );
    });
    await expectValue(data);
    check(await db.get(key) == null, 'atomic delete');
    try {
      await db.transaction((tx) async {
        check(await tx.get(key) == null, 'read absent');
        tx.delete(other);
        await peer.set(key, data);
      });
      throw StateError('conflicting transaction committed');
    } on NazoConflict {
      check(
        (await db.get<Uint8List>(other))?.join() == data.join(),
        'conflict leaked an edit',
      );
    }
    await peer.transaction(
      (tx) => tx.set(other, empty, ttl: const Duration(milliseconds: 150)),
    );
    await expectValue(empty);
    await expectValue(null);
    // StreamIterator pauses until the next moveNext. A paused watch
    // reports the latest value on resume.
    await peer.set(other, empty);
    await peer.set(other, data);
    await expectValue(data);
    await changes.cancel();
    await db.watch<Uint8List>(other).listen((_) {}).cancel();
    await db.subscribe('cancelled').listen((_) {}).cancel();
    check(await peer.publish('cancelled', data) == 0, 'unsubscribe');
  }

  for (final options in [
    NazoOptions(adapters: [_adapter]),
    NazoOptions(
      mode: NazoMode.persistent,
      adapters: [_adapter],
      path: 'nazo-smoke-${DateTime.now().microsecondsSinceEpoch}',
    ),
  ]) {
    final db = await NazoState.open(options);
    try {
      check(await db.get(key) == null, 'missing key');
      final peer = options.mode == NazoMode.memory
          ? db
          : await NazoState.open(options);
      try {
        await checkCommands(db);
        await _checkTyped(db, peer);
        await checkLive(db, peer);
        await checkIndexes(db, peer);
        if (!identical(peer, db)) {
          final messages = db.subscribe('busy').listen((_) {});
          final watch = StreamIterator(db.watchKey(key));
          check(await watch.moveNext(), 'registered before saturation');
          final reads = Future.wait(
            List.generate(512, (_) => db.get<Uint8List>(key)),
          );
          await Future.wait([messages.cancel(), watch.cancel()]);
          await reads;
          check(
            await peer.publish('busy', data) == 0,
            'cancel at request limit',
          );
        }
      } finally {
        if (!identical(peer, db)) await peer.close();
      }
      await db.set(key, data, ttl: const Duration(minutes: 1));
      check(
        (await db.get<Uint8List>(key))?.join(',') == data.join(','),
        'binary round trip',
      );
      check(await db.delete(key) && !await db.delete(key), 'delete');
      await db.set(key, data, ttl: const Duration(milliseconds: 2));
      await Future<void>.delayed(const Duration(milliseconds: 30));
      check(await db.get(key) == null, 'TTL expiry');
      await db.set(key, data);
      final updates = StreamIterator(db.watchKey(stream));
      check(await updates.moveNext(), 'initial key watch');
      check(await db.xadd(stream, fields, id: id) == id, 'append');
      check(await updates.moveNext(), 'stream watch');
      await updates.cancel();
      await checkStream(db);
      if (options.mode == NazoMode.persistent) {
        await db.flush();
        await db.checkpoint();
      }
      final done = db.subscribe('open').drain<void>();
      final watching = db.watch(key).drain<void>();
      await db.close();
      await Future.wait([done, watching]).timeout(const Duration(seconds: 3));
    } finally {
      await db.close();
    }
    if (options.mode == NazoMode.persistent) {
      final reopened = await NazoState.open(options);
      try {
        check(
          (await reopened.get<Uint8List>(key))?.join(',') == data.join(','),
          'OPFS reopen',
        );
        check(
          (await reopened.get<_User>('用户'))?.name == 'Ada!' &&
              await reopened.get<int>('visits') == 42,
          'typed OPFS reopen',
        );
        if (search) {
          // The first mutation after OPFS recovery must update existing indexes.
          await reopened.setHash(utf8.encode('books:2'), {
            'title': utf8.encode('dart'),
          });
          check(
            (await reopened.search('books', 'rust')).total == 0,
            'stale postings',
          );
          check(
            (await reopened.search('books', 'dart')).total == 1,
            'recovered index',
          );
        }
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
