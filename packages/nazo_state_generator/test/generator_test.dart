import 'dart:io';

import 'package:nazo_state_generator/src/generate.dart';
import 'package:test/test.dart';

void main() {
  late Directory app;

  setUp(() => app = Directory('test').createTempSync('app_'));
  tearDown(() => app.deleteSync(recursive: true));

  test('generated adapters round trip models through the database', () async {
    for (final source in ['models.dart', 'address.dart', 'app.dart']) {
      File('test/fixtures/$source').copySync('${app.path}/$source');
    }
    const extra = r"owner's$item.dart";
    File('${app.path}/$extra').writeAsStringSync('''
import 'package:nazo_state/nazo_state.dart';
@NazoModel()
final class Item(final int id);
''');
    final entry = File('${app.path}/store.dart')
      ..writeAsStringSync('''export 'models.dart'; export r"$extra";''');
    await generate(entry.path);
    final script = File('${app.path}/main.dart')
      ..writeAsStringSync(r'''
import 'dart:typed_data';

import 'package:nazo_state/nazo_state.dart';

import 'store.nazo.dart';
import 'models.dart';
import 'address.dart';
import 'app.dart';

class Controller with NazoScope {}

class CloseDuringEncode {
  CloseDuringEncode(this.db);
  final NazoState db;
  int toJson() {
    db.close();
    return 1;
  }
}

Future<void> main() async {
  for (final background in [false, true]) {
    final db = await Nazo.open(options: NazoOptions(background: background));
    final user = User(
      1,
      created: DateTime.utc(2026),
      places: const {
        'home': [Address.at('Main', 2), null],
      },
      photo: Uint8List(10000),
      rating: 4.5,
    );
    await Future.wait([
      for (var j = 0; j < 4; j++)
        db.setMany([for (var i = 0; i < 120; i++) ('用户-$j-$i', user)]),
    ]);
    for (var j = 0; j < 4; j++) {
      final view = (await db.get<UserView>('用户-$j-119'))!;
      if (view.rating != 4.5 ||
          view.places['home']!.first!.floor != 2 ||
          !identical(view.places, view.places) ||
          view.id != 1)
        throw 'view';
    }
    final photo = (await db.watch<UserView>('用户-0-0').first)!.photo;
    if (photo!.length != 10000) throw 'watch';
    final a = db.subscribe<UserView>('users').first;
    final b = db.subscribe<UserView>('users').first;
    await db.publish('users', user);
    if (!identical(await a, await b) || (await b).rating != 4.5) throw 'shared';
    await db.set('partial', Uint8List(8)..first = 42);
    final point = (await db.get<PointView>('partial'))!;
    if (point.x != 42) throw 'early field';
    try {
      point.y;
      throw 'truncated field';
    } on RangeError {}
    try {
      await db.setMany([('uncommitted', user), (42, user)]);
      throw 'invalid key';
    } on ArgumentError {}
    if (await db.get<User>('uncommitted') != null) throw 'partial write';
    await db.transaction((tx) async {
      tx.set('staged', Point(4, 5));
      tx.set('other', Point(6, 7));
      if ((await tx.get<PointView>('staged'))!.y != 5) throw 'staged';
    });
    final closing = await Nazo.open(name: 'other', options: NazoOptions(background: background));
    final owner = Controller();
    await owner.nazo('other').set('me', user);
    if ((await owner.nazo('other').get<UserView>('me'))!.id != 1 ||
        await owner.nazo.get<User>('me') != null) throw 'scoped model';
    await owner.nazo.dispose();
    try {
      await closing.setMany([
        ('before', user),
        ('last', Values(true, const [], CloseDuringEncode(closing), const {})),
      ]);
      throw 'committed after close';
    } on StateError {
      await closing.close();
    }
    await verify(db);
  }
}
''');
    final result = await Process.run('dart', ['run', script.path]);
    expect(result.exitCode, 0, reason: '${result.stdout}\n${result.stderr}');
  }, timeout: const Timeout(Duration(minutes: 2)));

  test(
    'reports unsupported types and fields missing from the constructor',
    () async {
      final input = File('${app.path}/models.dart');
      for (final (fields, problem) in [
        ('final Set<int> ids; User(this.ids);', 'User.ids'),
        ('final bool admin = false;', 'admin'),
        ('final Map<int, String> data; User(this.data);', 'User.data'),
      ]) {
        input.writeAsStringSync('''
import 'package:nazo_state/nazo_state.dart';
@NazoModel()
class User { $fields }
''');
        await expectLater(
          generate(input.path),
          throwsA(
            isA<FormatException>().having(
              (e) => e.message,
              'field',
              contains(problem),
            ),
          ),
        );
        expect(File('${app.path}/models.nazo.dart').existsSync(), isFalse);
      }
    },
  );
}
