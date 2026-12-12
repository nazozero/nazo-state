#!/usr/bin/env python3
"""Prepare only reviewed source, an additive workflow and a private-tree spec."""
import argparse
import ast
import copy
import hashlib
import json
import os
from pathlib import Path
import subprocess

HERE = Path(__file__).resolve().parent
NORMAL = '0030ed83d44f147963fa3fa2c663ad7f94fbe662'
NORMAL_TREE = '9a54b5a68b849a7865b3a592bcf8860d4b03f48c'
OLD_PREFIX = 'tools/research/pr158_timeseries_native_r6_service_build_r1'
OLD_WORKFLOW = 'pr158-timeseries-native-r6-service-artifacts-r1.yml'
PREFIX = 'tools/research/pr158_timeseries_embedded_memory_r1'
WORKFLOW = 'pr158-timeseries-embedded-memory-artifacts-r1.yml'
BRANCH = 'research/pr158-timeseries-embedded-memory-artifacts-r1'
PAIR = {'parent': ['c776ac89d4a645539c3fa47358a83733aeb9d73c', 'a3f328bb3c94eb1d1337841874361bf4d675f60d'],
        'native': ['ec86cb65ba8d9733c42106495a9ace0e43ab317e', 'd318b840bc25ed1d5470937a35405b0c2b89e083']}


def encoded(value):
    return (json.dumps(value, indent=2, sort_keys=True) + '\n').encode()


def pin(body):
    return dict(bytes=len(body), sha256=hashlib.sha256(body).hexdigest())


def write(name, value):
    (HERE / name).write_bytes(encoded(value))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--workspace', type=Path, required=True)
    parser.add_argument('--repo', type=Path, required=True)
    args = parser.parse_args()
    workspace, repo = args.workspace.resolve(), args.repo.resolve()
    os.sched_setaffinity(0, {8})
    environment = dict(os.environ, GIT_NO_LAZY_FETCH='1')

    def git(*argv, data=None):
        return subprocess.check_output(['git', '-C', str(repo), *argv], input=data,
                                       env=environment, timeout=60)

    assert git('rev-parse', NORMAL + '^{tree}').decode().strip() == NORMAL_TREE
    for commit, tree in PAIR.values():
        assert git('rev-parse', commit + '^{tree}').decode().strip() == tree
    native_header = git('cat-file', '-p', PAIR['native'][0]).split(b'\n\n', 1)[0].splitlines()
    assert [line.split()[1].decode() for line in native_header if line.startswith(b'parent ')] == [PAIR['parent'][0]]
    old_index = json.loads((workspace / 'ts-native-c776-normal-kit/source-index.json').read_text())
    references = {}
    for row in [*old_index['files'], *old_index['publication_extras']]:
        path = row['deploy_path']
        body = git('show', NORMAL + ':' + path)
        assert pin(body) == {key: row[key] for key in ('bytes', 'sha256')}
        entry = git('ls-tree', NORMAL, '--', path).decode().rstrip('\n')
        assert entry == row['git_mode'] + ' blob ' + row['git_blob'] + '\t' + path
        references[path] = dict(pin(body), git_blob=row['git_blob'], mode=row['git_mode'])
    write('normal-reference-pins.json', dict(helper=[NORMAL, NORMAL_TREE], files=references,
        original_helper_bodies_changed=0, original_six_elf_contract_unchanged=True,
        old_package_index=pin((workspace / 'ts-native-c776-normal-kit/source-index.json').read_bytes())))

    original = git('show', NORMAL + ':.github/workflows/' + OLD_WORKFLOW)
    old = json.loads(original)
    workflow = copy.deepcopy(old)
    workflow['name'] = 'PR158 embedded remote TimeSeries Memory: normal linked driver r1'
    workflow['concurrency']['group'] = 'pr158-timeseries-embedded-memory-artifacts-r1'
    workflow['on']['push']['branches'] = [BRANCH]
    steps = workflow['jobs']['build']['steps']
    steps[0]['with']['ref'] = NORMAL
    steps.insert(0, dict(name='Checkout reviewed embedded addition', uses='actions/checkout@v4',
        **{'with': dict(path='addon', ref='${{ github.sha }}', **{'persist-credentials': False})}))
    steps.append(dict(name='Link one new public embedded TS driver against original normal closure',
        id='embedded_link', run='python3 addon/' + PREFIX + '/link_driver.py --repo source --normal-harness harness '
        "--normal-output artifact-${{ matrix.role }} --addon addon --output embedded-${{ matrix.role }} "
        "--role '${{ matrix.role }}' --expected-helper-head '${{ github.sha }}'"))
    steps.append(dict(name='Retain embedded addition and failures', uses='actions/upload-artifact@v4',
        **{'if': "always() && steps.embedded_link.outcome != 'skipped'", 'with': {
            'compression-level': 0, 'if-no-files-found': 'error', 'retention-days': 30,
            'name': 'pr158-embedded-ts-memory-${{ matrix.role }}-${{ github.run_id }}',
            'path': 'embedded-${{ matrix.role }}.tar.gz\nembedded-${{ matrix.role }}.archive.json\nembedded-${{ matrix.role }}/execution.json'}}))
    write(WORKFLOW, workflow)
    inverse = copy.deepcopy(workflow)
    inverse['name'] = old['name']
    inverse['concurrency'] = old['concurrency']
    inverse['on'] = old['on']
    inverse_steps = inverse['jobs']['build']['steps']
    del inverse_steps[-2:]
    del inverse_steps[0]
    assert inverse_steps[0]['with'].pop('ref') == NORMAL
    assert inverse == old and encoded(inverse) == original
    write('workflow-inverse.json', dict(original=pin(original), new=pin(encoded(workflow)),
        restored=pin(encoded(inverse)), byte_exact_original_after_inverse=True,
        original_steps_unchanged=7, original_steps_note='Only original helper checkout gains explicit immutable ref; removing it restores all 7 original steps byte-for-byte.',
        added_steps=3, added_driver_links_per_role=1, normal_cargo_commands_added=0,
        identity_labels_changed=['workflow name', 'concurrency group', 'push branch']))

    owner_path = workspace / 'ts-native-r6-active-kit/kit/frozen_r2/recovered/owned.py'
    owner = owner_path.read_bytes()
    assert pin(owner)['sha256'] == '9da2226f74ce8655f21e0bc9ecf876a51de584ff4523337d04ce69b66dc83e0d'
    (HERE / 'owned.py').write_bytes(owner)
    fixture = (HERE / 'fixture-keys.txt').read_bytes()
    assert pin(fixture)['sha256'] == '16f61e6dc9dfa514a7360f4a4c50be1ac829eb68ac0193bff6a10556f9f03c03'
    assert len(fixture.splitlines()) == 128 and sorted(set(fixture.splitlines())) == fixture.splitlines()
    orders = [['p0', 'c0', 'p1'], ['p1', 'p0', 'c0'], ['c0', 'p1', 'p0']]
    cells = [dict(id=f'{api}-{block}-{arm}', api=api, block=block, arm=arm,
                  role='native' if arm == 'c0' else 'parent')
             for api in ['command', 'request'] for block, order in enumerate(orders) for arm in order]
    write('plan.json', dict(schema='pr158-embedded-ts-remote-memory-18-v1', status='source_only_not_executed',
        source_pair=PAIR, normal_helper=[NORMAL, NORMAL_TREE], additive_helper_status='requires_review_publication_and_fresh_CI',
        cells=cells, cell_count=18, calls_per_cell=1024, arrival='single synchronous call at a time; closed loop',
        cell_deadline_seconds=300, owned_failure_cleanup_seconds=65, fresh_peer_and_embedded_runtime_per_cell=True,
        parent_before_after_same_driver_and_server_inode=True, persistence='Memory', store_shards=4,
        peer_cpus=[0, 1, 2], embedded_driver_cpus=[3, 4, 5], observer_cpus=[8],
        peer_default_worker_configuration=True, minimum_allowed_logical_cpus=9,
        series=128, samples_per_series=128, count=128, labels={'suite': 'fair'}, database=0, ttl_ms=600000,
        query=['TS.MRANGE', '-', '+', 'COUNT', '128', 'WITHLABELS', 'FILTER', 'suite=fair'],
        preflight_full_query_per_cell=1, final_state=['all 128 source DUMPs exact', 'all 128 PTTLs positive', '64 KV and pulse unchanged', 'embedded DBSIZE 0', 'both PING'],
        markers=['ready', 'measured', 'finished'], validation='all 1024 complete typed replies; outer key order only is independent',
        latency_scopes=['API return minus begin', 'verification/drop complete minus begin'],
        cpu_scopes=['peer process including threads', 'driver process including product scoped threads and validation', 'peer plus driver', 'observer separately'],
        memory_observation='barrier only; full smaps and rollup retained separately; Anonymous not allocation count',
        comparison='per API and block: c0/p0, c0/p1 and p1/p0; retain every adverse comparison',
        product_runs_completed=0, compiler_runs_completed=0,
        pending=['new helper review/publication', 'fresh normal and additive link audit', 'minimal existing-owner controller and independent raw reader', 'scheduled actual preflight and fixed 18 cells']))

    original_ci = git('show', PAIR['parent'][0] + ':.github/workflows/ci.yml')
    marker = b'  push:\n  pull_request:'
    assert original_ci.count(marker) == 1
    replacement = ('  push:\n    branches-ignore:\n      - ' + BRANCH + '\n  pull_request:').encode()
    changed_ci = original_ci.replace(marker, replacement)
    assert changed_ci.replace(replacement, marker) == original_ci
    (HERE / 'engine-ci.yml').write_bytes(original_ci)
    names = ['README.zh-CN.md', 'driver.rs', 'fixture-keys.txt', 'fixture-receipt.json', 'link_driver.py', 'owned.py',
             'prepare.py', 'plan.json', 'normal-reference-pins.json', WORKFLOW, 'workflow-inverse.json', 'engine-ci.yml']
    for name in ['link_driver.py', 'owned.py', 'prepare.py']:
        ast.parse((HERE / name).read_text(), filename=name)
    write('source-pins.json', {name: pin((HERE / name).read_bytes()) for name in sorted(names)})
    names.append('source-pins.json')
    overlay = HERE / 'publication-overlay'
    overlay.mkdir(exist_ok=True)
    bodies = {PREFIX + '/' + name: (HERE / name).read_bytes() for name in names}
    bodies['.github/workflows/' + WORKFLOW] = (HERE / WORKFLOW).read_bytes()
    bodies['.github/workflows/ci.yml'] = changed_ci
    rows = []
    for path, body in sorted(bodies.items()):
        destination = overlay / path
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(body)
        rows.append(dict(path=path, **pin(body), git_blob=git('hash-object', '--stdin', data=body).decode().strip(), mode='100644'))
    base_manifest = json.loads(git('show', PAIR['parent'][0] + ':docs/convergence/source-manifest.json'))
    write('publication-spec.json', dict(repo=str(repo), overlay=str(overlay), output=str(HERE / 'publication'),
        base=PAIR['parent'][0], base_tree=PAIR['parent'][1], base_manifest_files=len(base_manifest['files']),
        preserve_base_file_modes=True, files=rows))
    write('source-index.json', dict(schema='pr158-embedded-ts-normal-addition-source-v1', status='source_only',
        branch=BRANCH, helper_prefix=PREFIX, source_pair=PAIR, normal_helper=[NORMAL, NORMAL_TREE], files=rows,
        source_pins=pin((HERE / 'source-pins.json').read_bytes()),
        normal_reference_pins=pin((HERE / 'normal-reference-pins.json').read_bytes()),
        engine_ci_inverse=dict(original=pin(original_ci), helper=pin(changed_ci),
            only_change='push branches-ignore adds this research branch', original_preserved='engine-ci.yml'),
        old_owner=pin(owner), original_normal_files_verified=len(references), local_product_runs=0,
        local_cargo_or_rustc_runs=0, python_AST_checks=3, shared_git_index_modified=False,
        unpublished_helper_identity=True, new_driver_typecheck_and_link='not executed', controller_and_raw_reader='pending'))
    print(json.dumps(dict(source_index=pin((HERE / 'source-index.json').read_bytes()), files=len(rows),
        exact_old_helper_files=len(references), cells=len(cells), products=0, compilers=0)))


if __name__ == '__main__':
    main()
