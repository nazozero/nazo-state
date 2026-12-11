#!/usr/bin/env python3
"""Freeze native A release artifacts, execute common gates, then all AA before AB.

No legacy profile environment is applied. Product compilation uses the exact
frozen Cargo release profile, while actual rustc invocations and rlibs prove it.
The 270-minute soft deadline leaves the 300-minute job time to retain evidence.
"""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import subprocess
import sys
import time
import tomllib
import traceback

from lua_demand_analyze import load_protocol
from lua_evalsha_ci import exact_oracle_output, runtime_libraries, verify_build, verify_oracle_runtime
from lua_remote_ci import EXTERNS, RUSTC_WRAPPER, flag, git, library, rows_from, rustc_options, signatures
from lua_research import digest as sha, now

ORACLES = {
    'lua_runtime': 'cache_contract::public_cache_contract_is_shared_by_embedded_connections_and_native_storage',
    'tcp': 'protocol::script_cache_contract::public_cache_contract_is_shared_by_tcp_and_native_storage',
}
ORACLE_FILES = (
    'crates/nazo-state-server/tests/lua_runtime.rs',
    'crates/nazo-state-server/tests/protocol/mod.rs',
    'crates/nazo-state-server/tests/protocol/script_cache_contract.rs',
    'crates/nazo-state-server/tests/support/cache_contract.rs',
    'crates/nazo-state-server/tests/support/cache_embedded.rs',
    'crates/nazo-state-server/tests/support/directory.rs',
    'crates/nazo-state-server/tests/tcp.rs',
)
PRODUCTION_FILES = {
    'crates/nazo-state-server/src/lib.rs',
    'crates/nazo-state-server/src/reactor.rs',
    'crates/nazo-state-server/src/script.rs',
    'crates/nazo-state-server/src/script/library.rs',
    'crates/nazo-state-server/src/script/work.rs',
    'crates/nazo-state-server/src/shutdown.rs',
}
PRIVATE_TEST_FILES = {
    'crates/nazo-state-server/src/script/library_resource_tests.rs',
    'crates/nazo-state-server/src/script/work/resource_tests.rs',
    'crates/nazo-state-server/src/script/work_tests.rs',
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def write(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def cpu_list(text):
    """Parse the kernel's list/range notation, keeping its raw text elsewhere."""
    value = text.strip()
    require(re.fullmatch(r'[0-9]+(?:-[0-9]+)?(?:,[0-9]+(?:-[0-9]+)?)*', value) is not None,
        'invalid guest CPU sibling list')
    result = []
    for item in value.split(','):
        bounds = item.split('-')
        first, last = int(bounds[0]), int(bounds[-1])
        require(first <= last and last <= 1_048_575, 'invalid or unbounded guest CPU range')
        result.extend(range(first, last + 1))
    require(len(result) == len(set(result)), 'duplicate guest CPU sibling')
    return sorted(result)


def guest_cpu_topology(allowed, sysfs_root=Path('/sys/devices/system/cpu')):
    """Observe only allowed guest CPUs; never infer host physical isolation.

    Return even a one-group observation so the caller can retain it before
    rejecting that runner. No product is started during topology discovery.
    """
    require(bool(allowed) and all(type(cpu) is int and cpu >= 0 for cpu in allowed)
        and len(allowed) == len(set(allowed)), 'invalid allowed CPU affinity')
    allowed = sorted(allowed)
    cpus, groups = {}, {}
    for cpu in allowed:
        files = {}
        for name in ('physical_package_id', 'core_id', 'thread_siblings_list'):
            path = Path(sysfs_root) / f'cpu{cpu}' / 'topology' / name
            with path.open('rb') as stream:
                raw = stream.read(4097)
            require(0 < len(raw) <= 4096, 'missing or oversized guest topology file: ' + str(path))
            files[name] = {'path': str(path), 'text': raw.decode('ascii'), 'bytes': len(raw),
                'sha256': hashlib.sha256(raw).hexdigest()}
        ids = {}
        for name in ('physical_package_id', 'core_id'):
            value = files[name]['text'].strip()
            require(re.fullmatch(r'0|[1-9][0-9]*', value) is not None,
                'unknown or invalid guest topology identifier: ' + name)
            ids[name] = int(value)
        siblings = cpu_list(files['thread_siblings_list']['text'])
        require(cpu in siblings, 'guest CPU absent from its sibling list')
        cpus[str(cpu)] = {**ids, 'thread_siblings_list': siblings, 'files': files}
        groups.setdefault((ids['physical_package_id'], ids['core_id']), []).append(cpu)
    ordered = [{'package_id': package, 'core_id': core, 'cpus': members}
        for (package, core), members in sorted(groups.items())]
    allowed_set = set(allowed)
    for group in ordered:
        for cpu in group['cpus']:
            require(set(cpus[str(cpu)]['thread_siblings_list']) & allowed_set == set(group['cpus']),
                'allowed guest siblings disagree with package/core mapping')
    return {'schema': 'pr158.lua-demand-cpu-topology.v1',
        'scope': 'Linux guest sysfs only; no host physical exclusivity claim',
        'allowed_cpus': allowed, 'cpus': cpus, 'groups': ordered,
        'server_cpus': [cpu for group in ordered[:-1] for cpu in group['cpus']],
        'driver_cpus': list(ordered[-1]['cpus'])}


def require_guest_partition(topology):
    require(len(topology['groups']) >= 2,
        'at least two observed guest package/core groups required for server/driver isolation')
    return (','.join(map(str, topology['server_cpus'])),
        ','.join(map(str, topology['driver_cpus'])))


def expected_runtime(p):
    return {'required_actual_features': p['build']['expected_features']}


def verify_codegen(row, log, filename=None):
    """Accept native ThinLTO inputs, never CGU128/debug0 or final LTO-off."""
    name = row['target']['name'].replace('-', '_')
    suffix = None if filename is None else filename.stem.removeprefix('lib' + name)
    matches = []
    for entry in log:
        argv = entry['argv']
        if flag(argv, '--crate-name') != name:
            continue
        if row['target']['kind'] == ['bin'] and flag(argv, '--crate-type') != 'bin':
            continue
        if row['target']['kind'] == ['test'] and '--test' not in argv:
            continue
        opts = rustc_options(argv)
        if suffix is not None and opts.get('extra-filename') != suffix:
            continue
        matches.append((entry, opts))
    require(len(matches) == 1, 'actual rustc invocation missing/ambiguous for ' + name)
    entry, opts = matches[0]
    require(opts.get('opt-level') == '3' and opts.get('codegen-units') == '1'
        and opts.get('debuginfo') in ('1', 'limited'), 'actual native O3/CGU1/debug1 differs for ' + name)
    if row['target']['kind'] in (['bin'], ['test']):
        require(opts.get('lto') == 'thin', 'final executable did not link with native ThinLTO')
        lto_scope = 'final ThinLTO link'
    else:
        # Cargo may defer library LTO to the executable. Record the exact argv;
        # source profile and final link establish ThinLTO, not an invented flag.
        require(opts.get('lto') not in ('off', 'no', 'false')
            and opts.get('embed-bitcode') not in ('no', 'false'),
            'runtime library explicitly disabled LTO/bitcode')
        lto_scope = 'library input; ThinLTO resolved by exact source profile and verified final executable'
    return {'argv': entry['argv'], 'resolved_codegen': opts, 'lto_scope': lto_scope}


def verify_source_pair(repo, p):
    proof = {'roles': {}, 'common_oracle_sources': {}}
    baseline = p['production_base']
    require(git(repo, 'rev-parse', baseline + '^{commit}').decode().strip() == baseline,
        'frozen A production baseline missing')
    baseline_tree = git(repo, 'rev-parse', baseline + '^{tree}').decode().strip()
    require(baseline_tree == p['production_base_tree'], 'A production tree identity differs')
    common_paths = git(repo, 'diff', '--name-only', baseline, p['parent_commit']).decode().splitlines()
    allowed_common = set(ORACLE_FILES) | {'docs/convergence/source-manifest.json',
        'docs/convergence/lua-on-demand-common-oracle.json', 'docs/convergence/lua-on-demand-common-oracle.md'}
    require(set(common_paths) <= allowed_common, 'common oracle tree changes A production inputs')
    proof['production_base'] = {'commit': baseline,
        'tree': baseline_tree,
        'common_only_paths': common_paths, 'verified': True}
    for role in ('parent', 'candidate'):
        commit = p[role + '_commit']
        require(git(repo, 'rev-parse', commit + '^{commit}').decode().strip() == commit,
            'missing exact frozen commit')
        require(git(repo, 'rev-parse', commit + '^{tree}').decode().strip() == p[role + '_tree'],
            'frozen tree differs')
        root = tomllib.loads(git(repo, 'show', commit + ':Cargo.toml').decode())
        server = tomllib.loads(git(repo, 'show', commit + ':crates/nazo-state-server/Cargo.toml').decode())
        profile = root['profile']['release']
        require(profile == {'debug': 1, 'lto': 'thin', 'codegen-units': 1},
            'native release profile differs; no environment override is allowed')
        require(set(server['features']['default']) | {'default'} ==
            set(p['build']['expected_features']['nazo-state-server']), 'actual public default capability list differs')
        proof['roles'][role] = {'commit': commit, 'tree': p[role + '_tree'],
            'native_release_profile': profile, 'server_defaults': server['features']['default']}
    for path in ('Cargo.toml', 'Cargo.lock', 'crates/nazo-state-server/Cargo.toml', *ORACLE_FILES):
        parent = git(repo, 'show', p['parent_commit'] + ':' + path)
        candidate = git(repo, 'show', p['candidate_commit'] + ':' + path)
        require(parent == candidate, 'common dependency/profile/oracle source differs: ' + path)
        proof['common_oracle_sources'][path] = {'sha256': hashlib.sha256(parent).hexdigest(), 'bytes': len(parent)}
    changed = git(repo, 'diff', '--name-only', p['parent_commit'], p['candidate_commit']).decode().splitlines()
    allowed = PRODUCTION_FILES | PRIVATE_TEST_FILES | {
        '.github/workflows/d-on-demand-resource-correctness.yml', 'docs/convergence/source-manifest.json'}
    require(PRODUCTION_FILES <= set(changed), 'on-demand source leaf inventory differs')
    require(all(name in allowed or name.startswith(('docs/convergence/lua-on-demand-',
        'tools/redis_compat/on_demand_gate/')) for name in changed), 'unrelated production change in comparison')
    proof.update(changed_paths=changed, verified=True)
    return proof


def private_gate(path, p):
    expected = p['required_correctness_gate']
    require(re.fullmatch('[0-9a-f]{64}', expected.get('receipt_sha256', '')) is not None,
        'actual private correctness evidence has not been frozen')
    require(sha(path) == expected['receipt_sha256'], 'private gate evidence differs from frozen original')
    # Preserve the actual gate's original schema, without inserting a synthetic
    # top-level pass flag or treating a language probe as a product result.
    receipt = json.loads(Path(path).read_text())
    require(receipt['schema'] == 'pr158.on-demand-resource-correctness.v1'
        and receipt['status'] == 'complete' and receipt['source_sha'] == p['candidate_commit']
        and receipt['source_tree'] == p['candidate_tree'], 'actual private gate did not complete this candidate')
    positive = receipt['positive_results']
    require(len(positive) == expected['positive_exact_count'] == 11
        and len({item['exact'] for item in positive}) == 11
        and [item['exact'] for item in positive] == receipt['exacts'] == expected['positive_exacts']
        and all(item['passed'] is True and 'error' not in item for item in positive),
        'private gate does not contain eleven completed unique positive exacts')
    require(receipt['negative_result']['expected_failure'] is True
        and receipt['negative_result']['marker'] == expected['negative_marker']
        and receipt['negative_result']['panic'][0] == expected['negative_exact']
        and all(receipt[key] is True for key in ('source_inputs_match_after_normal_build',
            'restored_inputs_match', 'final_inputs_match', 'shutdown_source_restored')),
        'private negative/restoration proof incomplete')
    negative = receipt['negative_source']
    require(negative['path'] == 'crates/nazo-state-server/src/shutdown.rs'
        and negative['normal']['bytes'] - negative['negative']['bytes'] == 98
        and negative['normal']['sha256'] != negative['negative']['sha256'],
        'private negative is not the sole declared 98-byte STOPPED removal')
    normal = receipt['normal_binary']
    require(normal['sha256'] != receipt['negative_binary']['sha256']
        and normal['runtime_libraries'] == receipt['negative_binary']['runtime_libraries'],
        'normal/negative ELF or unchanged runtime library identity differs')
    for name in ('normal_binary', 'negative_binary'):
        codegen = receipt[name]['actual_codegen']
        require(all(codegen['flags'].get(key) == value for key, value in
            {'opt-level': '3', 'lto': 'thin', 'codegen-units': '1', 'debuginfo': '1'}.items())
            and sorted(codegen['features']) == sorted(p['build']['expected_features']['nazo-state-server']),
            'private gate did not execute the native full default release configuration')
    return {'path': str(path), 'sha256': sha(path), 'bytes': Path(path).stat().st_size, 'receipt': receipt}


def private_audit(path, p, producer):
    expected = p['required_correctness_gate']
    require(re.fullmatch('[0-9a-f]{64}', expected.get('audit_receipt_sha256', '')) is not None,
        'actual independent private audit has not been frozen')
    require(sha(path) == expected['audit_receipt_sha256'], 'independent private audit bytes differ')
    receipt = json.loads(Path(path).read_text())
    require(receipt['schema'] == 'pr158.independent-on-demand-resource-audit.v1'
        and receipt['status'] == 'verified' and receipt['findings'] == [],
        'independent private evidence audit did not verify the artifact')
    metrics = receipt['metrics']
    require(metrics['candidate'] == p['candidate_commit'] and metrics['tree'] == p['candidate_tree']
        and receipt['producer_receipt_sha256'] == producer['sha256'] == expected['receipt_sha256'],
        'independent audit does not bind this source and original producer receipt')
    require(len(metrics['passed_exacts']) == expected['positive_exact_count'] == 11
        and sorted(metrics['passed_exacts']) == sorted(expected['positive_exacts']),
        'independent audit did not verify the complete exact inventory')
    for kind, original in [('normal', 'normal_binary'), ('without-stopped-check', 'negative_binary')]:
        audited = metrics['builds'][kind]
        wanted = producer['receipt'][original]
        # The independent auditor records raw -C flags directly; the producer
        # also wraps those flags with its separately verified feature list.
        require(all(audited[key] == wanted[key] for key in ('sha256', 'bytes'))
            and audited['actual_codegen'] == wanted['actual_codegen']['flags'],
            'independent audit and original measured private ELF differ')
    return {'path': str(path), 'sha256': sha(path), 'bytes': Path(path).stat().st_size, 'receipt': receipt}


def oracles(*, role, p, source, out, toolchain, env, run, runtime, libraries):
    command = [str(toolchain / 'cargo'), 'test', '--locked', '--release', '-p', 'nazo-state-server',
        '--no-run', '--message-format=json-render-diagnostics']
    for target in ORACLES:
        command += ['--test', target]
    rows = rows_from(run(role + '/public-oracle-build', command, source, env))
    actual, inputs = verify_oracle_runtime(rows, expected_runtime(p), sha, runtime, libraries,
        out / role / 'public-oracle-runtime-comparison.json')
    with (out / role / 'rustc-invocations.jsonl').open() as stream:
        invocations = [json.loads(line) for line in stream]
    executions = []
    for target, exact in ORACLES.items():
        found = [row for row in rows if row['target']['name'] == target and row['target']['kind'] == ['test']
            and row['profile']['test'] and row.get('executable')]
        require(len(found) == 1, 'exact optimized public oracle artifact missing')
        row = found[0]
        require(sorted(row['features']) == sorted(p['build']['expected_features']['nazo-state-server']),
            'public oracle actual feature list differs')
        codegen = verify_codegen(row, invocations)
        binary = Path(row['executable'])
        before = sha(binary)
        listing = run(role + '/public-' + target + '-list', [binary, '--list', '--format', 'terse'], source, env, 120)
        names = [line.removesuffix(': test') for line in listing.read_text().splitlines() if line.endswith(': test')]
        require(exact in names and len(names) == len(set(names)), 'exact public test absent or duplicated')
        output = run(role + '/public-' + target, [binary, exact, '--exact', '--test-threads=1',
            '--nocapture', '--color', 'never'], source, env, 600)
        exact_oracle_output(output.read_text(), exact, len(names))
        require(sha(binary) == before, 'public oracle executable changed')
        executions.append({'target': target, 'name': exact, 'artifact': row, 'codegen': codegen,
            'sha256': before, 'listed': names, 'stdout_sha256': sha(output), 'passed': True})
    return {'executed': executions, 'runtime_features_profiles': actual, 'runtime_libraries': inputs,
        'runtime_libraries_match_measured_product': True}


def bounded_timeout(deadline_ns, requested=None, cleanup_grace=0):
    left = (deadline_ns - time.monotonic_ns()) / 1e9
    require(left > 0, 'global 270-minute budget expired; retain partial without retry')
    return min(left, requested) if requested is not None else left + cleanup_grace


def terminate_group(process):
    if process.poll() is not None:
        return
    os.killpg(process.pid, signal.SIGTERM)
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        os.killpg(process.pid, signal.SIGKILL)
        process.wait(timeout=5)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('repository', 'output', 'protocol', 'private-correctness-receipt', 'private-audit-receipt'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--toolchain-bin', type=Path)
    args = parser.parse_args()
    p = load_protocol(args.protocol)
    started_ns = time.monotonic_ns()
    deadline_ns = started_ns + p['budgets']['global_soft_seconds'] * 1_000_000_000
    require(sys.platform == 'linux', 'Linux process clocks and memory receipts required')
    repo, out = args.repository.resolve(), args.output.resolve()
    runner_temp = Path(os.environ['RUNNER_TEMP']).resolve()
    work = runner_temp / 'pr158-lua-demand-native'
    require(not work.exists() and not out.exists(), 'existing work/evidence cannot be overwritten')
    require(not out.is_relative_to(work) and not work.is_relative_to(out), 'workspace overlaps evidence')
    require(not repo.is_relative_to(work) and not work.is_relative_to(repo), 'workspace overlaps input repository')
    proof = verify_source_pair(repo, p)
    receipt = private_gate(args.private_correctness_receipt, p)
    audit = private_audit(args.private_audit_receipt, p, receipt)
    allowed = sorted(os.sched_getaffinity(0))
    topology = guest_cpu_topology(allowed)
    server_cpus = ','.join(map(str, topology['server_cpus']))
    driver_cpus = ','.join(map(str, topology['driver_cpus']))
    toolchain = args.toolchain_bin.resolve() if args.toolchain_bin else Path(subprocess.check_output(
        ['rustup', 'which', '--toolchain', p['build']['rustc'], 'rustc'], text=True).strip()).resolve().parent
    with (runner_temp / 'pr158-lua-heavy.lock').open('a+') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        work.mkdir(); out.mkdir(parents=True)
        common = out / 'common'; common.mkdir()
        source, target = work / 'source', work / 'target'
        env = os.environ.copy()
        removed = [key for key in env if key == 'CARGO' or key.startswith(('CARGO_', 'RUST'))]
        for key in removed:
            del env[key]
        env.update(CARGO_INCREMENTAL='0', CARGO_BUILD_JOBS=str(min(2, len(allowed))),
            CARGO_HOME=str(work / 'cargo-home'), CARGO_TARGET_DIR=str(target),
            RUSTC=str(toolchain / 'rustc'), RUSTDOC=str(toolchain / 'rustdoc'),
            RUSTC_WRAPPER=str(common / 'rustc-wrapper.py'), PYTHONDONTWRITEBYTECODE='1',
            PATH=str(toolchain) + os.pathsep + env.get('PATH', ''))
        manifest = {'schema': 'pr158.lua-demand-ci.v1', 'status': 'running', 'protocol': p,
            'started_ns': started_ns, 'global_deadline_ns': deadline_ns, 'started': now(),
            'source_proof': proof, 'private_correctness_gate': receipt, 'private_correctness_audit': audit,
            'environment': {k: v for k, v in env.items() if k.startswith(('CARGO_', 'RUST'))},
            'removed_environment_names': removed, 'native_profile_overrides': {},
            'runner': list(platform.uname()), 'affinity': allowed,
            'cpu_topology': topology,
            'server_cpus': server_cpus, 'driver_cpus': driver_cpus,
            'cpuinfo': Path('/proc/cpuinfo').read_text(), 'commands': [], 'builds': {},
            'source_directory': str(source), 'target_directory': str(target),
            'demand_ab_started': False, 'no_retry': True}

        def save():
            write(out / 'manifest.json', manifest)

        def run(name, command, cwd, run_env=None, timeout=None, panel=False):
            stdout, stderr = out / (name + '.stdout'), out / (name + '.stderr')
            stdout.parent.mkdir(parents=True, exist_ok=True)
            entry = {'name': name, 'command': list(map(str, command)), 'cwd': str(cwd), 'started_ns': time.monotonic_ns()}
            manifest['commands'].append(entry); save()
            print(json.dumps({'status': name, 'utc': now()}), flush=True)
            process = None
            try:
                limit = bounded_timeout(deadline_ns, timeout, cleanup_grace=20 if panel else 0)
                with stdout.open('wb') as output, stderr.open('wb') as error:
                    process = subprocess.Popen(entry['command'], cwd=cwd, env=run_env or env,
                        stdout=output, stderr=error, pass_fds=(lock.fileno(),), start_new_session=True)
                    try:
                        entry['exit_code'] = process.wait(timeout=limit)
                    except BaseException:
                        terminate_group(process)
                        raise
                require(entry['exit_code'] == 0, name + ' failed; partial raw evidence retained')
                return stdout
            except BaseException as error:
                entry.update(error=repr(error), timed_out=isinstance(error, subprocess.TimeoutExpired))
                raise
            finally:
                entry.update(finished_ns=time.monotonic_ns())
                for label, path in [('stdout', stdout), ('stderr', stderr)]:
                    if path.exists():
                        entry[label] = {'path': str(path), 'sha256': sha(path), 'bytes': path.stat().st_size}
                save()

        def check_binaries():
            for identity in manifest['builds'].values():
                for item in identity['executables'].values():
                    require(sha(item['path']) == item['sha256'], 'frozen measured ELF changed')

        try:
            save()
            write(out / 'cpu-topology.json', topology)
            require_guest_partition(topology)
            driver = repo / 'crates/nazo-state-server/examples/lua_path_bench.rs'
            shutil.copyfile(driver, common / driver.name)
            shutil.copytree(driver.parent / 'lua_path_bench', common / 'lua_path_bench',
                ignore=shutil.ignore_patterns('*~', '__pycache__'))
            for path in Path(__file__).parent.glob('*.py'):
                # Source tooling only; no old raw panels or archives are copied.
                shutil.copyfile(path, common / path.name)
            for name in ('demand_protocol.json', 'cache_protocol.json', 'evalsha_protocol.json', 'completion_protocol.json'):
                shutil.copyfile(Path(__file__).with_name(name), common / name)
            shutil.copyfile(args.private_correctness_receipt, common / 'private-correctness.json')
            shutil.copyfile(args.private_correctness_receipt, out / 'private-correctness-receipt.json')
            manifest['private_correctness_gate']['retained_path'] = str(out / 'private-correctness-receipt.json')
            shutil.copyfile(args.private_audit_receipt, out / 'private-independent-audit.json')
            manifest['private_correctness_audit']['retained_path'] = str(out / 'private-independent-audit.json')
            (common / 'rustc-wrapper.py').write_text(RUSTC_WRAPPER)
            (common / 'rustc-wrapper.py').chmod(0o755)
            manifest['common_files'] = {str(path.relative_to(common)): sha(path) for path in common.rglob('*') if path.is_file()}
            rustc = subprocess.check_output([str(toolchain / 'rustc'), '-Vv'], text=True, env=env)
            cargo = subprocess.check_output([str(toolchain / 'cargo'), '-V'], text=True, env=env)
            require('release: 1.100.0\n' in rustc and cargo.startswith('cargo 1.100.0 '), 'exact Rust/Cargo 1.100.0 required')
            manifest.update(rustc=rustc, cargo=cargo)
            (out / 'candidate.diff').write_bytes(git(repo, 'diff', '--binary', p['parent_commit'], p['candidate_commit']))
            manifest['candidate_diff_sha256'] = sha(out / 'candidate.diff')
            run('checkout-worktree', ['git', '-C', repo, 'worktree', 'add', '--detach', '--no-checkout', source, p['parent_commit']], work)
            artifacts = {}
            for role in ('parent', 'candidate'):
                require(shutil.disk_usage(work).free >= 3 * 1024 ** 3, 'less than 3 GiB free; retain evidence and stop')
                commit = p[role + '_commit']
                run(role + '/checkout', ['git', 'checkout', '--detach', '--force', commit], source)
                require(not git(source, 'status', '--porcelain=v1', '--untracked-files=all'), 'product checkout is dirty')
                checked = run(role + '/source-manifest-before', [sys.executable, 'tools/source_manifest.py', 'check'], source)
                require(json.loads(checked.read_text())['passed'] is True, 'full source manifest failed')
                build_dir = out / role
                build_env = env.copy()
                build_env['PR158_RUSTC_LOG'] = str(build_dir / 'rustc-invocations.jsonl')
                build_env['CARGO_PKG_VERSION'] = tomllib.loads((source / 'crates/nazo-state-server/Cargo.toml').read_text())['package']['version']
                output = run(role + '/cargo-build', [toolchain / 'cargo', 'build', '--locked', '--release',
                    '--message-format=json-render-diagnostics', '-p', 'nazo-state-server', '--bin', 'nazo-state-server'], source, build_env)
                rows = rows_from(output); artifacts[role] = rows
                with (build_dir / 'rustc-invocations.jsonl').open() as stream:
                    invocations = [json.loads(line) for line in stream]
                servers = [row for row in rows if row['target']['name'] == 'nazo-state-server'
                    and row['target']['kind'] == ['bin'] and row.get('executable')]
                require(len(servers) == 1, 'native optimized server missing/ambiguous')
                selected = {name: library(rows, name) for name in EXTERNS}
                runtime = verify_build(rows, expected_runtime(p))
                libraries = runtime_libraries(rows, expected_runtime(p), sha)
                identity = {'role': role, 'commit': commit, 'tree': p[role + '_tree'], 'rustc': rustc,
                    'cargo_lock_sha256': sha(source / 'Cargo.lock'), 'features_requested': 'Cargo public defaults',
                    'native_release_profile': proof['roles'][role]['native_release_profile'], 'profile_environment': {'CARGO_INCREMENTAL': '0'},
                    'driver_source_sha256': sha(common / 'lua_path_bench.rs'),
                    'common_driver_sources': {str(path.relative_to(common)): sha(path)
                        for path in [common / 'lua_path_bench.rs', *sorted((common / 'lua_path_bench').rglob('*.rs'))]},
                    'actual_features': {name: item['features'] for name, item in runtime.items()},
                    'full_feature_verification': runtime, 'runtime_libraries': libraries,
                    'actual_codegen': {'server': verify_codegen(servers[0], invocations)}, 'executables': {}}
                for name, (row, filename) in selected.items():
                    identity['actual_codegen'][name] = verify_codegen(row, invocations, filename)
                for name in p['build']['expected_features']:
                    row, filename = library(rows, name.replace('-', '_'))
                    identity['actual_codegen'][name] = verify_codegen(row, invocations, filename)
                identity['artifact_files'] = {filename: {'sha256': sha(filename), 'bytes': Path(filename).stat().st_size}
                    for row in rows for filename in row['filenames'] if Path(filename).is_file()}
                write(build_dir / 'cargo-artifacts.json', rows)
                directories = sorted({str(Path(filename).parent) for row in rows for filename in row['filenames']
                    if filename.endswith(('.rlib', '.so'))})
                command = [toolchain / 'rustc', '--edition=2024', '--crate-name', 'lua_path_bench',
                    '-C', 'opt-level=3', '-C', 'lto=thin', '-C', 'debuginfo=1', '-C', 'codegen-units=1']
                for directory in directories:
                    command += ['-L', 'dependency=' + directory]
                for name, (_, filename) in selected.items():
                    command += ['--extern', name + '=' + str(filename)]
                command += [common / 'lua_path_bench.rs', '-o', work / 'driver']
                run(role + '/link-driver', command, source, build_env)
                identity['driver_codegen'] = list(map(str, command))
                identity['native_profile_verification'] = {'verified': True,
                    'source_profile': identity['native_release_profile'], 'environment_overrides': {},
                    'final_server': identity['actual_codegen']['server'], 'driver_argv': identity['driver_codegen'],
                    'runtime_inputs': identity['actual_codegen']}
                for kind, origin in [('server', Path(servers[0]['executable'])), ('driver', work / 'driver')]:
                    destination = build_dir / kind
                    shutil.copy2(origin, destination)
                    with destination.open('rb') as stream:
                        require(stream.read(4) == b'\x7fELF', 'measured artifact is not ELF')
                    destination.chmod(0o555)
                    identity['executables'][kind] = {'path': str(destination), 'sha256': sha(destination), 'bytes': destination.stat().st_size}
                identity['public_oracles'] = oracles(role=role, p=p, source=source, out=out, toolchain=toolchain,
                    env=build_env, run=run, runtime=runtime, libraries=libraries)
                checked = run(role + '/source-manifest-after', [sys.executable, 'tools/source_manifest.py', 'check'], source)
                require(json.loads(checked.read_text())['passed'] is True
                    and not git(source, 'status', '--porcelain=v1', '--untracked-files=all'), 'product sources changed during gates')
                identity['sources_unchanged'] = True
                retained_libraries = build_dir / 'runtime-libraries'
                retained_libraries.mkdir()
                for name, item in libraries.items():
                    destination = retained_libraries / (name + '.rlib')
                    shutil.copy2(item['path'], destination)
                    require(sha(destination) == item['sha256'], 'retained runtime input differs')
                    item['artifact_path'] = str(destination)
                retained = work / ('retained-target-' + role)
                target.rename(retained)
                identity['retained_target'] = str(retained)
                for entries in (identity['runtime_libraries'], identity['artifact_files']):
                    for name, item in entries.items():
                        original = Path(item.get('path', name))
                        item['retained_path'] = str(retained / original.relative_to(target))
                write(build_dir / 'identity.json', identity)
                manifest['builds'][role] = identity; save()
            require(signatures(artifacts['parent']) == signatures(artifacts['candidate']),
                'actual features/profile/dependency signatures differ')
            manifest['actual_artifact_signatures'] = {role: signatures(rows) for role, rows in artifacts.items()}
            manifest['features_profiles_dependency_identity_equal'] = True
            save()
            panels = []
            for comparison in ('AA', 'AB'):
                if comparison == 'AB':
                    require(manifest.get('aa_gate', {}).get('ab_allowed') is True, 'AB blocked until all 54 AA cases pass')
                    manifest['demand_ab_started'] = True; save()
                name = comparison.lower()
                panel = out / ('demand-' + name)
                analysis = out / ('demand-aa-analysis.json' if comparison == 'AA' else 'demand-comparison.json')
                command = [sys.executable, common / 'lua_demand_panel.py', '--protocol', common / 'demand_protocol.json',
                    '--output', panel, '--data-root', work / ('data-' + name),
                    '--parent-identity', out / 'parent/identity.json', '--peer-identity',
                    out / ('parent' if comparison == 'AA' else 'candidate') / 'identity.json',
                    '--server-cpus', server_cpus, '--driver-cpus', driver_cpus, '--comparison', comparison,
                    '--global-deadline-ns', str(deadline_ns)]
                analyze = [sys.executable, common / 'lua_demand_analyze.py', '--protocol', common / 'demand_protocol.json']
                if comparison == 'AB':
                    # AB is only accepted with a fresh reconstruction of the
                    # original AA in this same invocation, never an AA flag.
                    analyze += ['--input', panels[0]]
                analyze += ['--input', panel, '--output', analysis]
                try:
                    run('demand-' + name + '-panel', command, work, panel=True)
                except BaseException:
                    # No retry or threshold change. The raw panel and all files
                    # are already durable; bounded independent audit is optional.
                    try:
                        run('demand-' + name + '-partial-audit', analyze, work, timeout=120)
                    except BaseException:
                        pass
                    raise
                run('demand-' + name + '-analysis', analyze, work)
                summary = json.loads(analysis.read_text())
                require(summary.get('valid') is True, 'independent panel audit rejected evidence')
                panels.append(panel)
                check_binaries()
                if comparison == 'AA':
                    manifest['aa_gate'] = summary['aa_gate']; save()
                    if not summary['aa_gate']['ab_allowed']:
                        break
            require(all(sha(common / name) == value for name, value in manifest['common_files'].items()),
                'common tooling source changed during study')
            check_binaries()
            manifest.update(status='complete' if len(panels) == 2 else 'inconclusive',
                panel_order=[path.name for path in panels], finished_ns=time.monotonic_ns(),
                frozen_binaries_unchanged=True, startup_quantile_claim=False)
            save()
            return 0
        except BaseException as error:
            manifest.update(status='partial', error=repr(error), traceback=traceback.format_exc(),
                finished_ns=time.monotonic_ns(), no_retry=True)
            save()
            print(json.dumps({'status': 'partial', 'error': repr(error), 'output': str(out)}), file=sys.stderr, flush=True)
            return 1
        finally:
            # Keep the inventory line-streamed as evidence size grows.
            with (out / 'evidence-sha256.jsonl').open('w') as inventory:
                for path in sorted(out.rglob('*')):
                    if path.is_file() and path.name != 'evidence-sha256.jsonl':
                        inventory.write(json.dumps({'path': str(path.relative_to(out)),
                            'bytes': path.stat().st_size, 'sha256': sha(path)}) + '\n')


if __name__ == '__main__':
    raise SystemExit(main())
