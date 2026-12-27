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
    await generate('${app.path}/models.dart');
    await generate('${app.path}/address.dart');
    final script = File('${app.path}/main.dart')
      ..writeAsStringSync(r'''
import 'address.nazo.dart' as address;
import 'app.dart';
import 'models.nazo.dart' as models;

Future<void> main() => verify([...models.nazoAdapters, ...address.nazoAdapters]);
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
