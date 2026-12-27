import 'dart:typed_data';

import 'package:nazo_state/nazo_state.dart';

import 'address.dart';
import 'models.dart';

Future<void> verify(List<NazoAdapter> adapters) async {
  final db = await NazoState.open(NazoOptions(adapters: adapters));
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
    await db.set('point', Point(1, 2));
    if ((await db.get<Point>('point'))!.y != 2)
      throw StateError('Primary constructor failed');
    await db.set('address', const Address.at('Main'));
    if ((await db.get<Address>('address'))!.street != 'Main')
      throw StateError('Imported model adapter failed');
    await db.set('staff', [user]);
    final copy = (await db.get<List<User>>('staff'))!.single;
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
