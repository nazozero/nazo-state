import 'package:nazo_state/nazo_state.dart';

Future<void> main() async {
  final db = await NazoState.open();
  try {
    await db.set('draft', 'Hello Flutter');
    String? draft = await db.get('draft');
    print(draft);

    await db.transaction((tx) async {
      final edits = await tx.get<int>('edits') ?? 0;
      tx.set('edits', edits + 1);
      tx.set('published', (await tx.get<String>('draft'))!);
    });
    print(await db.get<String>('published'));
  } finally {
    await db.close();
  }
}
