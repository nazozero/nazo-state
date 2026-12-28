import 'dart:io';

import 'package:nazo_state_generator/src/generate.dart';

Future<void> main(List<String> args) async {
  if (args.length > 1 || (args.isNotEmpty && !args.single.endsWith('.dart'))) {
    stderr.writeln('Run dart run nazo_state_generator [lib/models.dart]');
    exitCode = 64;
    return;
  }
  try {
    final output = await generate(args.singleOrNull ?? 'lib/models.dart');
    stdout.writeln('Generated ${output.path}');
  } on FormatException catch (error) {
    stderr.writeln(error.message);
    exitCode = 1;
  } on FileSystemException catch (error) {
    stderr.writeln(error);
    exitCode = 1;
  }
}
