#!/usr/bin/env python3
"""Reuse exact native ELF bytes after a same-job independent compiled-input gate.

No Rust toolchain, product compilation, source checkout, or old measurement is
reused as a new observation. The old failed evidence remains an immutable origin.
All 108 full-contract smoke cells precede fresh complete AA and (only if admitted)
AB panels, under the unchanged 270-minute budget and 180-second cell deadline.
"""
import argparse
import copy
import fcntl
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import platform
import shutil
import stat
import subprocess
import sys
import time
import traceback
import zipfile

import lua_demand_analyze as analysis
from lua_demand_ci import bounded_timeout, guest_cpu_topology, require_guest_partition, terminate_group
from lua_demand_fetch_origin import ORIGIN
from lua_research import digest as sha, now

PREFIX = 'demand-performance-evidence/'
AUDIT_FILES = ('demand_compiled_gate.py', 'demand_source.py')
BODY_ROLES = ('parent', 'candidate')
BODY_KINDS = ('driver', 'server')
SMOKE_SCOPE = 'contract-only-no-adoption'
MAX_SMALL_FILE = 32 * 1024**2
MAX_SMALL_TOTAL = 128 * 1024**2


def require(condition, message):
    if not condition:
        raise ValueError(message)


def write(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def identity(path):
    path = Path(path)
    return {'bytes': path.stat().st_size, 'sha256': sha(path)}


def reference(path, root):
    path, root = Path(path).resolve(), Path(root).resolve()
    require(path.is_relative_to(root) and path.is_file(), 'evidence reference escaped output')
    return {'path': str(path.relative_to(root)), **identity(path)}


def safe_name(name):
    path = PurePosixPath(name)
    require(isinstance(name, str) and bool(name) and not path.is_absolute()
        and str(path) == name and '..' not in path.parts and '\\' not in name and '\x00' not in name,
        'unsafe retained evidence member')
    return path


def gate_sources(repo):
    expected = analysis.REUSE_GATE_SOURCES
    require(isinstance(expected, dict) and set(expected) == set(AUDIT_FILES),
        'compiled-input gate sources have not been frozen')
    files = {}
    for name in AUDIT_FILES:
        path = repo / 'tools/redis_compat/independent_evidence_audit' / name
        require(identity(path) == expected[name], 'independent compiled-input gate source differs: ' + name)
        files[name] = path
    return files


def verify_gate(origin, p):
    receipt = json.loads((origin / 'receipt.json').read_text())
    require(receipt.get('schema') == 'pr158.independent-demand-compiled-input-gate.v1'
        and receipt.get('status') == 'verified-compiled-inputs' and receipt.get('findings') == [],
        'independent original compiled-input gate failed')
    for key, expected in {'source_run': ORIGIN['run_id'], 'source_head': ORIGIN['head_sha'],
        'source_artifact_id': ORIGIN['artifact_id'], 'source_conclusion': 'failure',
        'accepted_measurement_cells': 0, 'candidate_AB_executed': False,
        'product_executed_by_gate': False, 'actual_ELF_bodies_verified': 4,
        'actual_runtime_rlib_bodies_verified': 10, 'actual_public_exacts_verified': 4}.items():
        require(type(receipt.get(key)) is type(expected) and receipt[key] == expected,
            'compiled-input gate boundary differs: ' + key)
    require(receipt['archive'] == {'bytes': ORIGIN['archive_bytes'], 'sha256': ORIGIN['archive_sha256'],
        'independently_rehashed_by_this_gate': True}, 'gate did not rehash the actual original ZIP')
    require(receipt['original_manifest'] == {key: analysis.REUSE_ORIGIN['manifest'][key]
        for key in ('bytes', 'sha256')}, 'original manifest anchor differs')
    require(receipt['protocol']['sha256'] == analysis.REUSE_ORIGIN['protocol_raw_sha256']
        and receipt['protocol']['canonical_sha256'] == analysis.PROTOCOL_SHA256,
        'gate protocol differs from frozen study')
    require(receipt['tool_sources'] == analysis.REUSE_GATE_SOURCES, 'gate tool identities differ')
    sidecar = origin / 'compiled-identities.json'
    require(identity(sidecar) == receipt['compiled_identities'], 'compiled input sidecar differs')
    compiled = json.loads(sidecar.read_text())
    require(set(compiled) == set(BODY_ROLES), 'compiled role inventory differs')
    for role, value in compiled.items():
        require(value['commit'] == p[role + '_commit'] and value['tree'] == p[role + '_tree'],
            'compiled source differs: ' + role)
        require(set(value['executables']) == set(BODY_KINDS) and len(value['runtime_bodies']) == 5
            and len(value['public_exacts']) == 2, 'compiled executable/runtime/public inventory differs')
        for kind, item in value['executables'].items():
            require(item['member'] == PREFIX + role + '/' + kind and item['kind'] == 'elf'
                and item['magic_checked'] is True and item['body_rehashed'] is True,
                'compiled executable was not verified from its original member')
        for item in value['runtime_bodies'].values():
            require(item['member'].startswith(PREFIX + role + '/runtime-libraries/')
                and item['kind'] == 'rlib' and item['magic_checked'] is True and item['body_rehashed'] is True,
                'runtime input was not body-verified')
        require(all(item['passed'] == 1 and item['failed'] == 0 for item in value['public_exacts']),
            'original public executions did not pass')
    return receipt, compiled


def copy_stream(stream, destination, expected, *, executable=False):
    destination.parent.mkdir(parents=True, exist_ok=True)
    require(not destination.exists(), 'retained evidence cannot be overwritten: ' + str(destination))
    digest = hashlib.sha256(); length = 0; prefix = b''
    with destination.open('xb') as output:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            if not length:
                prefix = block[:4]
            length += len(block)
            require(length <= expected['bytes'], 'retained body exceeds its verified size')
            digest.update(block); output.write(block)
    require({'bytes': length, 'sha256': digest.hexdigest()} == expected,
        'retained bytes differ from verified original')
    if executable:
        require(prefix == b'\x7fELF', 'retained executable is not ELF')
        destination.chmod(0o555)


def retain_origin(archive, origin, compiled):
    """Retain raw small provenance once; omit the 14 independently hashed bodies.

    The four executable bodies are copied separately to their only new execution
    paths. The ten rlibs remain in the fixed original artifact, not duplicated.
    This directory is evidence, never a product source checkout or build input.
    """
    bodies = {item['member'] for value in compiled.values()
        for group in ('executables', 'runtime_bodies') for item in value[group].values()}
    require(len(bodies) == 14, 'compiled body inventory aliases a member')
    count = total = 0
    with zipfile.ZipFile(archive) as source:
        seen = set()
        for item in source.infolist():
            name = item.filename.rstrip('/') if item.is_dir() else item.filename
            safe_name(name)
            require(name not in seen and not item.flag_bits & 1, 'duplicate/encrypted original member')
            seen.add(name)
            require(stat.S_IFMT(item.external_attr >> 16) in (0, stat.S_IFREG, stat.S_IFDIR),
                'nonregular original member')
            if item.is_dir():
                continue
            if item.filename in bodies:
                continue
            require(item.file_size <= MAX_SMALL_FILE, 'unexpected large provenance member')
            total += item.file_size
            require(total <= MAX_SMALL_TOTAL, 'small provenance exceeds its declared bound')
            # upload-artifact also retained the old job's preflight directory.
            # Keep those authenticated original small files as evidence without
            # placing them inside the old performance root or rewriting paths.
            relative = (safe_name(item.filename[len(PREFIX):]) if item.filename.startswith(PREFIX)
                else PurePosixPath('archive-extras') / safe_name(item.filename))
            destination = origin / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            require(not destination.exists(), 'original evidence collides with gate output')
            with source.open(item) as stream, destination.open('xb') as output:
                shutil.copyfileobj(stream, output, length=1024 * 1024)
            require(destination.stat().st_size == item.file_size, 'original evidence copy was truncated')
            count += 1
    require(bodies <= seen, 'a verified compiled body disappeared')
    return {'small_files': count, 'small_bytes': total, 'compiled_bodies_duplicated_in_origin': 0}


def relocate_executables(archive, out, original, compiled):
    builds = copy.deepcopy(original['builds'])
    mapping = {}
    with zipfile.ZipFile(archive) as source:
        for role in BODY_ROLES:
            mapping[role] = {}
            for kind in BODY_KINDS:
                prior = original['builds'][role]['executables'][kind]
                body = compiled[role]['executables'][kind]
                expected = {key: body[key] for key in ('bytes', 'sha256')}
                require(expected == {key: prior[key] for key in expected},
                    'original build and independent body identity differ')
                destination = out / role / kind
                with source.open(body['member']) as stream:
                    copy_stream(stream, destination, expected, executable=True)
                builds[role]['executables'][kind] = {'path': str(destination), **expected}
                mapping[role][kind] = {'origin_path': prior['path'], 'new_path': str(destination), **expected}
            write(out / role / 'identity.json', builds[role])
    return builds, mapping


def prepare_common(repo, common, p, audit_files):
    common.mkdir()
    tooling = repo / 'tools/redis_compat'
    for path in sorted(tooling.glob('*.py')):
        shutil.copyfile(path, common / path.name)
    for name, path in audit_files.items():
        shutil.copyfile(path, common / name)
    for name in ('demand_protocol.json', 'cache_protocol.json', 'evalsha_protocol.json', 'completion_protocol.json'):
        shutil.copyfile(tooling / name, common / name)
    require(analysis.load_protocol(common / 'demand_protocol.json') == p, 'copied current protocol changed')


def retain_rust_inputs(repo, common, original):
    sources = original['builds']['parent']['common_driver_sources']
    require(sources == original['builds']['candidate']['common_driver_sources'] and len(sources) == 7,
        'original seven common Rust inputs differ')
    for name, expected in sources.items():
        safe_name(name)
        require(name.endswith('.rs'), 'non-Rust common driver input')
        destination = common / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        require(not destination.exists(), 'new common directory already has a Rust source')
        command = ['git', '-C', str(repo), 'show', ORIGIN['head_sha']
            + ':crates/nazo-state-server/examples/' + name]
        with destination.open('xb') as stream:
            subprocess.run(command, stdout=stream, stderr=subprocess.PIPE, check=True)
        require(sha(destination) == expected, 'native original Rust source does not match its compiled input')


def run_stages(run, p, common, out, work, manifest, save, check_binaries):
    """A fixed, nonretrying transition graph; smoke cannot satisfy the AA gate."""
    panels = []
    for comparison in ('SMOKE', 'AA', 'AB'):
        if comparison == 'AA':
            require(manifest.get('smoke_gate', {}).get('status') == 'passed',
                'all 108 complete smoke contracts must pass before AA')
        if comparison == 'AB':
            require(manifest.get('aa_gate', {}).get('ab_allowed') is True,
                'AB blocked until all 54 fresh AA cases and order strata pass')
            manifest['demand_ab_started'] = True; save()
        name = comparison.lower()
        panel = out / ('demand-' + name)
        output = out / ('demand-comparison.json' if comparison == 'AB' else 'demand-' + name + '-analysis.json')
        command = [sys.executable, common / 'lua_demand_panel.py', '--protocol', common / 'demand_protocol.json',
            '--output', panel, '--data-root', work / ('data-' + name),
            '--parent-identity', out / 'parent/identity.json', '--peer-identity',
            out / ('parent' if comparison == 'AA' else 'candidate') / 'identity.json',
            '--server-cpus', manifest['server_cpus'], '--driver-cpus', manifest['driver_cpus'],
            '--comparison', comparison, '--global-deadline-ns', str(manifest['global_deadline_ns'])]
        run('demand-' + name + '-panel', command, work, panel=True)
        analyzer = common / ('lua_demand_smoke.py' if comparison == 'SMOKE' else 'lua_demand_analyze.py')
        analyze = [sys.executable, analyzer, '--protocol', common / 'demand_protocol.json']
        if comparison == 'AB':
            analyze += ['--input', out / 'demand-aa']
        analyze += ['--input', panel, '--output', output]
        run('demand-' + name + '-analysis', analyze, work)
        summary = json.loads(output.read_text())
        require(summary.get('valid') is True, 'raw contract or panel audit rejected evidence')
        check_binaries()
        if comparison == 'SMOKE':
            require(summary.get('comparison') == 'SMOKE' and summary.get('scope') == SMOKE_SCOPE
                and type(summary.get('cells')) is int and summary['cells'] == 108
                and summary.get('no_adoption') is True, 'incomplete or mislabeled contract smoke')
            manifest['smoke_gate'] = {'status': 'passed', 'scope': SMOKE_SCOPE, 'cells': 108,
                'no_adoption': True, 'analysis': reference(output, out)}
            save()
        else:
            panels.append(panel)
            if comparison == 'AA':
                manifest['aa_gate'] = summary['aa_gate']; save()
                if not summary['aa_gate']['ab_allowed']:
                    break
    return panels


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('repository', 'output', 'protocol'):
        parser.add_argument('--' + name, type=Path, required=True)
    args = parser.parse_args()
    p = analysis.load_protocol(args.protocol)
    started_ns = time.monotonic_ns()
    deadline_ns = started_ns + p['budgets']['global_soft_seconds'] * 1_000_000_000
    require(p['budgets']['global_soft_seconds'] == 16200 and p['budgets']['case_timeout_seconds'] == 180,
        'frozen prospective budget differs')
    require(sys.platform == 'linux', 'Linux process clocks and observed CPU topology required')
    repo, out = args.repository.resolve(), args.output.resolve()
    work = Path(os.environ['RUNNER_TEMP']).resolve() / 'pr158-lua-demand-reuse'
    require(not work.exists() and not out.exists(), 'existing work or evidence cannot be overwritten')
    require(not any(a.is_relative_to(b) for a, b in ((out, work), (work, out), (repo, work), (work, repo),
        (out, repo), (repo, out))),
        'repository, evidence and temporary data must be independent')
    audits = gate_sources(repo)
    with (work.parent / 'pr158-lua-heavy.lock').open('a+') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        work.mkdir(); out.mkdir(parents=True)
        env = os.environ.copy(); env.pop('GH_TOKEN', None)
        removed = [key for key in env if key == 'CARGO' or key.startswith(('CARGO_', 'RUST'))]
        for key in removed:
            del env[key]
        env['PYTHONDONTWRITEBYTECODE'] = '1'
        manifest = {'schema': 'pr158.lua-demand-ci.v1', 'status': 'running', 'protocol': p,
            'started_ns': started_ns, 'global_deadline_ns': deadline_ns, 'started': now(),
            'runner': list(platform.uname()), 'commands': [], 'builds': {},
            'demand_ab_started': False, 'no_retry': True, 'native_profile_overrides': {},
            'build_scope': 'exact old native ELF reused; no product compilation or public-test rerun on this host',
            'execution_environment': {'PYTHONDONTWRITEBYTECODE': '1'},
            'removed_runtime_environment_names': sorted(removed),
            'source_rust_scope': 'all seven common Rust files from native Git at the original ELF study commit'}

        def save():
            write(out / 'manifest.json', manifest)

        def run(name, command, cwd, run_env=None, panel=False):
            require(not any(item['name'] == name for item in manifest['commands']), 'named command retry forbidden')
            stdout, stderr = out / (name + '.stdout'), out / (name + '.stderr')
            stdout.parent.mkdir(parents=True, exist_ok=True)
            entry = {'name': name, 'command': list(map(str, command)), 'cwd': str(cwd),
                'started_ns': time.monotonic_ns()}
            manifest['commands'].append(entry); save()
            print(json.dumps({'status': name, 'utc': now()}), flush=True)
            try:
                limit = bounded_timeout(deadline_ns, cleanup_grace=20 if panel else 0)
                with stdout.open('xb') as output, stderr.open('xb') as errors:
                    process = subprocess.Popen(entry['command'], cwd=cwd, env=run_env or env,
                        stdout=output, stderr=errors, pass_fds=(lock.fileno(),), start_new_session=True)
                    try:
                        entry['exit_code'] = process.wait(timeout=limit)
                    except BaseException:
                        terminate_group(process)
                        raise
                require(entry['exit_code'] == 0, name + ' failed; all partial raw evidence retained without retry')
            except BaseException as error:
                entry.update(error=repr(error), timed_out=isinstance(error, subprocess.TimeoutExpired))
                raise
            finally:
                entry['finished_ns'] = time.monotonic_ns()
                for label, path in (('stdout', stdout), ('stderr', stderr)):
                    if path.exists():
                        entry[label] = {'path': str(path), **identity(path)}
                save()

        def check_binaries():
            for build in manifest['builds'].values():
                for item in build['executables'].values():
                    require(identity(item['path']) == {key: item[key] for key in ('bytes', 'sha256')},
                        'reused measured ELF changed')

        try:
            save()
            topology = guest_cpu_topology(sorted(os.sched_getaffinity(0)))
            write(out / 'cpu-topology.json', topology)
            manifest.update(affinity=topology['allowed_cpus'], cpu_topology=topology,
                cpuinfo=Path('/proc/cpuinfo').read_text())
            manifest['server_cpus'], manifest['driver_cpus'] = require_guest_partition(topology)
            common = out / 'common'
            prepare_common(repo, common, p, audits)
            save()
            fetch_env = env.copy(); fetch_env['GH_TOKEN'] = os.environ['GH_TOKEN']
            download = work / 'download'
            try:
                run('origin-download', [sys.executable, common / 'lua_demand_fetch_origin.py',
                    '--output', download], work, run_env=fetch_env)
            finally:
                fetch_env.pop('GH_TOKEN', None)
                provenance = out / 'origin-download'
                provenance.mkdir(exist_ok=True)
                if download.exists():
                    for path in download.glob('*.json'):
                        shutil.copyfile(path, provenance / path.name)
            archive = download / 'source.zip'
            origin = out / 'origin'
            run('origin-compiled-gate', [sys.executable, common / 'demand_compiled_gate.py', '--archive', archive,
                '--repository', repo, '--output', origin], work)
            _, compiled = verify_gate(origin, p)
            copied = retain_origin(archive, origin, compiled)
            shutil.copyfile(origin / 'receipt.json', origin / 'source-audit.json')
            original = json.loads((origin / 'manifest.json').read_text())
            require(original['protocol'] == p and 'artifact_reuse' not in original,
                'original protocol changed or recursive reuse attempted')
            for key in ('manifest', 'metadata'):
                retained = out / analysis.REUSE_ORIGIN[key]['path']
                require(reference(retained, out) == analysis.REUSE_ORIGIN[key], 'frozen original ' + key + ' changed')
            builds, mapped = relocate_executables(archive, out, original, compiled)
            retain_rust_inputs(repo, common, original)
            for filename in ('private-correctness-receipt.json', 'private-independent-audit.json', 'candidate.diff'):
                shutil.copyfile(origin / filename, out / filename)
            for key in ('source_proof', 'private_correctness_gate', 'private_correctness_audit', 'rustc', 'cargo',
                'candidate_diff_sha256', 'actual_artifact_signatures', 'features_profiles_dependency_identity_equal',
                'source_directory', 'target_directory', 'environment', 'removed_environment_names'):
                manifest[key] = copy.deepcopy(original[key])
            manifest['builds'] = builds
            manifest['common_files'] = {str(path.relative_to(common)): sha(path)
                for path in sorted(common.rglob('*')) if path.is_file()}
            manifest['artifact_reuse'] = {'schema': 'pr158.lua-demand-artifact-reuse.v1',
                'origin': {key: copy.deepcopy(analysis.REUSE_ORIGIN[key]) for key in
                    ('study_commit', 'run_id', 'artifact_id', 'archive_sha256', 'manifest', 'metadata')},
                'executables': mapped, 'verified_ns': time.monotonic_ns(),
                'retention': copied, 'build_clocks_scope': 'unchanged original host only; never compared with new monotonic clocks'}
            manifest['artifact_reuse']['origin'].update(source_audit=reference(origin / 'source-audit.json', out),
                compiled_identities=reference(origin / 'compiled-identities.json', out))
            save(); check_binaries()
            disk = shutil.disk_usage(work)
            manifest['storage_preflight'] = {'path': str(work), 'observed_ns': time.monotonic_ns(),
                'total_bytes': disk.total, 'used_bytes': disk.used, 'free_bytes': disk.free,
                'minimum_free_bytes': 8 * 1024**3,
                'scope': 'before all smoke and fresh panels; conservative gate, not a capacity guarantee'}
            save()
            require(disk.free >= 8 * 1024**3, 'less than 8 GiB free for full smoke and fresh study')
            panels = run_stages(run, p, common, out, work, manifest, save, check_binaries)
            require(all(sha(common / name) == expected for name, expected in manifest['common_files'].items()),
                'common source changed during smoke or measurements')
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
            with (out / 'evidence-sha256.jsonl').open('w') as inventory:
                for path in sorted(out.rglob('*')):
                    if path.is_file() and path != out / 'evidence-sha256.jsonl':
                        inventory.write(json.dumps({'path': str(path.relative_to(out)), **identity(path)}) + '\n')


if __name__ == '__main__':
    raise SystemExit(main())
