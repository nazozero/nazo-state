"""Build/source gate and whole-lifecycle AA-before-AB cache study integration."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys

from lua_cache_analyze import load_protocol, require
from lua_evalsha_ci import exact_oracle_output, verify_oracle_runtime


def verify_source_pair(repo, p):
    def git(*args):
        return subprocess.check_output(['git', '-C', str(repo), *args])

    names = git('diff', '--name-only', p['parent_commit'], p['candidate_commit']).decode().splitlines()
    require(set(names) == set(p['production_files'] + p['allowed_metadata_paths']),
        'candidate has changes beyond the frozen cache leaf and its metadata')
    headers = git('cat-file', '-p', p['candidate_commit']).split(b'\n\n', 1)[0].splitlines()
    require([line[7:].decode() for line in headers if line.startswith(b'parent ')] == [p['parent_commit']],
        'candidate is not a direct child of the common oracle tree')
    proof = {'changed_paths': names, 'shared_oracles': {}, 'product_sources': {}}
    allowed_common = set(p['common_test_sources']) | {
        'docs/convergence/lua-script-cache-contract.md', 'docs/convergence/source-manifest.json'}
    for role in ('parent', 'candidate'):
        commit = p[role + '_commit']
        require(git('rev-parse', commit + '^{commit}').decode().strip() == commit,
            'role does not resolve to the exact frozen commit')
        require(git('rev-parse', commit + '^{tree}').decode().strip() == p[role + '_tree'],
            'role tree differs from frozen source identity')
        product = p[role + '_product_commit']
        require(git('rev-parse', product + '^{tree}').decode().strip() == p[role + '_product_tree'],
            'original product tree differs')
        differences = git('diff', '--name-only', product, commit).decode().splitlines()
        require(set(differences) <= allowed_common, 'common oracle tree changes production or unrelated sources')
        proof['product_sources'][role] = {'original': product, 'tested': commit,
            'only_common_tests_and_documentation_added': True, 'difference_paths': differences}
        for path, expected in p['common_test_sources'].items():
            content = git('show', commit + ':' + path)
            require(len(content) == expected['bytes'] and hashlib.sha256(content).hexdigest() == expected['sha256'],
                'public oracle content differs between immutable arms')
            proof['shared_oracles'][path] = expected
    proof['verified'] = True
    return proof


def run_oracles(*, role, protocol, source, out, toolchain, features, build_env, run,
                rows_from, verify_codegen, sha, product_runtime, product_libraries):
    for path, expected in protocol['common_test_sources'].items():
        require(sha(source / path) == expected['sha256'] and (source / path).stat().st_size == expected['bytes'],
            'frozen public cache oracle source mismatch')
    command = [str(toolchain / 'cargo'), 'test', '--locked', '--release', '--features', features,
        '-p', 'nazo-state-server', '--no-run', '--message-format=json-render-diagnostics']
    for target in protocol['common_oracles']:
        command += ['--test', target]
    built = run(role + '/cache-oracle-build', command, source, build_env)
    rows = rows_from(built)
    runtime, libraries = verify_oracle_runtime(rows, protocol, sha, product_runtime, product_libraries,
        out / role / 'cache-oracle-runtime-comparison.json')
    invocations = [json.loads(line) for line in (out / role / 'rustc-invocations.jsonl').read_text().splitlines()]
    executions = []
    for target, name in protocol['common_oracles'].items():
        selected = [row for row in rows if row['target']['name'] == target and row['target']['kind'] == ['test']
            and row['profile']['test'] and row.get('executable')]
        require(len(selected) == 1, 'ambiguous public cache oracle ELF')
        artifact = selected[0]
        require(str(artifact['profile']['opt_level']) == '3'
            and sorted(artifact['features']) == sorted(protocol['required_actual_features']['nazo-state-server']),
            'cache oracle feature or release profile mismatch')
        codegen = verify_codegen(artifact, invocations)
        binary = Path(artifact['executable'])
        before = sha(binary)
        listing = run(role + '/cache-' + target + '-list', [binary, '--list', '--format', 'terse'], source, build_env, timeout=120)
        names = [line.removesuffix(': test') for line in listing.read_text().splitlines() if line.endswith(': test')]
        require(name in names and len(names) == len(set(names)), 'exact cache test is absent or duplicated')
        output = run(role + '/cache-' + target,
            [binary, name, '--exact', '--test-threads=1', '--nocapture', '--color', 'never'],
            source, build_env, timeout=600)
        exact_oracle_output(output.read_text(), name, len(names))
        require(sha(binary) == before, 'oracle executable changed during execution')
        executions.append({'target': target, 'name': name, 'artifact': artifact, 'codegen': codegen,
            'sha256': before, 'listed': names, 'stdout_sha256': sha(output), 'passed': True})
    return {'executed': executions, 'runtime_features_profiles': runtime, 'runtime_libraries': libraries,
        'runtime_libraries_match_measured_product': True}


def run_study(*, protocol, manifest, out, work, common, lock_path, lock_fd,
              server_cpus, driver_cpus, run, save, check_binaries):
    del lock_path, lock_fd  # The inherited root process holds the exclusive runner lock.
    panels = []
    manifest['cache_ab_started'] = False
    save()
    for aa in (True, False):
        name = 'aa' if aa else 'ab'
        if not aa:
            require(manifest.get('cache_aa_gate', {}).get('ab_allowed') is True,
                'AB forbidden before all 32 AA cases pass')
            manifest['cache_ab_started'] = True
            save()
        panel = out / ('cache-' + name)
        analysis = out / ('cache-' + name + '-analysis.json')
        command = [sys.executable, str(common / 'lua_cache_panel.py'),
            '--protocol', str(common / 'cache_protocol.json'), '--output', str(panel),
            '--data-root', str(work / ('cache-data-' + name)),
            '--parent-identity', str(out / 'parent/identity.json'),
            '--peer-identity', str(out / ('parent' if aa else 'candidate') / 'identity.json'),
            '--server-cpus', server_cpus, '--driver-cpus', driver_cpus,
            '--comparison', 'AA' if aa else 'AB']
        analyze = [sys.executable, str(common / 'lua_cache_analyze.py'),
            '--protocol', str(common / 'cache_protocol.json'), '--input', str(panel), '--output', str(analysis)]
        try:
            run('cache-' + name + '-panel', command, work)
        except BaseException:
            # Invalid/partial receipts are still independently summarized.
            try:
                run('cache-' + name + '-partial-analysis', analyze, work)
            except BaseException:
                pass
            raise
        check_binaries()
        run('cache-' + name + '-analysis', analyze, work)
        summary = json.loads(analysis.read_text())
        require(summary.get('valid') is True, 'cache evidence failed independent validation')
        panels.append(panel)
        if aa:
            manifest['cache_aa_gate'] = summary['aa_gate']
            save()
            if not summary['aa_gate']['ab_allowed']:
                return {'status': 'inconclusive', 'panel_order': [path.name for path in panels]}
    run('cache-full-comparison', [sys.executable, str(common / 'lua_cache_analyze.py'),
        '--protocol', str(common / 'cache_protocol.json'), '--input', str(panels[0]), '--input', str(panels[1]),
        '--output', str(out / 'cache-comparison.json')], work)
    return {'status': 'complete', 'panel_order': [path.name for path in panels]}
