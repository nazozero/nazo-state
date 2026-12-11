#!/usr/bin/env python3
"""Prove the local completion counter's exact source delta; run no product."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess


BASE = '1267f6822fb2c9bfd1eaec2fa6718b7966be413a'
REACTOR = 'crates/nazo-state-server/src/reactor.rs'


def sha(data):
    return hashlib.sha256(data).hexdigest()


def once(text, before, after):
    if text.count(before) != 1:
        raise RuntimeError(f'expected exactly one source anchor: {before!r}')
    return text.replace(before, after, 1)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]

    def original(path):
        return subprocess.check_output(['git', 'show', f'{BASE}:{path}'], cwd=root)

    before = original(REACTOR)
    expected = once(
        before,
        b'    let script_completions = std::sync::Arc::<script::work::Completions>::default();\n',
        b'    let script_completions = std::sync::Arc::<script::work::Completions>::default();\n'
        b'    let mut script_pending = 0usize;\n',
    )
    expected = once(
        expected,
        b'        for finished in script_completions.take() {\n',
        b'        let completed = if script_pending == 0 {\n'
        b'            Vec::new()\n'
        b'        } else {\n'
        b'            script_completions.take()\n'
        b'        };\n'
        b'        for finished in completed {\n'
        b'            script_pending -= 1;\n',
    )
    expected = once(
        expected,
        b'                    // Dispatch returns the rejected socket, permit and claim.\n'
        b'                    // Keep unrelated peers alive and reuse the vacated slot.\n'
        b'                    free.push(index);\n'
        b'                }\n',
        b'                    // Dispatch returns the rejected socket, permit and claim.\n'
        b'                    // Keep unrelated peers alive and reuse the vacated slot.\n'
        b'                    free.push(index);\n'
        b'                } else {\n'
        b'                    script_pending += 1;\n'
        b'                }\n',
    )
    current = (root / REACTOR).read_bytes()
    if current != expected:
        raise RuntimeError('reactor differs from the three declared local-counter edits')

    changed = subprocess.check_output(
        ['git', 'diff', '--name-only', BASE, '--', 'src', 'crates', 'Cargo.toml', 'Cargo.lock'],
        cwd=root, text=True,
    ).splitlines()
    product = [path for path in changed if path.startswith('src/') or '/src/' in path
               or path.endswith(('Cargo.toml', 'Cargo.lock'))]
    if product != [REACTOR]:
        raise RuntimeError(f'unexpected tracked product changes: {product}')
    untracked = subprocess.check_output(
        ['git', 'ls-files', '--others', '--exclude-standard'], cwd=root, text=True,
    ).splitlines()
    if any(path.startswith('src/') or '/src/' in path or path.endswith(('Cargo.toml', 'Cargo.lock'))
           for path in untracked):
        raise RuntimeError('an untracked product source would bypass the declared diff')

    protected = {}
    for path in (
        'crates/nazo-state-server/src/script/work.rs',
        'crates/nazo-state-server/src/script/work_tests.rs',
        'crates/nazo-state-server/src/session.rs',
        'crates/nazo-state-server/src/admission.rs',
        'crates/nazo-state-server/src/lib.rs',
        'crates/nazo-state-server/src/replication/follower.rs',
        'crates/nazo-state-server/src/engine.rs',
        'crates/nazo-state-server/Cargo.toml',
        'Cargo.toml',
        'Cargo.lock',
    ):
        data = (root / path).read_bytes()
        if data != original(path):
            raise RuntimeError(f'protected runtime source changed: {path}')
        protected[path] = {'bytes': len(data), 'sha256': sha(data)}

    oracles = {}
    for path in (
        'crates/nazo-state-server/tests/protocol/lua_completions.rs',
        'crates/nazo-state-server/tests/lua_runtime.rs',
        'crates/nazo-state-server/tests/protocol/mod.rs',
    ):
        data = (root / path).read_bytes()
        oracles[path] = {'bytes': len(data), 'sha256': sha(data)}

    report = {
        'passed': True,
        'base': BASE,
        'kind': 'static source proof; no compiled or runtime observation',
        'reactor': {'base_sha256': sha(before), 'candidate_sha256': sha(current),
                    'candidate_bytes': len(current), 'exact_edit_groups': 3},
        'unchanged_runtime': protected,
        'public_oracles': oracles,
        'contract': {
            'increment': 'only after this reactor successfully dispatches an owned connection',
            'decrement': 'first statement for every returned Finished, before all result/registration branches',
            'empty': 'zero skips take; positive count retains the exact original mutex queue',
            'ownership': 'the scalar owns no socket, Permit, Task or Finished',
            'initialization': 'original queue and worker creation remain byte-identical',
        },
        'not_observed': ['runtime pending values', 'completion batch size', 'machine-code stack size',
                         'compiled features', 'throughput', 'P99', 'CPU', 'RSS/PSS'],
    }
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(report, indent=2, sort_keys=True) + '\n')
    print(json.dumps({'passed': True, 'unchanged_runtime_files': len(protected),
                      'exact_edit_groups': 3, 'runtime_executed': False}))


if __name__ == '__main__':
    main()
