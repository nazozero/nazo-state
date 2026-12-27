import 'dart:io';

import 'package:ffigen/ffigen.dart';

Future<void> main() async {
  final root = Platform.script.resolve('../');
  final header = root.resolve('.dart_tool/nazo_state.h');
  final result = await Process.run('cbindgen', [
    '--lang',
    'c',
    root.resolve('native/src/lib.rs').toFilePath(),
    '--output',
    header.toFilePath(),
  ]);
  if (result.exitCode != 0) throw StateError(result.stderr.toString());

  await FfiGenerator(
    input: Input(entryPoints: [header], include: (uri) => uri == header),
    output: Output(
      style: const NativeExternalBindings(
        assetId: 'package:nazo_state/src/native.dart',
      ),
      dart: DartOutput(path: root.resolve('lib/src/bindings.g.dart')),
    ),
    visitors: [
      Visitor(
        func: (f) {
          f.isIncluded = f.name.startsWith('nazo_');
          f.exposeSymbolAddress = f.name == 'nazo_drop';
        },
      ),
    ],
  ).generate();
}
