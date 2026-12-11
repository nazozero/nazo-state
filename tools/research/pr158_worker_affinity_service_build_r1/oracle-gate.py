"""Build and run the fixed Worker R3 oracle roster; no performance measurement."""
import argparse
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import subprocess
import sys
import tarfile
import time
from urllib.parse import unquote

from common import digest, write_json
from build import EXPECTED_FEATURES, EXPECTED_SOURCES, cargo_stream, identify, wait_absent

HERE = Path(__file__).resolve().parent
COMMON = [
    'script::work::tests::panicking_worker_disconnects_before_releasing_its_claim',
    'script::work::tests::failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions',
    'script::work::tests::failed_dispatch_keeps_reactor_connections_alive',
    'script::work::tests::lifecycle::duplicate_installation_preserves_the_original_store_and_runtime_lifetime',
    'script::work::tests::lifecycle::linux_worker_keeps_runtime_affinity_after_the_first_reactor_is_pinned',
]
PRIVATE = [
    'script::work::start_tests::unused_worker_source_serves_ordinary_requests_and_drops_without_entering_a_view',
    'script::work::start_tests::first_start_failure_reaps_the_worker_and_allows_the_same_reactor_to_retry',
    'script::work::start_tests::terminal_shutdown_rejects_a_cold_handoff_without_entering_the_source',
    'script::work::start_tests::capture_failure_keeps_runtime_bind_kv_lua_and_source_release_available',
    'script::work::start_tests::already_inherited_mask_serves_first_lua_without_an_affinity_set_attempt',
]
WORKFLOW = 'pr158-worker-affinity-service-artifacts-r1.yml'
PROFILE = dict(opt_level='0', debuginfo=1, debug_assertions=True, overflow_checks=True)


def identity(repo):
    def read(*args):
        return subprocess.check_output(['git', '-C', str(repo), *args], text=True, timeout=60).strip()
    return dict(head=read('rev-parse', 'HEAD'), tree=read('rev-parse', 'HEAD^{tree}'),
                status=read('status', '--porcelain=v1', '--untracked-files=all'))


def list_contract(text, selected):
    lines = text.splitlines()
    names = [line[:-6] for line in lines if line.endswith(': test')]
    footer = [re.fullmatch(r'(\d+) tests?, (\d+) benchmarks?', line) for line in lines]
    footer = [match for match in footer if match]
    if (len(names) != len(set(names)) or len(footer) != 1
            or int(footer[0][1]) != len(names) or int(footer[0][2]) != 0
            or sorted(name for name in names if name.startswith('script::work::')) != sorted(selected)):
        raise ValueError('actual test ELF list does not contain the exact Worker R3 roster')
    return names


def result_contract(stdout, stderr, selected, all_names, role, affinity):
    combined = stdout + '\n' + stderr
    rows = re.findall(r'^test (script::work::\S+) \.\.\. (ok|FAILED|ignored)\s*$', combined, re.M)
    if sorted(rows) != sorted((name, 'ok') for name in selected):
        raise ValueError('one of the exact worker oracles failed, was absent, duplicated or ignored')
    totals = re.findall(
        r'^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; '
        r'(\d+) measured; (\d+) filtered out; finished in ([0-9.]+)s\s*$', combined, re.M)
    expected = ('ok', str(len(selected)), '0', '0', '0', str(len(all_names) - len(selected)))
    if len(totals) != 1 or totals[0][:6] != expected:
        raise ValueError('worker oracle actual totals do not match the listed same ELF')
    starts = re.findall(r'^running (\d+) tests?\s*$', combined, re.M)
    if starts != [str(len(selected))]:
        raise ValueError('worker oracle run header differs from the exact selection')
    matches = re.findall(
        r'^lua affinity oracle: runtime=(\[[0-9, ]*\]) reactor=(\[[0-9, ]*\]) '
        r'worker=(\[[0-9, ]*\]) multiple_cpus=(true|false)\s*$', combined, re.M)
    if len(matches) != 1:
        raise ValueError('missing or repeated actual same-process Linux affinity report')
    runtime, reactor, worker = [json.loads(value) for value in matches[0][:3]]
    for mask in (runtime, reactor, worker):
        if not mask or mask != sorted(set(mask)) or any(type(cpu) is not int or cpu < 0 for cpu in mask):
            raise ValueError('malformed actual CPU affinity mask')
    if (runtime != affinity or len(runtime) < 2 or worker != runtime
            or reactor != [runtime[0]] or matches[0][3] != 'true'):
        raise ValueError('actual affinity oracle did not establish runtime-mask preservation after narrowing')
    reports = {
        'capture_failure_eager_fallback': 'lua affinity fallback oracle: injected capture failure; bind/KV/Lua/drop succeeded',
        'same_mask_no_set': 'lua affinity same-mask oracle: real first/warm Lua; injected set denial; attempts=0',
    }
    report_counts = {key: combined.splitlines().count(value) for key, value in reports.items()}
    if any(count != int(role == 'worker') for count in report_counts.values()):
        raise ValueError('candidate-private fallback/same-mask observations differ from the role')
    return dict(test_results=[dict(name=name, result=result) for name, result in rows],
                passed=len(selected), failed=0, ignored=0, filtered=len(all_names) - len(selected),
                reported_test_seconds=float(totals[0][6]),
                affinity=dict(runtime=runtime, reactor=reactor, worker=worker, multiple_cpus=True),
                private_reports=report_counts,
                observation_scope='The original test assertions execute real first/warm requests and bounded retirement. Faults are cfg(test) injections, not actual OS denial. No timing/performance conclusion.')


def artifact_contract(rows, repo, target):
    selected = {}
    for name, is_test, relative in [('nazo_state', False, 'src/lib.rs'),
                                     ('nazo_state_server', True, 'crates/nazo-state-server/src/lib.rs')]:
        found = [row for row in rows if row['target']['name'] == name
                 and row['target']['kind'] == ['lib'] and row['profile']['test'] is is_test]
        if len(found) != 1:
            raise ValueError('test build lacks the unique expected first-party target: ' + name)
        row = found[0]
        if (row['profile'] != dict(PROFILE, test=is_test) or row['fresh'] is not False
                or sorted(row['features']) != EXPECTED_FEATURES[name]
                or Path(row['target']['src_path']).resolve() != (repo / relative).resolve()):
            raise ValueError('actual oracle source/features/debug profile differ: ' + name)
        selected[name] = row
    local = []
    for row in rows:
        package = row['package_id']
        if package.startswith('path+file://'):
            location, separator, fragment = package[len('path+file://'):].partition('#')
            if (not separator or not fragment or row['fresh'] is not False
                    or not Path(unquote(location)).resolve().is_relative_to(repo)
                    or not Path(row['target']['src_path']).resolve().is_relative_to(repo)):
                raise ValueError('invalid or cached local producer in the fresh oracle target')
            local.append(row)
    if not local:
        raise ValueError('no actual local producer artifacts')
    path = Path(selected['nazo_state_server']['executable']).resolve(strict=True)
    if not path.is_relative_to(target) or not path.is_file() or path.is_symlink():
        raise ValueError('test ELF lies outside its fresh owned target')
    libraries = sorted({str(Path(name).resolve(strict=True)) for row in rows
                        for name in row['filenames'] if name.endswith(('.rlib', '.so'))})
    if not libraries or any(not Path(name).is_relative_to(target) for name in libraries):
        raise ValueError('test dependency identity escaped the fresh owned target')
    return path, local, libraries, selected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ['repo', 'harness', 'target', 'output']:
        parser.add_argument('--' + name, required=True, type=Path)
    parser.add_argument('--role', required=True, choices=['parent', 'worker'])
    parser.add_argument('--expected-head', required=True)
    args = parser.parse_args()
    repo, harness, target, output = (getattr(args, name).resolve() for name in ['repo', 'harness', 'target', 'output'])
    for path in [target, output]:
        if any(path == source or source in path.parents or path in source.parents for source in [repo, harness]):
            parser.error('oracle target/output must be disjoint from both source checkouts')
    if target == output or target in output.parents or output in target.parents:
        parser.error('oracle target and evidence must be disjoint')
    output.mkdir(parents=True, exist_ok=False)
    selected = COMMON + (PRIVATE if args.role == 'worker' else [])
    record = dict(schema='pr158-worker-affinity-paired-oracle-gate-r1', role=args.role,
                  expected_head=args.expected_head, complete=False, product_benchmarks_executed=False,
                  expected_tests=selected, stages=[], error=None, artifacts_quiescent=False,
                  received_signals=[],
                  platform=platform.uname()._asdict(), started_unix=time.time(),
                  scope='Default full-feature server library correctness only; separate O0/debug1 test ELF. Not the normal O3 artifact or performance gate.')
    environment = dict(os.environ)
    for name in tuple(environment):
        if name.startswith('CARGO_PROFILE_') or name in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS',
                'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'RUSTC_BOOTSTRAP', 'RUST_TEST_THREADS',
                'RUSTC', 'CARGO', 'CARGO_BUILD_TARGET'):
            environment.pop(name)
    environment.update(CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
                       CARGO_PROFILE_DEV_DEBUG='1', CARGO_PROFILE_TEST_DEBUG='1', CARGO_TERM_COLOR='never')
    record['test_environment'] = {name: environment.get(name) for name in [
        'CARGO_TARGET_DIR', 'CARGO_BUILD_JOBS', 'CARGO_INCREMENTAL', 'CARGO_PROFILE_DEV_DEBUG',
        'CARGO_PROFILE_TEST_DEBUG', 'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER',
        'RUSTC_WORKSPACE_WRAPPER', 'RUSTC_BOOTSTRAP']}

    def save():
        write_json(output / 'oracle-execution.json', record)

    closing = False

    def interrupted(number, _frame):
        record['received_signals'].append(dict(number=number, unix=time.time()))
        if not closing:
            raise InterruptedError('oracle gate received signal ' + str(number))

    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    save()

    def execute(label, argv, timeout):
        nonlocal closing
        stdout_path, stderr_path = output / (label + '.stdout'), output / (label + '.stderr')
        stage = dict(label=label, argv=argv, cwd=str(repo), timeout_seconds=timeout,
                     spawn_attempted=False, pid=None, owned_process_group=None, returncode=None,
                     complete=False, error=None, stdout=str(stdout_path), stderr=str(stderr_path),
                     cleanup=dict(waited=False, group_absent=False, killed_live_group=False))
        record['stages'].append(stage)
        child = None
        start = time.monotonic_ns()
        save()
        try:
            with stdout_path.open('xb') as stdout, stderr_path.open('xb') as stderr:
                try:
                    stage['spawn_attempted'] = True
                    save()
                    child = subprocess.Popen(argv, cwd=repo, env=environment, stdout=stdout,
                                             stderr=stderr, start_new_session=True)
                    stage['pid'] = child.pid
                    stage['owned_process_group'] = child.pid
                    save()
                    stage['returncode'] = child.wait(timeout=timeout)
                    if stage['returncode'] != 0:
                        raise RuntimeError(label + ' exited ' + str(stage['returncode']))
                    stage['complete'] = True
                finally:
                    closing = True
                    try:
                        if child is not None:
                            if child.poll() is None:
                                try:
                                    os.killpg(child.pid, signal.SIGKILL)
                                    stage['cleanup']['killed_live_group'] = True
                                except ProcessLookupError:
                                    pass
                            stage['returncode'] = child.wait()
                            stage['cleanup']['waited'] = True
                            stage['cleanup']['group_absent'] = wait_absent(child.pid)
                        else:
                            stage['cleanup']['no_child_started'] = not stage['spawn_attempted']
                        stage['elapsed_ns'] = time.monotonic_ns() - start
                    finally:
                        closing = False
        except BaseException as error:
            stage['error'] = dict(type=type(error).__name__, message=str(error))
            stage['complete'] = False
            raise
        finally:
            save()
        if not stage['cleanup']['waited'] or not stage['cleanup']['group_absent']:
            stage['complete'] = False
            stage['error'] = dict(type='RuntimeError', message='owned group quiescence unproven')
            save()
            raise RuntimeError('oracle stage writers are not proven quiescent')
        return stdout_path, stderr_path

    try:
        if sys.platform != 'linux':
            raise ValueError('this paired actual-mask oracle gate requires Linux')
        affinity = sorted(os.sched_getaffinity(0))
        record['gate_affinity'] = affinity
        if len(affinity) < 2:
            raise ValueError('at least two available logical CPUs are required to prove widening')
        products = json.loads((HERE / 'products.json').read_text())['roles']
        source = identity(repo)
        record['source'] = source
        if (args.expected_head != products[args.role]['head'] or source['head'] != args.expected_head
                or source['tree'] != products[args.role]['tree'] or source['status']
                or EXPECTED_SOURCES.get(source['head']) != source['tree']):
            raise ValueError('exact worker pair source identity differs')
        pins = json.loads((HERE / 'source-pins.json').read_text())
        for name, item in pins.items():
            if identify(HERE / name) != item:
                raise ValueError('frozen helper changed: ' + name)
        if (HERE != harness / 'tools/research/pr158_worker_affinity_service_build_r1'
                or digest(HERE / WORKFLOW) != digest(harness / '.github/workflows' / WORKFLOW)):
            raise ValueError('oracle helper deployment or workflow copies differ')
        record['source_pins'] = pins
        record['source_pins_sha256'] = digest(HERE / 'source-pins.json')
        record['harness_source'] = identity(harness)
        target.mkdir(parents=True, exist_ok=False)
        record['target_fresh_created'] = True
        save()
        rustc_out, _ = execute('rustc-version', ['rustc', '-Vv'], 60)
        compiler = rustc_out.read_text()
        if ('release: 1.100.0\n' not in compiler or
                'commit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a\n' not in compiler):
            raise ValueError('oracle compiler identity differs')
        record['compiler'] = compiler
        manifest_out, _ = execute('source-manifest', [sys.executable, str(repo / 'tools/source_manifest.py'), 'check'], 120)
        source_manifest = json.loads(manifest_out.read_text())
        if source_manifest.get('passed') is not True or source_manifest.get('failures'):
            raise ValueError('complete source manifest check failed')
        record['source_manifest_check'] = source_manifest
        cargo_out, _ = execute('test-build', ['cargo', 'test', '--offline', '--locked',
            '-p', 'nazo-state-server', '--lib', '--no-run', '--message-format=json-render-diagnostics'], 1800)
        rows = cargo_stream(cargo_out)
        elf, local, libraries, selected_rows = artifact_contract(rows, repo, target)
        dependency_identity = {path: identify(path) for path in libraries}
        original_elf_identity = identify(elf)
        frozen_elf = output / 'server-lib-tests'
        shutil.copy2(elf, frozen_elf)
        if identify(frozen_elf) != original_elf_identity:
            raise ValueError('frozen test ELF differs from the actual Cargo executable')
        record['test_build'] = dict(artifacts=rows, local_producer_artifacts=local,
                                   selected_artifacts=selected_rows, dependency_identities=dependency_identity,
                                   elf=dict(path=str(elf), **original_elf_identity),
                                   frozen_elf=dict(path=str(frozen_elf), **original_elf_identity))
        save()
        listing, _ = execute('test-list', [str(frozen_elf), '--list'], 60)
        all_names = list_contract(listing.read_text(), selected)
        record['listed_tests'] = all_names
        save()
        stdout, stderr = execute('worker-oracles', [str(frozen_elf), 'script::work::',
                                 '--show-output', '--test-threads=1'], 300)
        record['actual_oracles'] = result_contract(stdout.read_text(), stderr.read_text(),
                                                   selected, all_names, args.role, affinity)
        if (identity(repo) != source or sorted(os.sched_getaffinity(0)) != affinity
                or identify(elf) != original_elf_identity or identify(frozen_elf) != original_elf_identity
                or {path: identify(path) for path in libraries} != dependency_identity):
            raise ValueError('source, test ELF, dependencies or gate affinity changed during the oracle run')
        record['source_test_elf_dependencies_and_gate_affinity_unchanged'] = True
        record['complete'] = True
    except BaseException as error:
        record['error'] = dict(type=type(error).__name__, message=str(error))
        record['complete'] = False
    finally:
        closing = True
        stages = record['stages']
        record['artifacts_quiescent'] = all(not stage['spawn_attempted'] or
            (stage['cleanup']['waited'] and stage['cleanup']['group_absent']) for stage in stages)
        if not record['artifacts_quiescent']:
            record['complete'] = False
            record['ownership_review_required'] = True
            if record['error'] is None:
                record['error'] = dict(type='RuntimeError', message='owned stage quiescence unproven')
        record['archive_policy'] = ('quiescent_oracle_evidence' if record['artifacts_quiescent']
                                    else 'top_level_failure_receipt_only')
        record['finished_unix'] = time.time()
        save()
        try:
            files = [output / 'oracle-execution.json']
            if record['artifacts_quiescent']:
                files = sorted(path for path in output.rglob('*') if path.is_file() and not path.is_symlink())
            inventory = [dict(path=str(path.relative_to(output)), **identify(path)) for path in files]
            write_json(output / 'inventory.json', dict(role=args.role, complete=record['complete'],
                       archive_policy=record['archive_policy'], files=inventory))
            files.append(output / 'inventory.json')
            bundle = output.with_name(output.name + '.tar.gz')
            pending = bundle.with_name(bundle.name + '.pending')
            with tarfile.open(pending, 'w:gz', compresslevel=1) as archive:
                for path in files:
                    archive.add(path, arcname=str(Path(args.role) / path.relative_to(output)), recursive=False)
            pending.replace(bundle)
            write_json(output.with_name(output.name + '.archive.json'), dict(role=args.role,
                       complete=record['complete'], archive_policy=record['archive_policy'], **identify(bundle)))
        except BaseException as error:
            record['archive_failure'] = dict(type=type(error).__name__, message=str(error))
            record['complete'] = False
            save()
            raise
    if not record['complete']:
        print(json.dumps(record['error']), file=sys.stderr)
        raise SystemExit(1)


if __name__ == '__main__':
    main()
