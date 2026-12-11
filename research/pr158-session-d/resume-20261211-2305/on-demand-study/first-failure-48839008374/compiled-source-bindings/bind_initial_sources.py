#!/usr/bin/env python3
"""Compare every streamed original common source to frozen native Git, without running it."""
import argparse
import ast
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import subprocess
import tomllib

from demand_source import NATIVE_PROFILE, SOURCE_PAIR, STUDY_HEAD, file_identity

BASE = '7b434a55b2d6718453ed5857234efed7c9eda8cb'
BASE_TREE = 'a3c943e2e5a95b24196718f14f611f824f8caddf'
ORACLES = ['crates/nazo-state-server/tests/' + name for name in (
    'lua_runtime.rs', 'protocol/mod.rs', 'protocol/script_cache_contract.rs',
    'support/cache_contract.rs', 'support/cache_embedded.rs', 'support/directory.rs', 'tcp.rs')]
PRODUCTION = {'crates/nazo-state-server/src/' + name for name in (
    'lib.rs', 'reactor.rs', 'script.rs', 'script/library.rs', 'script/work.rs', 'shutdown.rs')}
PRIVATE = {'crates/nazo-state-server/src/' + name for name in (
    'script/library_resource_tests.rs', 'script/work/resource_tests.rs', 'script/work_tests.rs')}
PRIVATE_SHA = 'feb44f2c01d0d6fb1949f7381dc7dc61c027fce853d14a07e6b9c33949b95fba'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--inspection', type=Path, required=True)
    parser.add_argument('--repository', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    root = args.inspection / 'demand-failure-inspection'
    evidence = root / 'unpacked/demand-performance-evidence'
    manifest = json.loads((evidence / 'manifest.json').read_text())
    index = {row['path']: row for line in (root / 'archive-members.jsonl').read_text().splitlines()
        if (row := json.loads(line))}
    findings, bindings, checks = [], {}, 0

    def check(ok, label):
        nonlocal checks
        checks += 1
        if not ok:
            findings.append(label)

    def git(*argv):
        return subprocess.check_output(['git', '-C', str(args.repository), *argv])

    def blob(commit, path):
        return git('show', commit + ':' + path)

    for name, expected in manifest['common_files'].items():
        actual = index.get('demand-performance-evidence/common/' + name)
        check(actual is not None and actual.get('fully_hashed') is True and actual.get('sha256') == expected,
            'actual retained common member differs: ' + name)
        if name == 'private-correctness.json':
            raw = (evidence / 'private-correctness-receipt.json').read_bytes()
            origin = 'frozen independently audited original private receipt'
            check(expected == PRIVATE_SHA, 'raw private receipt differs from frozen original')
        elif name == 'rustc-wrapper.py':
            parent = blob(STUDY_HEAD, 'tools/redis_compat/lua_remote_ci.py').decode()
            values = [ast.literal_eval(node.value) for node in ast.parse(parent).body if isinstance(node, ast.Assign)
                and any(isinstance(target, ast.Name) and target.id == 'RUSTC_WRAPPER' for target in node.targets)]
            check(len(values) == 1 and isinstance(values[0], str), 'wrapper AST constant ambiguous')
            raw = values[0].encode()
            origin = 'tools/redis_compat/lua_remote_ci.py:RUSTC_WRAPPER AST literal'
        else:
            origin = ('crates/nazo-state-server/examples/' if name.endswith('.rs') else 'tools/redis_compat/') + name
            raw = blob(STUDY_HEAD, origin)
        check(hashlib.sha256(raw).hexdigest() == expected and len(raw) == actual['bytes'],
            'actual common bytes differ from native origin: ' + name)
        bindings[name] = {'origin': origin, 'bytes': len(raw), 'sha256': expected}
    check(len(bindings) == 220, 'original common inventory differs')

    base_tree = git('rev-parse', BASE + '^{tree}').decode().strip()
    check(base_tree == BASE_TREE, 'production base tree differs')
    base_changes = git('diff', '--name-only', BASE, SOURCE_PAIR['parent'][0]).decode().splitlines()
    common_allowed = set(ORACLES) | {'docs/convergence/source-manifest.json',
        'docs/convergence/lua-on-demand-common-oracle.json', 'docs/convergence/lua-on-demand-common-oracle.md'}
    check(set(base_changes) <= common_allowed, 'common public oracle tree changed a production source')
    candidate_changes = git('diff', '--name-only', SOURCE_PAIR['parent'][0], SOURCE_PAIR['candidate'][0]).decode().splitlines()
    other_allowed = {'.github/workflows/d-on-demand-resource-correctness.yml', 'docs/convergence/source-manifest.json'}
    check(PRODUCTION <= set(candidate_changes), 'candidate production leaf inventory missing')
    check(all(name in PRODUCTION | PRIVATE | other_allowed or name.startswith((
        'docs/convergence/lua-on-demand-', 'tools/redis_compat/on_demand_gate/')) for name in candidate_changes),
        'candidate has an unexpected source mutation')
    diff = git('diff', '--binary', SOURCE_PAIR['parent'][0], SOURCE_PAIR['candidate'][0])
    check(hashlib.sha256(diff).hexdigest() == manifest['candidate_diff_sha256'], 'actual frozen candidate diff digest differs')

    profiles, shared = {}, {}
    for role, (commit, tree) in SOURCE_PAIR.items():
        check(git('rev-parse', commit + '^{tree}').decode().strip() == tree, 'native product tree differs: ' + role)
        cargo = tomllib.loads(blob(commit, 'Cargo.toml').decode())
        check(cargo['profile']['release'] == NATIVE_PROFILE, 'native source release profile differs: ' + role)
        server = tomllib.loads(blob(commit, 'crates/nazo-state-server/Cargo.toml').decode())
        check(sorted(set(server['features']['default']) | {'default'}) == manifest['protocol']['build']['expected_features']['nazo-state-server'],
            'native default public feature set differs: ' + role)
        profiles[role] = {'release': cargo['profile']['release'], 'public_defaults': server['features']['default']}
        identity = manifest['builds'][role]
        for name, value in identity['common_driver_sources'].items():
            check(name in bindings and bindings[name]['sha256'] == value, 'driver common source differs: ' + role + '/' + name)
        check(identity['actual_features'] == manifest['protocol']['build']['expected_features'], 'recorded feature closure differs: ' + role)
    for name in ['Cargo.toml', 'Cargo.lock', 'crates/nazo-state-server/Cargo.toml', *ORACLES]:
        parent = blob(SOURCE_PAIR['parent'][0], name)
        candidate = blob(SOURCE_PAIR['candidate'][0], name)
        check(parent == candidate, 'common source is not identical across arms: ' + name)
        shared[name] = {'bytes': len(parent), 'sha256': hashlib.sha256(parent).hexdigest()}

    result = {'schema': 'pr158.demand-initial-native-source-bindings.v1', 'status': 'verified-source-byte-bindings' if not findings else 'failed',
        'findings': findings, 'checks': checks, 'checked_utc': datetime.now(timezone.utc).isoformat(),
        'study_head': STUDY_HEAD, 'source_conclusion': 'failure', 'source_run': 48839008374,
        'auditor_sha256': file_identity(Path(__file__))['sha256'], 'manifest': file_identity(evidence / 'manifest.json'),
        'member_index': file_identity(root / 'archive-members.jsonl'), 'common_sources': bindings,
        'common_sources_count': len(bindings), 'source_pair': SOURCE_PAIR, 'native_release_profiles': profiles,
        'identical_public_and_cargo_sources': shared, 'base_to_common_changed_paths': base_changes,
        'parent_to_candidate_changed_paths': candidate_changes, 'candidate_diff_sha256': hashlib.sha256(diff).hexdigest(),
        'limits': ['Common member byte hashes are from the frozen isolated inspector, independently compared here to actual native Git bytes.',
            'Product compile feature/profile assertions copied in identity are not a substitute for reading raw Cargo/rustc streams.',
            'This partial-source binding makes no claim that the failed performance panel or the unread public stdout passed independent acceptance.']}
    args.output.mkdir(exist_ok=True, parents=True)
    (args.output / 'native-source-bindings.json').write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
    print(json.dumps({key: result[key] for key in ('status', 'checks', 'findings', 'common_sources_count')}))
    return 0 if not findings else 1


if __name__ == '__main__':
    raise SystemExit(main())
