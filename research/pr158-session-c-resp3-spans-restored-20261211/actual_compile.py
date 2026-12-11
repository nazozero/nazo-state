"""Require retained actual Cargo artifact fields and explicit rustc arguments.

This verifier executes no compiler and does not replace missing arguments with
declared build intentions. Missing or ambiguous evidence rejects the run.
"""
import hashlib
import json
from pathlib import Path
import shlex

CORE = ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'search', 'timeseries', 'vector']
SERVICE = ['default', 'probabilistic', 'sentinel', 'timeseries', 'vector']
PROFILE = dict(opt_level='3', debuginfo=0, debug_assertions=False, overflow_checks=False, test=False)


def require(ok, message):
    if not ok:
        raise ValueError('actual compiler evidence: ' + message)


def values(argv, flag):
    found = []
    for index, word in enumerate(argv):
        if word == flag:
            require(index+1 < len(argv), 'truncated ' + flag)
            found.append(argv[index+1])
        elif word.startswith(flag+'='):
            found.append(word[len(flag)+1:])
    return found


def codegen(argv):
    result = {}
    for index, word in enumerate(argv):
        if word == '-C':
            require(index+1 < len(argv), 'truncated -C')
            option = argv[index+1]
        elif word.startswith('-C') and len(word) > 2:
            option = word[2:]
        else:
            continue
        key, separator, value = option.partition('=')
        require(separator and key not in result, 'missing/duplicate codegen argument ' + key)
        result[key] = value
    return result


def verify(directory, output, expected_rustc):
    directory, output = Path(directory), Path(output)
    require(not output.exists(), 'refuse overwriting an earlier compiler verification')
    raw_log, raw_cargo = (directory/'build.log').read_bytes(), (directory/'build.jsonl').read_bytes()
    manifest = json.loads((directory/'manifest.json').read_text())
    require(manifest['command'].count('-vv') == 1, 'reviewed builder must retain exactly one -vv')
    actual_artifacts = []
    for line in raw_cargo.decode().splitlines():
        try:
            item = json.loads(line)
        except ValueError:
            continue
        if item.get('reason') == 'compiler-artifact' and item['target']['name'] in ('nazo_state', 'nazo_state_server', 'nazo-state-server'):
            actual_artifacts.append(item)
    require(actual_artifacts == manifest['artifacts'], 'raw Cargo product artifacts differ from builder manifest')
    observed = {}
    for line in raw_log.decode().splitlines():
        marker = 'Running `'
        if marker not in line or not line.rstrip().endswith('`'):
            continue
        words = shlex.split(line.split(marker, 1)[1].rstrip()[:-1])
        positions = [index for index, word in enumerate(words) if '=' not in word and Path(word).name == 'rustc']
        if len(positions) != 1:
            continue
        argv = words[positions[0]:]
        names = values(argv, '--crate-name')
        if names not in (['nazo_state'], ['nazo_state_server']):
            continue
        kinds = values(argv, '--crate-type')
        require(len(kinds) == 1 and kinds[0] in ('lib', 'bin'), 'unexpected product crate kind')
        key = names[0] + '/' + kinds[0]
        require(key not in observed, 'duplicate actual product invocation ' + key)
        require(Path(argv[0]).resolve() == Path(expected_rustc).resolve(), key + ' compiler path differs from the frozen compiler')
        options = codegen(argv)
        for option, wanted in [('opt-level', '3'), ('lto', 'off'), ('codegen-units', '128')]:
            require(options.get(option) == wanted, key + ' must explicitly contain -C ' + option + '=' + wanted)
        if 'debuginfo' in options:
            require(options['debuginfo'] == '0', key + ' unexpected debuginfo')
        for flag in ('debug-assertions', 'overflow-checks'):
            if flag in options:
                require(options[flag] in ('off', 'no', 'false'), key + ' unexpectedly enables ' + flag)
        features = sorted(cfg[9:-1] for cfg in values(argv, '--cfg') if cfg.startswith('feature="') and cfg.endswith('"'))
        require(features == (CORE if key == 'nazo_state/lib' else SERVICE), key + ' actual feature set differs')
        sources = [word for word in argv[1:] if word.endswith('.rs') and not word.startswith('-')]
        require(len(sources) == 1, key + ' missing or ambiguous source argument')
        path = Path(sources[0])
        source = path if path.is_absolute() else Path(manifest['repo'])/path
        artifact_name = 'nazo-state-server' if key.endswith('/bin') else names[0]
        artifacts = [item for item in actual_artifacts if item['target']['name'] == artifact_name]
        require(len(artifacts) == 1, key + ' missing or ambiguous Cargo artifact')
        artifact = artifacts[0]
        require(artifact['profile'] == PROFILE and artifact['fresh'] is False, key + ' Cargo profile/freshness differs')
        require(artifact['features'] == features, key + ' Cargo/rustc feature disagreement')
        require(str(source.resolve()) == artifact['target']['src_path'], key + ' actual source differs from Cargo')
        observed[key] = dict(argv=argv, rustc_path=argv[0], source=str(source), codegen=options,
                             features=features, cargo_target=artifact['target'], cargo_profile=artifact['profile'],
                             original_line=line, original_line_sha256=hashlib.sha256(line.encode()).hexdigest())
    require(set(observed) == {'nazo_state/lib', 'nazo_state_server/lib', 'nazo_state_server/bin'},
            'missing one or more of the three actual product compiler invocations')
    result = dict(schema='session-c-actual-compiler-restored-v1', complete=True, calls=observed,
                  build_log_sha256=hashlib.sha256(raw_log).hexdigest(),
                  build_jsonl_sha256=hashlib.sha256(raw_cargo).hexdigest(),
                  manifest_sha256=hashlib.sha256((directory/'manifest.json').read_bytes()).hexdigest(),
                  expected_rustc=str(expected_rustc),
                  proof_scope='explicit actual rustc O3/LTO-off/CGU128 and features/source/compiler path agree with actual Cargo profile/artifact fields')
    output.write_text(json.dumps(result, indent=2)+'\n')
    return result
