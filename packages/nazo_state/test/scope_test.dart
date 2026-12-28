@TestOn('vm')
library;

import 'dart:async';
import 'dart:io';

import 'package:nazo_state/nazo_state.dart';
import 'package:test/test.dart';

// Application methods must not conflict with database or lifetime methods.
class Controller with NazoScope {
  int get() => 1;
  void listen() {}
  void dispose() {}
}

void main() {
  for (final background in [false, true]) {
    test('one owner across isolated stores ($background)', () async {
      final options = NazoOptions(background: background);
      final chat = await NazoState.openScoped(name: 'chat', options: options);
      addTearDown(chat.close);
      final n = Controller().nazo;
      expect(() => n.db, throwsStateError);
      expect(n('chat').db, same(chat));
      final main = await NazoState.openScoped(options: options);
      addTearDown(main.close);
      final peer = Controller().nazo;
      addTearDown(peer.dispose);

      await n.set('k', 1);
      await n('chat').transaction((tx) => tx.set('k', 2));
      final first = Completer<int?>();
      final second = Completer<int?>();
      n.watch<int>('k', first.complete);
      n.listen(n('chat').watch<int>('k').distinct(), second.complete);
      expect(await first.future, 1);
      expect(await second.future, 2);
      expect(await peer.get<int>('k'), 1);
      expect(await peer('chat').get<int>('k'), 2);

      final events = <int>[];
      var received = Completer<int>();
      n.subscribe<int>('room', events.add);
      n('chat').subscribeShared<int>('room', events.add);
      peer('chat').subscribeShared<int>('room', (v) => received.complete(v));
      expect(await n('chat').publish('room', 3), 1);
      expect(await received.future, 3);
      expect(events, [3]);
      final named = n('chat');
      final done = n.dispose();
      expect(named.dispose(), same(done));
      await done;
      expect(() => named.db, throwsStateError);
      expect(() => n('chat'), throwsStateError);
      expect(await main.publish('room', 4), 0);
      received = Completer<int>();
      expect(await chat.publish('room', 4), 1);
      expect(await received.future, 4);
      await peer.dispose();
      expect(events, [3]);
      expect(await chat.publish('room', 5), 0);
      expect(await chat.get<int>('k'), 2);
      expect(await main.get<int>('k'), 1);
    });
  }

  test('opening, closing and reusing a name never rebinds an owner', () async {
    for (final name in ['', 'account']) {
      final owner = Controller();
      expect(() => owner.nazo(name).db, throwsStateError);
      final pending = NazoState.openScoped(name: name);
      await expectLater(NazoState.openScoped(name: name), throwsStateError);
      final db = await pending;
      expect(owner.nazo(name).db, same(db));
      final closing = db.close();
      await expectLater(NazoState.openScoped(name: name), throwsStateError);
      await closing;
      final next = await NazoState.openScoped(name: name);
      await Controller().nazo(name).set('k', 9);
      await expectLater(owner.nazo(name).get<int>('k'), throwsStateError);
      expect(await next.get<int>('k'), 9);
      await next.close();
    }
  });

  test('failed open releases name and persistent path reservation', () async {
    final dir = await Directory.systemTemp.createTemp('nazo-scope-');
    addTearDown(() => dir.delete(recursive: true));
    await expectLater(
      NazoState.openScoped(options: NazoOptions(path: dir.path)),
      throwsArgumentError,
    );
    final options = NazoOptions(mode: NazoMode.disk, path: dir.path);
    final pending = NazoState.openScoped(options: options);
    await expectLater(
      NazoState.openScoped(name: 'alias', options: options),
      throwsStateError,
    );
    final db = await pending;
    await db.close();
    final next = await NazoState.openScoped(name: 'alias', options: options);
    await next.close();
  });
}
