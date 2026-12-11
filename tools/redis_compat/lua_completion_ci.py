"""Prospective complete-lifecycle study of the reactor-local completion count.

Uses immutable products, the inherited build/evidence mechanisms and public
oracles. The only new production comparison is the pinned +10/-1 reactor hunk.
"""
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys

from lua_evalsha_ci import verify_oracle_runtime, exact_oracle_output


def require(value, message):
    if not value:
        raise ValueError(message)


def load_protocol(path):
    p = json.loads(Path(path).read_text())
    require(p['schema'] == 'pr158.lua-completion-count-study.v1', 'wrong completion schema')
    require(p['parent_commit'] == 'e87a0011000a51d958f6ed5e1c817c24e2a9faba'
        and p['candidate_commit'] == 'd5d228eece661e71526b4154a62ac390d3458260', 'frozen completion pair changed')
    require(p['paths'] == ['embedded', 'tcp'] and p['modes'] == ['memory', 'write', 'sync']
        and p['workloads'] == ['get', 'eval_const', 'evalsha_loop', 'fcall_const', 'fcall_calls']
        and p['catalog_state'] == 'as-is' and p['protocol'] == 'RESP2', 'main completion cases changed')
    require(p['blocks_per_panel'] == 6 and p['seconds_per_cell'] == 5
        and p['min_samples_per_cell'] == 1000 and p['warmup_samples'] == 32
        and p['cold_samples'] == 1 and p['seed'] == 15805, 'completion duration/order changed')
    require(p['main_case_count'] == 30 and p['main_cells_per_panel'] == 360
        and p['concurrent']['case_count'] == 6 and p['concurrent']['cells_per_panel'] == 72
        and p['expected_aa_cells'] == 432 and p['expected_measured_cells'] == 864
        and p['aa_all_panels_before_ab'] is True, 'inconsistent declared cases')
    require(p['explicit_features'] == 'sentinel,vector,timeseries,probabilistic'
        and p['cargo_defaults_enabled'] is True and p['required_actual_features'] == {
        'nazo-state-server': ['default', 'probabilistic', 'sentinel', 'timeseries', 'vector'],
        'nazo-state': ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'search', 'timeseries', 'vector'],
        'omnilua': ['coroutine', 'debug'], 'lua-stdlib': ['coroutine', 'debug']}, 'full capabilities changed')
    require(p['aa_bounds_peer_over_parent'] == {'commands_per_second': [0.95, 1.05],
        'cpu_ns_per_op': [0.95, 1.05], 'p99_us': [0.85, 1.15]}, 'A/A limits changed')
    require(p['concurrent']['paths'] == ['tcp'] and p['concurrent']['modes'] == p['modes']
        and p['concurrent']['protocols'] == ['RESP2', 'RESP3']
        and p['concurrent']['workload'] == 'get_with_lua'
        and p['concurrent']['lua_source'] == "local s=0;for i=1,256 do s=s+i end;return {s,redis.call('INCR',KEYS[1])}"
        and p['concurrent']['expected_sum'] == 32896 and p['concurrent']['shared_deadline'] is True,
        'concurrent public workload changed')
    require(p['p99_min_samples_reporting_floor'] == 10000, 'P99 reporting floor changed')
    return p


def verify_source_pair(repo, p):
    def git(*args):
        return subprocess.check_output(['git', '-C', str(repo), *args])
    names = git('diff', '--name-only', p['parent_commit'], p['candidate_commit']).decode().splitlines()
    require(names == p['production_files'], 'additional production changes in completion pair')
    observed = {}
    for line in git('diff', '--numstat', p['parent_commit'], p['candidate_commit']).decode().splitlines():
        added, removed, path = line.split('\t'); observed[path] = [int(added), int(removed)]
    require(observed == p['production_numstat'], 'production hunk size changed')
    for role in ('parent', 'candidate'):
        require(git('rev-parse', p[role + '_commit'] + '^{tree}').decode().strip() == p[role + '_tree'], 'product tree changed')
        for path, expected in p['common_test_sources'].items():
            data = git('show', p[role + '_commit'] + ':' + path)
            require(len(data) == expected['bytes'] and hashlib.sha256(data).hexdigest() == expected['sha256'], 'shared oracle bytes differ')
    return {'verified': True, 'changed_files': names, 'numstat': observed}


def run_oracles(*, role, protocol, source, out, toolchain, features, build_env, run,
                rows_from, verify_codegen, sha, product_runtime, product_libraries):
    for path, expected in protocol['common_test_sources'].items():
        require(sha(source / path) == expected['sha256'] and (source / path).stat().st_size == expected['bytes'], 'oracle source mismatch')
    cmd = [str(toolchain / 'cargo'), 'test', '--locked', '--release', '--features', features,
        '-p', 'nazo-state-server', '--no-run', '--message-format=json-render-diagnostics']
    for target in protocol['common_oracles']:
        cmd += ['--test', target]
    built = run(role + '/completion-oracle-build', cmd, source, build_env)
    rows = rows_from(built)
    runtime, libraries = verify_oracle_runtime(rows, protocol, sha, product_runtime, product_libraries,
        out / role / 'completion-oracle-runtime-comparison.json')
    invocations = [json.loads(line) for line in (out / role / 'rustc-invocations.jsonl').read_text().splitlines()]
    executions = []
    for target, name in protocol['common_oracles'].items():
        selected = [row for row in rows if row['target']['name'] == target and row['target']['kind'] == ['test']
            and row['profile']['test'] and row.get('executable')]
        require(len(selected) == 1, 'ambiguous completion oracle ELF')
        artifact = selected[0]
        require(str(artifact['profile']['opt_level']) == '3' and sorted(artifact['features'])
            == sorted(protocol['required_actual_features']['nazo-state-server']), 'oracle profile/features differ')
        codegen = verify_codegen(artifact, invocations)
        binary = Path(artifact['executable']); before = sha(binary)
        listing = run(role + '/completion-' + target + '-list', [binary, '--list', '--format', 'terse'], source, build_env, timeout=120)
        names = [line.removesuffix(': test') for line in listing.read_text().splitlines() if line.endswith(': test')]
        require(name in names and len(names) == len(set(names)), 'exact completion test absent/duplicated')
        result = run(role + '/completion-' + target, [binary, name, '--exact', '--test-threads=1', '--nocapture', '--color', 'never'], source, build_env, timeout=300)
        exact_oracle_output(result.read_text(), name, len(names))
        require(sha(binary) == before, 'completion oracle ELF changed')
        executions.append({'target': target, 'name': name, 'artifact': artifact, 'codegen': codegen,
            'sha256': before, 'listed': names, 'stdout_sha256': sha(result), 'passed': True})
    return {'executed': executions, 'runtime_features_profiles': runtime, 'runtime_libraries': libraries,
        'runtime_libraries_match_measured_product': True}


def main_command(*, protocol, aa, out, work, common, roles, lock_path, lock_fd, server_cpus, driver_cpus):
    name = 'aa' if aa else 'ab'
    cmd = [sys.executable, str(common / 'runner_adapter.py'), '--runner', str(common / 'lua_research.py'),
        '--startup-output', str(out / f'completion-{name}-tcp-startup'), '--',
        '--parent-driver', roles['parent']['executables']['driver']['path'],
        '--candidate-driver', roles['peer']['executables']['driver']['path'],
        '--parent-server', roles['parent']['executables']['server']['path'],
        '--candidate-server', roles['peer']['executables']['server']['path'],
        '--parent-identity', str(out / 'parent/identity.json'),
        '--candidate-identity', str(out / ('parent' if aa else 'candidate') / 'identity.json'),
        '--output', str(out / f'completion-{name}-main'), '--data-root', str(work / 'data' / name),
        '--lock', str(lock_path), '--lock-fd', str(lock_fd), '--blocks', str(protocol['blocks_per_panel']),
        '--seconds', str(protocol['seconds_per_cell']), '--min-samples', str(protocol['min_samples_per_cell']),
        '--warmup-samples', str(protocol['warmup_samples']), '--paths', ','.join(protocol['paths']),
        '--modes', ','.join(protocol['modes']), '--workloads', ','.join(protocol['workloads']),
        '--server-cpus', server_cpus, '--driver-cpus', driver_cpus, '--seed', str(protocol['seed'])]
    if aa: cmd.append('--aa')
    return cmd


def run_study(*, protocol, manifest, out, work, common, lock_path, lock_fd,
              server_cpus, driver_cpus, run, save, check_binaries, aa_gate):
    p = protocol
    panels = []
    manifest['completion_ab_started'] = False
    save()
    for aa in (True, False):
        name = 'aa' if aa else 'ab'
        roles = {'parent': manifest['builds']['parent'], 'peer': manifest['builds']['parent' if aa else 'candidate']}
        if not aa:
            require(manifest.get('completion_aa_gate', {}).get('ab_allowed') is True, 'A/B without all A/A gates')
            manifest['completion_ab_started'] = True; save()
        # Startup is sampled before workload processes; each phase is retained.
        concurrent_args = [sys.executable, str(common / 'lua_completion_panel.py'), '--protocol', str(common / 'completion_protocol.json'),
            '--output', str(out / f'completion-{name}-extra'), '--data-root', str(work / 'extra-data' / name),
            '--parent-identity', str(out / 'parent/identity.json'),
            '--peer-identity', str(out / ('parent' if aa else 'candidate') / 'identity.json'),
            '--server-cpus', server_cpus, '--driver-cpus', driver_cpus, '--comparison', 'AA' if aa else 'AB']
        # Standalone extras perform startup then concurrent cells, serially.
        run('completion-' + name + '-extra', concurrent_args, work)
        check_binaries()
        cmd = main_command(protocol=p, aa=aa, out=out, work=work, common=common, roles=roles,
            lock_path=lock_path, lock_fd=lock_fd, server_cpus=server_cpus, driver_cpus=driver_cpus)
        run('completion-' + name + '-main', cmd, work)
        check_binaries()
        main_panel = out / f'completion-{name}-main'; panels.append(main_panel)
        analysis = out / f'completion-{name}-main-analysis'
        run('completion-' + name + '-main-analysis', [sys.executable, str(common / 'lua_research_analyze.py'),
            str(main_panel), '--output', str(analysis)], work)
        summary = json.loads((analysis / 'summary.json').read_text())
        require(summary.get('valid') is True, 'invalid ordinary/Lua main evidence')
        run('completion-' + name + '-main-lifecycle', [sys.executable, str(common / 'lua_completion_analyze.py'),
            '--protocol', str(common / 'completion_protocol.json'), '--main-input', str(main_panel),
            '--output', str(out / f'completion-{name}-main-lifecycle.json')], work)
        run('completion-' + name + '-extra-analysis', [sys.executable, str(common / 'lua_completion_analyze.py'),
            '--protocol', str(common / 'completion_protocol.json'), '--input', str(out / f'completion-{name}-extra'),
            '--output', str(out / f'completion-{name}-extra-analysis.json')], work)
        extra = json.loads((out / f'completion-{name}-extra-analysis.json').read_text())
        require(extra.get('valid') is True, 'invalid concurrent/lifecycle evidence')
        if aa:
            main_protocol = dict(p, expected_aa_cells=p['main_cells_per_panel'], expected_measured_cells=2*p['main_cells_per_panel'])
            decision = aa_gate(summary, main_protocol)
            combined = {'main': decision, 'extra': extra['aa_gate'],
                'ab_allowed': decision['ab_allowed'] and extra['aa_gate']['ab_allowed'],
                'policy': 'all 30 main and 6 concurrent A/A cases before any A/B; never retry, subtract or rethreshold'}
            manifest['completion_aa_gate'] = combined; save()
            if not combined['ab_allowed']:
                return {'status': 'inconclusive', 'panel_order': [p.name for p in panels]}
    run('completion-main-analysis', [sys.executable, str(common / 'lua_research_analyze.py'),
        *map(str, panels), '--output', str(out / 'completion-main-analysis')], work)
    run('completion-extra-comparison', [sys.executable, str(common / 'lua_completion_analyze.py'),
        '--protocol', str(common / 'completion_protocol.json'), '--input', str(out / 'completion-aa-extra'),
        '--input', str(out / 'completion-ab-extra'), '--output', str(out / 'completion-extra-comparison.json')], work)
    return {'status': 'complete', 'panel_order': [p.name for p in panels]}
