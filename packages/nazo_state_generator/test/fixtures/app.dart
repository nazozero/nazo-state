import 'dart:typed_data';

import 'package:nazo_state/nazo_state.dart';

import 'address.dart';
import 'models.dart';

Future<void> verify(NazoState db) async {
  try {
    final now = DateTime.utc(2026, 1, 2, 3, 4, 5, 6, 7);
    final user = User(
      42,
      created: now,
      places: const {
        'home': [Address.at('Main', 2), null],
      },
      photo: Uint8List.fromList([0, 255]),
      manager: User(7, created: now, places: const {}),
      rating: 4.5,
    );
    await db.set('marker', const Marker());
    if (await db.get<Marker>('marker') == null) {
      throw StateError('Empty model was lost');
    }
    await db.set('point', Point(1, 2));
    if ((await db.get<Point>('point'))!.y != 2)
      throw StateError('Primary constructor failed');
    await db.set('address', const Address.at('Main'));
    if ((await db.get<Address>('address'))!.street != 'Main')
      throw StateError('Imported model adapter failed');
    final raw = (await db.get<Uint8List>('point'))!;
    if (raw.length != 16 || raw[0] != 1 || raw[8] != 2) {
      throw StateError('Expected two little-endian integers');
    }
    await db.set('invalid', Uint8List.fromList([...raw, 0]));
    try {
      await db.get<Point>('invalid');
      throw StateError('Trailing bytes accepted');
    } on FormatException {
      // A different field layout must not silently discard trailing data.
    }
    const key = '\ufeff深圳😀';
    final data = Uint8List(8192)..last = 42;
    await db.set(
      'values',
      Values(true, [null, -1, -0.0, 1.25], {'a': 1}, {key: data}),
    );
    data.last = 0;
    final values = (await db.get<Values>('values'))!;
    if (!values.enabled ||
        values.items.first != null ||
        values.items[1] != -1 ||
        !values.items[2]!.isNegative ||
        values.items.last != 1.25 ||
        values.extra['a'] != 1 ||
        values.data[key]!.last != 42) {
      throw StateError('Binary field round trip failed');
    }
    await db.transaction((tx) async {
      tx.set('user', user);
      final staged = await tx.get<User>('user');
      staged!.photo!.last = 0;
    });
    final watched = await db.watch<User>('user').first;
    if (watched!.photo!.last != 255) throw StateError('Aliased model bytes');
    final message = db.subscribe<User>('topic').first;
    await db.publish('topic', user);
    final copy = await message;
    await db.setJson('json', user);
    if ((await db.getJson<User>('json'))!.manager!.id != 7) {
      throw StateError('Explicit JSON failed');
    }
    await db.set('staff', [user]);
    if ((await db.get<List<User>>('staff'))!.single.id != user.id) {
      throw StateError('Model list failed');
    }
    final home = copy.places['home']!;
    if (copy.id != 42 ||
        copy.created != now ||
        home.first!.floor != 2 ||
        home.first!.street != 'Main' ||
        home.last != null ||
        copy.photo!.last != 255 ||
        copy.manager!.id != 7 ||
        copy.manager!.photo != null ||
        copy.rating != 4.5) {
      throw StateError('The generated adapter changed a field');
    }
  } finally {
    await db.close();
  }
}
