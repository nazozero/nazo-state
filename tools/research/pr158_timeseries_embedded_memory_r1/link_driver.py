#!/usr/bin/env python3
"""Append one driver to an untouched, successful original normal closure."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import signal
import shutil
import subprocess
import sys
import tarfile
import time

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
from owned import run_owned, save

NORMAL_HELPER = ('0030ed83d44f147963fa3fa2c663ad7f94fbe662', '9a54b5a68b849a7865b3a592bcf8860d4b03f48c')
PAIR = {'parent': ('c776ac89d4a645539c3fa47358a83733aeb9d73c', 'a3f328bb3c94eb1d1337841874361bf4d675f60d'),
        'native': ('ec86cb65ba8d9733c42106495a9ace0e43ab317e', 'd318b840bc25ed1d5470937a35405b0c2b89e083')}
PREFIX = 'tools/research/pr158_timeseries_native_r6_service_build_r1'


def read(path):
    return json.loads(path.read_text())


def identify(path):
    path = Path(path)
    assert path.is_file() and not path.is_symlink()
    with path.open('rb') as stream:
        digest = hashlib.file_digest(stream, 'sha256').hexdigest()
    return dict(bytes=path.stat().st_size, sha256=digest)


def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args], text=True, timeout=60).strip()


def main():
    if not __debug__:
        raise RuntimeError('normal link invariants require assertions')
    parser = argparse.ArgumentParser()
    for name in ('repo', 'normal-harness', 'normal-output', 'addon', 'output'):
        parser.add_argument('--' + name, required=True, type=Path)
    parser.add_argument('--role', choices=PAIR, required=True)
    parser.add_argument('--expected-helper-head', required=True)
    args = parser.parse_args()
    repo, normal_harness, normal_output, addon, output = (path.resolve() for path in (
        args.repo, args.normal_harness, args.normal_output, args.addon, args.output))
    output.mkdir(parents=True, exist_ok=False)
    record = dict(schema='pr158-embedded-ts-memory-normal-addition-v1', complete=False,
        role=args.role, stages={}, failure=None, products_started=False, new_cargo_builds=0,
        new_driver_links_planned=1, original_six_elfs_mutated=False, started_unix=time.time(), signals=[])
    checkpoint = lambda: save(output / 'execution.json', record)
    checkpoint()
    writer_quiescent = True
    interrupting = False

    def interrupted(number, _frame):
        nonlocal interrupting
        record['signals'].append(dict(number=number, unix=time.time()))
        if not interrupting:
            interrupting = True
            raise InterruptedError('link owner received signal ' + str(number))

    signal.signal(signal.SIGINT, interrupted)
    signal.signal(signal.SIGTERM, interrupted)
    try:
        assert output != repo and repo not in output.parents
        assert output != normal_output and normal_output not in output.parents and output not in normal_output.parents
        assert (git(repo, 'rev-parse', 'HEAD'), git(repo, 'rev-parse', 'HEAD^{tree}')) == PAIR[args.role]
        assert not git(repo, 'status', '--porcelain')
        assert (git(normal_harness, 'rev-parse', 'HEAD'), git(normal_harness, 'rev-parse', 'HEAD^{tree}')) == NORMAL_HELPER
        assert git(addon, 'rev-parse', 'HEAD') == args.expected_helper_head
        assert not git(normal_harness, 'status', '--porcelain') and not git(addon, 'status', '--porcelain')
        assert HERE.is_relative_to(addon)
        pins_path = HERE / 'source-pins.json'
        pins = read(pins_path)
        assert pins and all(identify(HERE / name) == row for name, row in pins.items())
        workflow = 'pr158-timeseries-embedded-memory-artifacts-r1.yml'
        assert identify(HERE / workflow) == identify(addon / '.github/workflows' / workflow)
        references = read(HERE / 'normal-reference-pins.json')
        assert tuple(references['helper']) == NORMAL_HELPER
        for path, row in references['files'].items():
            assert identify(normal_harness / path) == {key: row[key] for key in ('bytes', 'sha256')}
            entry = git(normal_harness, 'ls-tree', 'HEAD', '--', path)
            assert entry == row['mode'] + ' blob ' + row['git_blob'] + '\t' + path
        source_copy = output / 'source'
        source_copy.mkdir()
        for name in [*pins, 'source-pins.json']:
            shutil.copyfile(HERE / name, source_copy / name)
        record.update(addon_head=args.expected_helper_head, addon_tree=git(addon, 'rev-parse', 'HEAD^{tree}'),
                      source_pair=PAIR, normal_helper=NORMAL_HELPER, source_pins_sha256=identify(pins_path)['sha256'],
                      source_pins=pins, driver_source=identify(HERE / 'driver.rs'), fixture_source=identify(HERE / 'fixture-keys.txt'),
                      normal_reference_pins=identify(HERE / 'normal-reference-pins.json'))
        ci = read(normal_output / 'ci-execution.json')
        assert ci['complete'] and ci['error'] is None and ci['exit_code'] == 0 and ci['build_artifacts_quiescent']
        assert ci['actual_head'] == PAIR[args.role][0] and ci['harness_head'] == NORMAL_HELPER[0]
        assert ci['cleanup']['waited'] and ci['cleanup']['nested_cleanup_proven'] and not ci['cleanup']['signals_sent']
        build = normal_output / 'build'
        original_execution = read(build / 'execution.json')
        assert original_execution['complete'] and original_execution['failure'] is None
        assert original_execution['normal_cargo_exit0'] and original_execution['normal_build_finished_success']
        assert original_execution['normal_artifact_contract_validated']
        assert all(stage['returncode'] == 0 and stage['cleanup']['waited'] and stage['cleanup']['group_absent']
                   for stage in original_execution['stages'])
        manifest_path = build / 'manifest.json'
        manifest_pin = identify(manifest_path)
        manifest = read(manifest_path)
        assert manifest['complete'] is True
        assert ci['manifest_sha256'] == original_execution['manifest_sha256'] == manifest_pin['sha256']
        common_path = normal_harness / PREFIX / 'common.py'
        normal_source_pins = read(normal_harness / PREFIX / 'source-pins.json')
        assert all(identify(normal_harness / PREFIX / name) == row for name, row in normal_source_pins.items())
        spec = importlib.util.spec_from_file_location('original_normal_contract', common_path)
        common = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(common)
        contract = common.comparison_contract(manifest)
        controls_path = Path(manifest['controls_manifest_path'])
        assert identify(controls_path)['sha256'] == manifest['controls_manifest_sha256']
        controls = read(controls_path)
        assert manifest['base']['source']['head'] == PAIR[args.role][0] and not manifest['base']['source']['dirty']
        assert manifest['base']['source']['head_tree'] == PAIR[args.role][1]
        libraries = manifest['normal_libraries']
        target = Path(manifest['base']['environment']['CARGO_TARGET_DIR']).resolve()
        assert libraries and all(Path(path).resolve().is_relative_to(target) for path in libraries)
        original_six = {}
        for group in (manifest['binaries'], controls['binaries']):
            for item in group.values():
                path = Path(item['path'])
                actual = identify(path)
                assert actual == {key: item[key] for key in ('bytes', 'sha256')}
                if path.name in original_six:
                    assert original_six[path.name] == dict(path=str(path), **actual)
                original_six[path.name] = dict(path=str(path), **actual)
        assert set(original_six) == {'server', 'control-native-driver', 'control-wire-driver',
                                    'control-commands-driver', 'wire-driver', 'commands-driver'}
        assert {path: identify(path) for path in libraries} == libraries
        commands = [cmd for cmd in manifest['commands'] if Path(cmd[-1]).name == 'control-commands-driver']
        assert len(commands) == 1
        original_command = commands[0]
        flags = ['-C', 'opt-level=3', '-C', 'codegen-units=1', '-C', 'lto=thin',
                 '-C', 'debuginfo=1', '--edition=2024', '--check-cfg', 'cfg(wire_only)',
                 '--check-cfg', 'cfg(embedded_commands)', '--cfg', 'embedded_commands']
        assert original_command[1:1 + len(flags)] == flags
        assert Path(original_command[-3]) == normal_harness / 'tools/redis_compat/pr158_performance/driver.rs'
        assert original_command[-2] == '-o' and '--cfg' in original_command
        assert original_command[original_command.index('--cfg') + 1] == 'embedded_commands'
        command = original_command.copy()
        command[-3] = str(HERE / 'driver.rs')
        command[-1] = str(output / 'embedded-ts-driver')
        inverse = command.copy()
        inverse[-3], inverse[-1] = original_command[-3], original_command[-1]
        assert inverse == original_command
        record.update(normal_manifest=dict(path=str(manifest_path), **manifest_pin), normal_contract=contract,
            normal_ci_receipt=identify(normal_output / 'ci-execution.json'), normal_execution_receipt=identify(build / 'execution.json'),
            original_six_before=original_six, original_libraries_before=libraries,
            original_control_command=original_command, command=command,
            only_driver_source_and_output_argv_changed=True)
        checkpoint()
        # Retain the original producer environment. Flags are the actual original
        # control link argv, not an independently reconstructed profile.
        for name in tuple(os.environ):
            if name.startswith('CARGO_PROFILE_RELEASE_') or name in ('RUSTC_WRAPPER', 'RUSTFLAGS',
                    'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WORKSPACE_WRAPPER'):
                os.environ.pop(name)
        os.environ.update(manifest['base']['environment'])
        for label, argv, seconds in (('rustc-version', [command[0], '-Vv'], 60), ('link', command, 600)):
            destination = output / label
            destination.mkdir()
            execution = {}
            record['stages'][label] = execution
            writer_quiescent = False
            checkpoint()
            try:
                run_owned(argv, repo, destination, checkpoint, execution, time.monotonic() + seconds)
            finally:
                writer_quiescent = bool(execution.get('runner', {}).get('quiescent'))
            if label == 'rustc-version':
                assert (destination / 'runner.stdout.log').read_text() == manifest['base']['rustc']
        assert writer_quiescent
        assert identify(manifest_path) == manifest_pin
        after_libraries = {path: identify(path) for path in libraries}
        after_six = {name: dict(path=row['path'], **identify(row['path'])) for name, row in original_six.items()}
        assert after_libraries == libraries and after_six == original_six
        assert pins == read(pins_path) and all(identify(HERE / name) == row for name, row in pins.items())
        assert not git(repo, 'status', '--porcelain') and git(repo, 'rev-parse', 'HEAD') == PAIR[args.role][0]
        assert not git(normal_harness, 'status', '--porcelain') and not git(addon, 'status', '--porcelain')
        binary = output / 'embedded-ts-driver'
        with binary.open('rb') as stream:
            assert stream.read(4) == b'\x7fELF'
        assert binary.stat().st_mode & 0o111
        record.update(original_six_after=after_six, original_libraries_after=after_libraries,
                      binary=dict(path=str(binary), **identify(binary)), direct_rustc_fresh_output=True, complete=True)
    except BaseException as error:
        record['failure'] = dict(type=type(error).__name__, message=str(error))
    finally:
        record['writer_quiescent'] = writer_quiescent
        record['ended_unix'] = time.time()
        record['archive_policy'] = 'quiescent_output' if writer_quiescent else 'receipt_only'
        checkpoint()
        try:
            selected = sorted(p for p in output.rglob('*') if p.is_file() and not p.is_symlink()) if writer_quiescent else [output / 'execution.json']
            inventory = [dict(path=str(path.relative_to(output)), **identify(path)) for path in selected]
            save(output / 'inventory.json', dict(complete=record['complete'], files=inventory, archive_policy=record['archive_policy']))
            selected.append(output / 'inventory.json')
            archive = output.with_name(output.name + '.tar.gz')
            pending = archive.with_name(archive.name + '.pending')
            assert not archive.exists() and not pending.exists()
            with tarfile.open(pending, 'w:gz', compresslevel=1) as tar:
                for path in selected:
                    tar.add(path, arcname=str(Path(args.role) / path.relative_to(output)), recursive=False)
            pending.replace(archive)
            save(output.with_name(output.name + '.archive.json'), dict(role=args.role, complete=record['complete'],
                archive_policy=record['archive_policy'], **identify(archive)))
        except BaseException as error:
            record['archive_failure'] = dict(type=type(error).__name__, message=str(error))
            record['complete'] = False
            checkpoint()
            raise
    if not record['complete']:
        print(json.dumps(record['failure']), file=sys.stderr)
        raise SystemExit(1)
    print(json.dumps(dict(complete=True, role=args.role, original_elfs_unchanged=6, added_driver_links=1)))


if __name__ == '__main__':
    main()
