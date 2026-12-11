"""Labelled synthetic schemas for the compiler-evidence checker; never compile."""
import copy
import json
from pathlib import Path
import shlex

import actual_compile


def fixture(directory):
    directory.mkdir(parents=True, exist_ok=False)
    repo = directory/'synthetic-repository-not-a-build'
    compiler = '/synthetic-not-executable/rustc'
    artifacts, commands = [], []
    for crate, kind, name, relative, features in [
        ('nazo_state', 'lib', 'nazo_state', 'src/lib.rs', actual_compile.CORE),
        ('nazo_state_server', 'lib', 'nazo_state_server', 'crates/nazo-state-server/src/lib.rs', actual_compile.SERVICE),
        ('nazo_state_server', 'bin', 'nazo-state-server', 'crates/nazo-state-server/src/main.rs', actual_compile.SERVICE),
    ]:
        artifacts.append(dict(reason='compiler-artifact',
            target=dict(name=name, kind=[kind], crate_types=[kind], src_path=str(repo/relative)),
            features=list(features), profile=dict(actual_compile.PROFILE), fresh=False))
        argv = [compiler, '--crate-name', crate, '--crate-type', kind,
                '-C', 'opt-level=3', '-C', 'lto=off', '-C', 'codegen-units=128']
        for feature in features:
            argv += ['--cfg', f'feature="{feature}"']
        argv += [str(repo/relative)]
        commands.append(argv)
    manifest = dict(repo=str(repo), command=['/synthetic-not-executable/cargo', 'build', '-vv'],
                    artifacts=copy.deepcopy(artifacts), synthetic_fixture=True)
    return compiler, manifest, artifacts, commands


def validate(output):
    output = Path(output)
    output.mkdir(parents=True, exist_ok=False)
    names = ['positive', 'missing-lto', 'wrong-cgu', 'missing-feature', 'wrong-cargo-profile',
             'wrong-source', 'fresh-artifact', 'duplicate-rustc', 'raw-cargo-disagreement', 'wrong-compiler']
    records = []
    for name in names:
        directory = output/name
        compiler, manifest, artifacts, commands = fixture(directory)
        if name == 'missing-lto':
            index = commands[0].index('lto=off')
            del commands[0][index-1:index+1]
        elif name == 'wrong-cgu':
            commands[0][commands[0].index('codegen-units=128')] = 'codegen-units=64'
        elif name == 'missing-feature':
            index = commands[0].index('feature="key-watch"')
            del commands[0][index-1:index+1]
        elif name == 'wrong-cargo-profile':
            artifacts[0]['profile']['opt_level'] = '2'
            manifest['artifacts'][0]['profile']['opt_level'] = '2'
        elif name == 'wrong-source':
            commands[0][-1] = str(directory/'wrong.rs')
        elif name == 'fresh-artifact':
            artifacts[0]['fresh'] = manifest['artifacts'][0]['fresh'] = True
        elif name == 'duplicate-rustc':
            commands.append(list(commands[0]))
        elif name == 'raw-cargo-disagreement':
            artifacts[0]['extra_synthetic_field'] = 'not present in manifest'
        elif name == 'wrong-compiler':
            commands[0][0] = '/different-synthetic-compiler/rustc'
        (directory/'SYNTHETIC.txt').write_text('Generated checker schema only. No compiler, product or subprocess was executed.\n')
        (directory/'manifest.json').write_text(json.dumps(manifest, indent=2)+'\n')
        (directory/'build.jsonl').write_text(''.join(json.dumps(row)+'\n' for row in artifacts))
        # An env RUSTC=... token must not be confused with the actual executable.
        (directory/'build.log').write_text(''.join('Running `' + shlex.join(['RUSTC='+compiler, *argv]) + '`\n' for argv in commands))
        try:
            proof = actual_compile.verify(directory, directory/'SYNTHETIC-not-a-build-proof.json', compiler)
        except ValueError as error:
            if name == 'positive':
                raise
            records.append(dict(name=name, accepted=False, expected_rejection=True, error=str(error)))
        else:
            if name != 'positive':
                raise AssertionError('negative synthetic schema accepted: '+name)
            assert proof['complete']
            records.append(dict(name=name, accepted=True, synthetic_only=True))
    report = dict(schema='synthetic-compiler-checker-validation-restored-v1',
                  complete=True, compiler_executed=False, product_executed=False,
                  positive_cases=1, negative_cases=9, cases=records,
                  additional_negative_reason='new restored verifier also binds actual rustc path to the frozen compiler identity')
    (output/'result.json').write_text(json.dumps(report, indent=2)+'\n')
    return report
