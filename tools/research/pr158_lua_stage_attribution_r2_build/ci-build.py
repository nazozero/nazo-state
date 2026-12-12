"""Build exact CI sources; archive only after their owned writers have stopped."""
import argparse
import hashlib
import json
import os
import platform
import signal
import subprocess
import sys
import tarfile
import time
from pathlib import Path

TOP_TIMEOUT = 70 * 60
FULL_STAGE_TIMEOUT = 60 * 60


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def atomic_json(path, value):
    path = Path(path)
    pending = path.with_name(path.name + '.tmp')
    pending.write_text(json.dumps(value, indent=2) + '\n')
    pending.replace(path)


def group_exists(group):
    try:
        os.killpg(group, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return None
    return True


def absent_after_wait(groups, seconds=5):
    until = time.monotonic() + seconds
    while True:
        states = {str(group): group_exists(group) for group in groups}
        if all(value is False for value in states.values()) or time.monotonic() >= until:
            return states
        time.sleep(0.1)


def main():
    parser = argparse.ArgumentParser()
    for name in ['repo', 'harness', 'target', 'output']:
        parser.add_argument('--' + name, required=True, type=Path)
    parser.add_argument('--role', required=True, choices=['parent', 'native'])
    parser.add_argument('--expected-head', required=True)
    args = parser.parse_args()
    repo, harness, target, out = (getattr(args, name).resolve()
                                 for name in ['repo', 'harness', 'target', 'output'])
    out.mkdir(parents=True, exist_ok=False)
    artifact = out / 'build'
    record = dict(schema='pr158-ci-lua-stage-attribution-r2-o3-build', role=args.role,
                  expected_head=args.expected_head, actual_head=None, compiler=None,
                  platform=platform.uname()._asdict(), complete=False,
                  product_benchmarks_executed=False, started_unix=time.time(),
                  top_timeout_seconds=TOP_TIMEOUT,
                  full_stage_timeout_seconds=FULL_STAGE_TIMEOUT,
                  source_contract='Checked-in release O3 ThinLTO debug1, CGU1/jobs1/full default; U has no research cfg, D only adds the fixed diagnostic cfg/declaration. Original five driver sources/flags and six-ELF recipe are unchanged. D is diagnostic, not normal acceptance.',
                  command=None, spawn_attempted=False, owned_process_group=None, exit_code=None, timed_out=False,
                  error=None, signals=[], cleanup=None, build_artifacts_quiescent=False)
    child = None
    start = time.monotonic()
    closing = False

    def save():
        atomic_json(out / 'ci-execution.json', record)

    def interrupted(number, _frame):
        record['signals'].append(dict(number=number, unix=time.time()))
        if not closing:
            raise InterruptedError('CI wrapper received signal ' + str(number))

    signal.signal(signal.SIGINT, interrupted)
    signal.signal(signal.SIGTERM, interrupted)
    save()
    try:
        for path in [harness, target, out]:
            if path == repo or repo in path.parents:
                raise ValueError('source must not own helper/cache/output directories')
        if target == out or target in out.parents or out in target.parents:
            raise ValueError('target and evidence must be disjoint')
        head = subprocess.check_output(['git', '-C', str(repo), 'rev-parse', 'HEAD'],
                                       text=True, timeout=60).strip()
        record['actual_head'] = head
        expected_products = {
            'parent': ('efc426a2f78de50981b067a648032b088471257d', 'b2009836162972afd37b4fcb2a57fc17f5d1b233'),
            'native': ('07370db45228985e0f85d4d4a187cff960578570', '93d22dee7285434d62d9045090a9fec7dbe28dcc'),
        }
        record['actual_tree'] = subprocess.check_output(
            ['git', '-C', str(repo), 'rev-parse', 'HEAD^{tree}'], text=True, timeout=60).strip()
        assert (head, record['actual_tree']) == expected_products[args.role]
        assert head == args.expected_head
        expected_parents = {
            'parent': ['493ae079bae68d83fcee81c67a25ab261b977554'],
            'native': ['efc426a2f78de50981b067a648032b088471257d'],
        }
        record['actual_parents'] = subprocess.check_output(
            ['git', '-C', str(repo), 'rev-list', '--parents', '-n', '1', 'HEAD'],
            text=True, timeout=60).split()[1:]
        assert record['actual_parents'] == expected_parents[args.role]
        record['diagnostic_only'] = args.role == 'native'
        source_root = harness / 'tools/research/pr158_lua_stage_attribution_r2_build'
        pins_path = source_root / 'source-pins.json'
        source_pins = json.loads(pins_path.read_text())
        assert source_pins and all(sha(source_root / name) == row['sha256']
            and (source_root / name).stat().st_size == row['bytes'] for name, row in source_pins.items())
        workflow_name = 'pr158-lua-stage-attribution-r2-gates.yml'
        assert sha(source_root / workflow_name) == sha(harness / '.github/workflows' / workflow_name)
        record['source_pins_sha256'] = sha(pins_path)
        record['actual_source_pins'] = source_pins
        assert not subprocess.check_output(['git', '-C', str(repo), 'status', '--porcelain'],
                                           text=True, timeout=60).strip()
        actual_rustc = subprocess.check_output(['rustc', '-Vv'], text=True, timeout=60)
        record['compiler'] = actual_rustc
        assert 'release: 1.100.0\n' in actual_rustc and '0ef1bc386' in actual_rustc
        runtime = dict(os_release=Path('/etc/os-release').read_text(),
                       glibc=subprocess.check_output(['ldd', '--version'], text=True, timeout=60),
                       linker=subprocess.check_output(['ld', '--version'], text=True, timeout=60))
        record['system_runtime'] = runtime
        save()
        assert 'VERSION_ID="24.04"' in runtime['os_release']
        assert '2.39' in runtime['glibc'].splitlines()[0]
        original = harness / 'tools/redis_compat/pr158_performance'
        helper = harness / 'tools/research/pr158_lua_stage_attribution_r2_build'
        command = [sys.executable, str(helper / 'build.py'), '--repo', str(repo),
                   '--output', str(artifact), '--target-dir', str(target),
                   '--frozen-harness', str(original), '--jobs', '1',
                   '--timeout', str(FULL_STAGE_TIMEOUT)]
        record['command'] = command
        record['harness_head'] = subprocess.check_output(
            ['git', '-C', str(harness), 'rev-parse', 'HEAD'], text=True, timeout=60).strip()
        record['ci_wrapper_sha256'] = sha(__file__)
        record['original_builder_sha256'] = sha(original / 'build.py')
        record['service_builder_sha256'] = sha(helper / 'build.py')
        assert record['original_builder_sha256'] == json.loads(
            (helper / 'frozen-originals.json').read_text())['build.py']
        save()
        with (out / 'build-driver.stdout').open('xb') as stdout, (out / 'build-driver.stderr').open('xb') as stderr:
            record['spawn_attempted'] = True
            save()
            child = subprocess.Popen(command, cwd=repo, stdout=stdout, stderr=stderr,
                                     start_new_session=True)
            record['owned_process_group'] = child.pid
            save()
            try:
                record['exit_code'] = child.wait(timeout=max(1, TOP_TIMEOUT - (time.monotonic() - start)))
            except subprocess.TimeoutExpired:
                record['timed_out'] = True
                raise
            if record['exit_code'] != 0:
                raise RuntimeError('build helper exited ' + str(record['exit_code']))
    except BaseException as error:
        record['error'] = dict(type=type(error).__name__, message=str(error))
    finally:
        closing = True
        cleanup = dict(helper_started=child is not None, waited=False, signals_sent=[],
                       group_absence=None, nested_cleanup_proven=False,
                       nested_cleanup_may_need_review=False)
        record['cleanup'] = cleanup
        try:
            if child is not None:
                # Give the full helper's existing stage finally blocks time to
                # kill/wait their own nested Cargo/rustc process groups.
                for sig, grace in [(signal.SIGINT, 30), (signal.SIGTERM, 30), (signal.SIGKILL, 5)]:
                    if child.poll() is not None:
                        break
                    try:
                        os.killpg(child.pid, sig)
                        cleanup['signals_sent'].append(int(sig))
                    except ProcessLookupError:
                        pass
                    try:
                        child.wait(timeout=grace)
                    except subprocess.TimeoutExpired:
                        pass
                if child.poll() is not None:
                    child.wait()
                    cleanup['waited'] = True
                record['exit_code'] = child.returncode
                if cleanup['waited'] and child.returncode >= 0 and int(signal.SIGKILL) not in cleanup['signals_sent']:
                    # The stopped helper alone writes this small receipt. Do not
                    # read/hash any ELF or live log before this proof succeeds.
                    path = artifact / 'execution.json'
                    execution = json.loads(path.read_text())
                    assert execution['builder_kind'] == 'single-o3-cargo-lua-stage-attribution-r2-u-d'
                    assert execution['source']['head'] == record['actual_head']
                    assert execution['repository'] == str(repo) and execution['target_dir'] == str(target)
                    stages = execution['stages']
                    assert isinstance(stages, list) and stages
                    groups = [child.pid]
                    for stage in stages:
                        assert type(stage['pid']) is int and stage['pid'] > 0
                        assert stage['owned_process_group'] == stage['pid']
                        assert stage['cleanup']['waited'] is True and type(stage['returncode']) is int
                        assert stage['cleanup']['group_absent'] is True
                        groups.append(stage['owned_process_group'])
                    states = absent_after_wait(groups)
                    cleanup['group_absence'] = states
                    cleanup['nested_cleanup_proven'] = all(v is False for v in states.values())
                    cleanup['helper_execution_sha256'] = sha(path)
                    cleanup['proof_scope'] = 'Reaped full helper; every captured stage was waited and each owned process group is absent. No global process scan/kill.'
                cleanup['nested_cleanup_may_need_review'] = not cleanup['nested_cleanup_proven']
                record['build_artifacts_quiescent'] = cleanup['nested_cleanup_proven']
            else:
                # A signal can interrupt Popen before assignment. Do not turn
                # that launch gap into a false no-child proof or global PID scan.
                uncertain = record['spawn_attempted']
                cleanup['nested_cleanup_may_need_review'] = uncertain
                cleanup['proof_scope'] = ('Popen attempted but no owned handle captured.'
                                          if uncertain else 'No build helper started.')
                record['build_artifacts_quiescent'] = not uncertain
        except BaseException as error:
            cleanup['proof_error'] = dict(type=type(error).__name__, message=str(error))
            cleanup['nested_cleanup_may_need_review'] = child is not None
            record['build_artifacts_quiescent'] = False
        if record['error'] is None and not record['build_artifacts_quiescent']:
            record['error'] = dict(type='RuntimeError', message='build writers are not proven quiescent')
        if record['error'] is None:
            try:
                manifest = json.loads((artifact / 'manifest.json').read_text())
                assert manifest['complete']
                source = manifest['base']['source']
                assert source['head'] == record['actual_head'] and not source['dirty']
                record['manifest_sha256'] = sha(artifact / 'manifest.json')
                record['complete'] = True
            except BaseException as error:
                record['error'] = dict(type=type(error).__name__, message=str(error))
        record['elapsed_seconds'] = time.monotonic() - start
        record['archive_policy'] = ('quiescent_build_and_logs' if record['build_artifacts_quiescent']
                                    else 'top_level_failure_receipt_only')
        save()
        # If a helper was force-killed or its nested cleanup is unproved, no
        # traversal/hash/tar of its output, stdout, stderr or ELF is permitted.
        try:
            selected = [out / 'ci-execution.json']
            if record['build_artifacts_quiescent']:
                selected = sorted(f for f in out.rglob('*') if f.is_file() and not f.is_symlink())
            inventory = [dict(path=str(f.relative_to(out)), bytes=f.stat().st_size, sha256=sha(f))
                         for f in selected]
            atomic_json(out / 'inventory.json', dict(role=args.role, complete=record['complete'],
                                                   archive_policy=record['archive_policy'], files=inventory))
            selected.append(out / 'inventory.json')
            bundle = out.with_name(out.name + '.tar.gz')
            pending = bundle.with_name(bundle.name + '.tmp')
            with tarfile.open(pending, 'w:gz', compresslevel=1) as archive:
                for path in selected:
                    archive.add(path, arcname=str(Path(args.role) / path.relative_to(out)), recursive=False)
            pending.replace(bundle)
            atomic_json(out.with_name(out.name + '.archive.json'),
                        dict(role=args.role, complete=record['complete'], archive_policy=record['archive_policy'],
                             sha256=sha(bundle), bytes=bundle.stat().st_size))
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

