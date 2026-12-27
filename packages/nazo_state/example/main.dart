import 'dart:convert';

import 'package:nazo_state/nazo_state.dart';

Future<void> main() async {
  final db = await NazoState.open();
  try {
    final key = utf8.encode('draft');
    await db.set(key, utf8.encode('Hello Flutter'));
    final value = await db.get(key);
    if (value != null) print(utf8.decode(value));
  } finally {
    await db.close();
  }
}
