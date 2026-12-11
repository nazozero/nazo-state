#!/usr/bin/env python3
"""Run the original private bounded-dump tests without changing product sources."""
import argparse
from collections import Counter
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tomllib


EXPECTED = {
    'bounded_dump_tests::bounded_dump_bytes_outlive_the_producer_and_bind_each_new_environment',
    'bounded_dump_tests::bounded_dump_declines_optional_cost_without_clearing_or_tripping_the_budget',
    'bounded_dump_tests::bounded_dump_restores_the_stack_heap_and_root_after_errors_and_host_unwind',
}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    here = Path(__file__).resolve().parent
    mini = output / 'mini'
    mini.mkdir()
    template = (here / 'lua_runtime_oracle.toml.in').read_text()
    (mini / 'Cargo.toml').write_text(template.replace('@SOURCE@', json.dumps(str(source))[1:-1]))
    (mini / 'Cargo.lock').write_bytes((here / 'lua_runtime_oracle.lock').read_bytes())
    original_lock = tomllib.loads((source / 'Cargo.lock').read_text())
    subset_lock = tomllib.loads((mini / 'Cargo.lock').read_text())
    locked = {(p['name'], p['version'], p.get('source'), p.get('checksum')) for p in original_lock['package']}
    for package in subset_lock['package']:
        if package.get('source'):
            identity = (package['name'], package['version'], package.get('source'), package.get('checksum'))
            if identity not in locked:
                raise RuntimeError(f'unit fixture registry dependency is not in product lock: {identity}')
    sources = {str(p.relative_to(source)): digest(p)
               for p in (source / 'crates/nazo-lua-runtime/src').rglob('*.rs')}
    receipt = {'schema': 'pr158.lua-runtime-private-oracle.v1',
               'started': datetime.now(timezone.utc).isoformat(), 'passed': False,
               'source_commit': subprocess.check_output(['git', '-C', str(source), 'rev-parse', 'HEAD'], text=True).strip(),
               'source_tree': subprocess.check_output(['git', '-C', str(source), 'rev-parse', 'HEAD^{tree}'], text=True).strip(),
               'runtime_sources': sources, 'product_lock_sha256': digest(source / 'Cargo.lock'),
               'fixture_lock_sha256': digest(mini / 'Cargo.lock'), 'expected_tests': sorted(EXPECTED),
               'scope': 'original runtime lib.rs and private tests; coroutine/debug only; no other unit test execution claimed'}
    receipt_path = output / 'receipt.json'
    receipt_path.write_text(json.dumps(receipt, indent=2) + '\n')
    env = os.environ.copy()
    settings = dict(CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0', CARGO_PROFILE_RELEASE_OPT_LEVEL='3',
                    CARGO_PROFILE_RELEASE_LTO='off', CARGO_PROFILE_RELEASE_DEBUG='0',
                    CARGO_PROFILE_RELEASE_CODEGEN_UNITS='128', CARGO_TARGET_DIR=str(output.parent / 'bounded-dump-target'))
    env.update(settings)
    common = ['cargo', '+1.100.0']
    command = common + ['test', '--manifest-path', str(mini / 'Cargo.toml'), '--locked', '--release',
                        '--no-default-features', '--features', 'coroutine,debug', '--lib',
                        'bounded_dump_tests::', '--', '--test-threads=1', '--color=never']
    receipt['command'] = command
    receipt['environment'] = settings
    try:
        metadata_command = common + ['metadata', '--manifest-path', str(mini / 'Cargo.toml'), '--locked',
                                      '--no-default-features', '--features', 'coroutine,debug', '--format-version', '1']
        metadata = json.loads(subprocess.check_output(metadata_command, env=env, text=True))
        (output / 'metadata.json').write_text(json.dumps(metadata, indent=2) + '\n')
        packages = {p['id']: p['name'] for p in metadata['packages']}
        active = {packages[n['id']]: n['features'] for n in metadata['resolve']['nodes']}
        receipt['actual_features'] = active
        for package in ('omnilua', 'lua-stdlib'):
            if set(active[package]) != {'coroutine', 'debug'}:
                raise RuntimeError(f'unexpected {package} features: {active[package]}')
        with (output / 'tests.log').open('w') as log:
            result = subprocess.run(command, env=env, stdout=log, stderr=subprocess.STDOUT, text=True)
        text = (output / 'tests.log').read_text()
        print(text, flush=True)
        results = re.findall(r'^test (.+?) \.\.\. (ok|FAILED|ignored)\s*$', text, re.MULTILINE)
        receipt.update(exit_code=result.returncode, observed=results, log_sha256=digest(output / 'tests.log'))
        if result.returncode or Counter(name for name, _ in results) != Counter(EXPECTED) or any(status != 'ok' for _, status in results):
            raise RuntimeError('the exact three bounded-dump tests did not all pass')
        if any(digest(source / path) != expected for path, expected in sources.items()):
            raise RuntimeError('runtime source changed during the gate')
        receipt.update(passed=True, sources_unchanged=True)
        return 0
    except BaseException as error:
        receipt['error'] = repr(error)
        raise
    finally:
        receipt['finished'] = datetime.now(timezone.utc).isoformat()
        receipt_path.write_text(json.dumps(receipt, indent=2) + '\n')


if __name__ == '__main__':
    raise SystemExit(main())
