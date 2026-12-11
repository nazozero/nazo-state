"""Exact compiler_argv from independent TS auditor18651; no product execution."""
import json
from pathlib import PurePosixPath
import posixpath

def check(value,message):
    if not value:raise AssertionError(message)

def compiler_argv(value, state, features, source_path, target_path, cargo_source=None):
    argv, cfg, options = value['argv'], [], []
    for index, item in enumerate(argv):
        if item == '-C': options.append(argv[index + 1])
        elif item.startswith('-C') and len(item) > 2: options.append(item[2:])
        elif item == '--cfg': cfg.append(argv[index + 1])
    effective = dict(item.split('=', 1) for item in options if '=' in item)
    check(all(effective.get(key) == wanted for key, wanted in
              {'opt-level': '3', 'lto': 'thin', 'codegen-units': '1', 'debuginfo': '1'}.items()),
          'actual last effective O3 thin debug1 CGU1')
    actual_features = {json.loads(item[len('feature='):]) for item in cfg if item.startswith('feature=')}
    check(actual_features == set(features.split(',')) and argv[0] == state['expected_rustc']['path'],
          'actual pinned rustc and complete feature cfg union')
    source_args = [item for item in argv[1:] if item.endswith('.rs')]
    check(len(source_args) == 1 and PurePosixPath(value['cwd']).is_absolute(), 'one actual Rust crate source argument')
    source = posixpath.normpath(posixpath.join(value['cwd'], source_args[0]))
    expected_source = str(PurePosixPath(source_path) / 'crates/nazo-state-server/src/lib.rs')
    check(source == expected_source and (cargo_source is None or cargo_source == source),
          'actual rustc input resolves to original source and, when emitted, exact Cargo target.src_path')
    env = value['environment']
    check(env['CARGO_TARGET_DIR'] == target_path and not any(key.startswith('CARGO_PROFILE_') or key in
          ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER') for key in env), 'no hidden compiler/profile override')
    return {'codegen_options': options, 'cfg': cfg, 'effective': effective, 'source_argument': source_args[0],
            'resolved_source': source, 'cwd': value['cwd'], 'cargo_source_bound': cargo_source is not None}
