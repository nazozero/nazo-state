import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';
import 'package:native_toolchain_rust/native_toolchain_rust.dart';

void main(List<String> args) => build(args, (input, output) async {
  if (!input.config.buildCodeAssets) return;
  final vector =
      input.userDefines['vector'] == true &&
      input.config.code.targetArchitecture != Architecture.arm;
  await RustBuilder(
    assetName: 'src/native.dart',
    features: [
      if (vector) 'vector',
      if (input.userDefines['search'] == true) 'search',
    ],
  ).run(input: input, output: output);
});
