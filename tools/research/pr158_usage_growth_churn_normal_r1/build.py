"""Build one full normal service closure, then link matched Lua/control drivers.

This is a new builder, not a resumed or completed original performance builder.
Only the root agent may execute it after source review.
"""
import argparse
import fcntl
import json
import os
from pathlib import Path
import shutil
import shlex
import signal
import subprocess
import time
import tomllib

from common import (HERE, VERSION, check_script_digests, digest, feature_contract,
                    frozen, hashes, write_json)

EXPECTED_FEATURES = {'nazo_state_server': ['cluster', 'default', 'json', 'lua', 'probabilistic', 'replication', 'search', 'sentinel', 'timeseries', 'vector'], 'nazo_state': ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'replication', 'search', 'timeseries', 'vector']}
EXPECTED_SOURCES = {'7357a5a3ee75c975c0cef8b2f533e512811ccc2c': '21c26db1a7d3052fe48a6069a227bf881c1e20b5', '5c5fc64819cfcbcec74200dd003ffad7c47ffb64': '38702aa0be65922c199dbd90cde61d9212fe6d4c'}
DRIVER_FLAGS = ['-C', 'opt-level=3', '-C', 'codegen-units=1', '-C', 'lto=thin',
                '-C', 'debuginfo=1', '--edition=2024']

GROWTH_SOURCES = ('growth-link-contract.json', 'growth/README.zh-CN.md', 'growth/cell-plan.template.json', 'growth/driver.rs', 'growth/link-contract.json', 'growth/original-tcp-adapter.rs', 'growth/original_blocks.rs', 'growth/owned.py', 'growth/reuse-pins.json', 'growth/review_source.py', 'growth/run_cell.py', 'growth/source-index.json', 'growth/static-review.json')


def identify(path):
    path = Path(path).resolve(strict=True)
    if not path.is_file():
        raise ValueError('expected a regular artifact: ' + str(path))
    return dict(sha256=digest(path), bytes=path.stat().st_size)


def library_files(rows):
    return sorted({str(Path(filename).resolve(strict=True))
                   for row in rows for filename in row.get('filenames', [])
                   if filename.endswith(('.rlib', '.so'))})


def library(rows, name, repo):
    expected_source = (repo / ('src/lib.rs' if name == 'nazo_state' else
                               'crates/nazo-state-server/src/lib.rs')).resolve()
    selected = [row for row in rows
                if row['target']['name'] == name and 'lib' in row['target']['kind']
                and not row['profile']['test']]
    if len(selected) != 1:
        raise ValueError(f'expected one normal {name} artifact, got {len(selected)}')
    row = selected[0]
    if (Path(row['target']['src_path']).resolve() != expected_source
            or sorted(row['features']) != EXPECTED_FEATURES[name]
            or row['fresh'] is not False
            or str(row['profile']['opt_level']) != '3'
            or row['profile']['debug_assertions'] is not False
            or row['profile']['debuginfo'] != 1
            or row['profile']['overflow_checks'] is not False):
        raise ValueError('normal source/features/freshness/profile mismatch: ' + name)
    outputs = [str(Path(path).resolve(strict=True)) for path in row['filenames']
               if path.endswith('.rlib')]
    if len(outputs) != 1:
        raise ValueError('expected one rlib filename for ' + name)
    return outputs[0]


def normal_rustc_contract(path):
    """Retain actual Cargo -vv first-party rustc argv; never execute parsed text."""
    commands = []
    for line in Path(path).read_text().splitlines():
        line = line.strip()
        if not (line.startswith('Running `') and line.endswith('`')):
            continue
        words = shlex.split(line[len('Running `'):-1])
        starts = [index for index, word in enumerate(words)
                  if '=' not in word and Path(word).name == 'rustc']
        if len(starts) != 1:
            continue
        argv = words[starts[0]:]
        if '--crate-name' not in argv or '--crate-type' not in argv:
            continue
        name = argv[argv.index('--crate-name') + 1]
        kind = argv[argv.index('--crate-type') + 1]
        if (name, kind) not in (('nazo_state', 'lib'), ('nazo_state_server', 'lib'),
                                ('nazo_state_server', 'bin')):
            continue
        options = []
        index = 1
        while index < len(argv):
            word = argv[index]
            if word == '-C':
                index += 1
                options.append(argv[index])
            elif word.startswith('-C'):
                options.append(word[2:])
            index += 1
        by_name = {}
        for option in options:
            key, separator, value = option.partition('=')
            by_name.setdefault(key, []).append(value if separator else True)
        for key, value in (('opt-level', '3'), ('codegen-units', '1'), ('debuginfo', '1')):
            if by_name.get(key) != [value]:
                raise ValueError('normal rustc flags differ for ' + name + '/' + kind + ': ' + key)
        if any(key in by_name for key in ('target-cpu', 'target-feature')):
            raise ValueError('normal rustc command specializes the product CPU')
        for key in ('debug-assertions', 'overflow-checks'):
            if key in by_name and by_name[key] not in (['off'], ['no'], ['false']):
                raise ValueError('normal rustc release checks changed: ' + key)
        if 'panic' in by_name and by_name['panic'] != ['unwind']:
            raise ValueError('normal rustc panic/unwind contract changed')
        if kind == 'bin':
            valid_lto = by_name.get('lto') == ['thin']
        else:
            # Cargo emits link-time bitcode for rlibs, then ThinLTO at the binary.
            valid_lto = (by_name.get('lto') == ['thin'] or
                         (by_name.get('linker-plugin-lto') == [True] and 'lto' not in by_name))
        if not valid_lto:
            raise ValueError('normal rustc ThinLTO/rlib bitcode contract differs')
        commands.append(dict(crate_name=name, crate_type=kind, argv=argv,
                             codegen_options=options, checked_in_release_cgu1=True))
    if sorted((item['crate_name'], item['crate_type']) for item in commands) != [
            ('nazo_state', 'lib'), ('nazo_state_server', 'bin'), ('nazo_state_server', 'lib')]:
        raise ValueError('Cargo verbose log lacks the exact three fresh normal first-party rustc commands')
    return commands


def cargo_stream(path):
    rows, finished = [], []
    for line in Path(path).read_text().splitlines():
        try:
            value = json.loads(line)
        except ValueError:
            continue
        if value.get('reason') == 'compiler-artifact':
            rows.append(value)
        elif value.get('reason') == 'build-finished':
            finished.append(value)
    if len(finished) != 1 or finished[0].get('success') is not True:
        raise ValueError('the one normal Cargo build did not report exactly one success')
    if not rows:
        raise ValueError('normal Cargo stream has no compiler artifacts')
    return rows



def group_exists(group):
    try:
        os.killpg(group, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True

def wait_absent(group, seconds=3):
    end = time.monotonic() + seconds
    while group_exists(group) and time.monotonic() < end:
        time.sleep(0.05)
    return not group_exists(group)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', required=True, type=Path)
    parser.add_argument('--target-dir', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--frozen-harness', required=True, type=Path)
    parser.add_argument('--jobs', type=int, default=1)
    parser.add_argument('--compile-cpus', help='optional comma-separated CPUs; scheduling only')
    parser.add_argument('--timeout', type=int, default=7200)
    args = parser.parse_args()
    original = frozen(args.frozen_harness, 'build')
    check_script_digests()
    repo, target, output = (path.resolve() for path in
                             (args.repo, args.target_dir, args.output))
    if args.jobs <= 0 or args.timeout <= 0:
        parser.error('jobs and timeout must be positive')
    for path in (target, output):
        if path == repo or repo in path.parents:
            parser.error('target and evidence must be outside the measured source')
    if output == target or output in target.parents or target in output.parents:
        parser.error('target and fresh evidence directories must have disjoint ownership')
    pins = None
    if args.compile_cpus is not None:
        try:
            pins = sorted({int(part) for part in args.compile_cpus.split(',')})
        except ValueError:
            parser.error('compile-cpus must be comma-separated integer CPU identifiers')
        if not pins or not set(pins) <= os.sched_getaffinity(0):
            parser.error('compile CPUs must be nonempty and within current affinity')
    before = original.identity(repo)
    if before['head'] not in EXPECTED_SOURCES or before['head_tree'] != EXPECTED_SOURCES[before['head']]:
        parser.error('expected exact usage-9208-common or usage-components-r1 product head/tree')
    if before['dirty']:
        parser.error('commit the measured source first; dirty source is not accepted')
    release = tomllib.loads((repo / 'Cargo.toml').read_text())['profile']['release']
    if release != {'debug': 1, 'lto': 'thin', 'codegen-units': 1}:
        parser.error('checked-in release profile differs from the matched contract')
    output.mkdir(parents=True, exist_ok=False)
    target.mkdir(parents=True, exist_ok=True)
    environment = dict(os.environ, CARGO_TARGET_DIR=str(target),
                       CARGO_BUILD_JOBS=str(args.jobs), CARGO_INCREMENTAL='0')
    for name in tuple(environment):
        if name.startswith('CARGO_PROFILE_RELEASE_') or name in (
                'RUSTC_WRAPPER', 'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS',
                'RUSTC_WORKSPACE_WRAPPER'):
            environment.pop(name)
    cargo, rustc = environment.get('CARGO', 'cargo'), environment.get('RUSTC', 'rustc')
    source_hashes = hashes()
    growth_source_hashes = {name: identify(HERE / name) for name in GROWTH_SOURCES}
    receipt = dict(version=VERSION, builder_kind='single-normal-cargo-usage-growth-churn-r1-usage-components-default-r1',
                   complete=False, source=before, source_hashes=source_hashes,
                   repository=str(repo), target_dir=str(target),
                   compile_affinity=pins, affinity_is_scheduling_only=True,
                   original_builder_executed=False, inherited_failed_build=False,
                   normal_build_count_planned=1, stages=[], failure=None)

    receipt['growth_source_hashes'] = growth_source_hashes

    def save():
        write_json(output / 'execution.json', receipt)

    def interrupted(signum, _frame):
        raise InterruptedError(f'build helper received signal {signum}')

    signal.signal(signal.SIGTERM, interrupted)
    save()

    def execute(label, command, stdout_name=None):
        stdout_path = output / (stdout_name or label + '.stdout')
        stderr_path = output / (label + '.stderr')
        stage = dict(label=label, command=command, stdout=str(stdout_path),
                     stderr=str(stderr_path), pid=None, owned_process_group=None,
                     returncode=None, complete=False, error=None,
                     cleanup=dict(attempted=False, group_absent=False, waited=False))
        receipt['stages'].append(stage)
        save()
        child, succeeded = None, False
        start = time.monotonic_ns()
        with stdout_path.open('wb') as stdout, stderr_path.open('wb') as stderr:
            try:
                child = subprocess.Popen(
                    command, cwd=repo, env=environment, stdout=stdout, stderr=stderr,
                    start_new_session=True,
                    preexec_fn=(lambda: os.sched_setaffinity(0, pins)) if pins else None)
                stage['pid'] = child.pid
                stage['owned_process_group'] = child.pid
                stage['requested_affinity'] = pins
                try:
                    stage['observed_affinity'] = sorted(os.sched_getaffinity(child.pid))
                except ProcessLookupError:
                    stage['observed_affinity'] = None
                save()
                stage['returncode'] = child.wait(timeout=args.timeout)
                if stage['returncode'] != 0:
                    raise RuntimeError(f'{label} exited {stage["returncode"]}')
                succeeded = True
                stage['complete'] = True
            except BaseException as error:
                stage['error'] = dict(type=type(error).__name__, message=str(error))
                raise
            finally:
                if child is not None:
                    if child.poll() is None:
                        stage['cleanup']['attempted'] = True
                        # The still-unreaped child retains ownership of this PID/PG.
                        try:
                            os.killpg(child.pid, signal.SIGKILL)
                        except ProcessLookupError:
                            stage['cleanup']['group_absent'] = True
                    stage['returncode'] = child.wait()
                    stage['cleanup']['waited'] = True
                    stage['cleanup']['group_absent'] = wait_absent(child.pid)
                    if not stage['cleanup']['group_absent']:
                        stage['complete'] = False
                        stage['error'] = dict(type='RuntimeError', message='owned group quiescence unproven after leader wait')
                stage['elapsed_ns'] = time.monotonic_ns() - start
                # Reaping precedes any final I/O, including failed save().
                save()
        if not stage['cleanup']['waited'] or not stage['cleanup']['group_absent']:
            raise RuntimeError('owned group quiescence unproven; do not hash or archive live build outputs')
        return stdout_path

    try:
        with (target / '.pr158_performance.lock').open('a') as lock:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                parser.error('another regression build owns this target')
            rustc_path = execute('rustc-version', [rustc, '-Vv'])
            cargo_path = execute('cargo-version', [cargo, '-V'])
            rustc_version, cargo_version = rustc_path.read_text(), cargo_path.read_text().strip()
            if 'commit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a\n' not in rustc_version:
                raise ValueError('expected exact Rust1.100 compiler commit')
            metadata_path = execute('metadata', [cargo, 'metadata', '--format-version=1',
                                                 '--offline', '--locked'], 'cargo-metadata.json')
            metadata = json.loads(metadata_path.read_text())
            local = [package for package in metadata['packages']
                     if package['source'] is None and
                     Path(package['manifest_path']).resolve().is_relative_to(repo)]
            if not local:
                raise ValueError('Cargo metadata did not identify repository-local producers')
            clean = [cargo, 'clean', '--release', '--offline', '--locked']
            for package in sorted(local, key=lambda item: item['id']):
                clean += ['-p', package['id']]
            execute('local-preclean', clean)
            preclean = dict(version=VERSION, complete=True, source=before,
                            target_dir=str(target),
                            local_packages=[{key: package[key] for key in
                                             ('id', 'name', 'manifest_path')} for package in local],
                            metadata_sha256=digest(metadata_path), clean_command=clean,
                            clean_stdout_sha256=digest(output / 'local-preclean.stdout'),
                            clean_stderr_sha256=digest(output / 'local-preclean.stderr'))
            write_json(output / 'preclean.json', preclean)
            command = [cargo, 'build', '--release', '--offline', '--locked',
                       '--message-format=json-render-diagnostics',
                       '-p', 'nazo-state-server', '--lib', '--bin', 'nazo-state-server', '-vv']
            normal_path = execute('normal', command, 'normal.jsonl')
            receipt['normal_cargo_exit0'] = True
            save()
            rows = cargo_stream(normal_path)
            receipt['normal_build_finished_success'] = True
            save()
            native = library(rows, 'nazo_state', repo)
            service = library(rows, 'nazo_state_server', repo)
            local_ids = {package['id'] for package in local}
            local_rows = [row for row in rows if row['package_id'] in local_ids]
            if not local_rows or any(row['fresh'] is not False for row in local_rows):
                raise ValueError('normal build reused a repository-local producer after preclean')
            paths = library_files(rows)
            if not paths or any(not Path(path).is_relative_to(target) for path in paths):
                raise ValueError('normal dependency closure lies outside the owned target')
            normal_libraries = {path: identify(path) for path in paths}
            if native not in normal_libraries or service not in normal_libraries:
                raise ValueError('direct normal library missing from captured closure')
            executables = [row for row in rows if row['target']['name'] == 'nazo-state-server'
                           and 'bin' in row['target']['kind'] and row.get('executable')]
            if len(executables) != 1:
                raise ValueError('expected one freshly built server executable')
            server_row = executables[0]
            if (server_row['fresh'] is not False or server_row['profile']['test']
                    or server_row['profile']['debug_assertions']
                    or server_row['profile']['debuginfo'] != 1
                    or server_row['profile']['overflow_checks'] is not False
                    or str(server_row['profile']['opt_level']) != '3'
                    or sorted(server_row['features']) != EXPECTED_FEATURES['nazo_state_server']
                    or Path(server_row['target']['src_path']).resolve() !=
                    (repo / 'crates/nazo-state-server/src/main.rs').resolve()):
                raise ValueError('server executable source/features/freshness/profile mismatch')
            server_source = Path(server_row['executable']).resolve(strict=True)
            if not server_source.is_relative_to(target):
                raise ValueError('server executable lies outside the owned target')
            server_identity = identify(server_source)
            shutil.copy2(server_source, output / 'server')
            if identify(output / 'server') != server_identity or identify(server_source) != server_identity:
                raise ValueError('server identity changed while freezing its copy')
            actual_rustc_commands = normal_rustc_contract(output / 'normal.stderr')
            write_json(output / 'normal-rustc-contract.json', dict(complete=True,
                source=before, checked_in_release_profile=release, service_codegen_override_applied=False,
                commands=actual_rustc_commands, stderr_sha256=digest(output / 'normal.stderr')))
            compiler_env = {key: value for key, value in environment.items()
                            if key.startswith('CARGO_PROFILE_') or key in (
                                'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_BOOTSTRAP',
                                'RUSTC', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER',
                                'CARGO_BUILD_TARGET', 'CARGO_TARGET_DIR', 'CARGO_BUILD_JOBS',
                                'CARGO_INCREMENTAL')}
            base = dict(complete=True, builder_kind='single-normal-cargo-usage-growth-churn-r1-usage-components-default-r1',
                        original_builder_executed=False, source=before, repository=str(repo),
                        profile='release', checked_in_release_profile=release,
                        service_codegen_units=1, service_codegen_override_applied=False, native_only=False,
                        rustc=rustc_version, cargo=cargo_version, environment=compiler_env,
                        wrapper_sha256=None, driver_source_sha256=digest(args.frozen_harness / 'driver.rs'),
                        artifacts={'normal': rows}, normal_libraries=normal_libraries,
                        normal_rustc_contract=actual_rustc_commands,
                        normal_rustc_contract_sha256=digest(output / 'normal-rustc-contract.json'),
                        local_producer_artifacts=local_rows,
                        normal_command=command, normal_stream_sha256=digest(normal_path),
                        normal_stderr_sha256=digest(output / 'normal.stderr'),
                        compile_affinity=pins, affinity_is_scheduling_only=True)
            write_json(output / 'normal-build.json', base)
            receipt['normal_artifact_contract_validated'] = True
            receipt['normal_build_manifest_sha256'] = digest(output / 'normal-build.json')
            save()

            dependencies = sorted({str(Path(path).parent) for path in paths})
            lua_binaries = {'server': dict(path=str(output / 'server'), **server_identity)}
            controls = {'server': lua_binaries['server']}
            link_commands = []
            source = str(HERE / 'driver.rs')
            original_source = str(args.frozen_harness.resolve() / 'driver.rs')
            for label, source_path, cfg, destination in [
                    ('control-native-driver', original_source, None, controls),
                    ('control-wire-driver', original_source, 'wire_only', controls),
                    ('control-commands-driver', original_source, 'embedded_commands', controls),
                    ('wire-driver', source, 'wire_only', lua_binaries),
                    ('commands-driver', source, 'embedded_commands', lua_binaries)]:
                if {path: identify(path) for path in paths} != normal_libraries:
                    raise ValueError('normal library closure changed before ' + label)
                command = [rustc, *DRIVER_FLAGS, '--check-cfg', 'cfg(wire_only)',
                           '--check-cfg', 'cfg(embedded_commands)']
                if cfg:
                    command += ['--cfg', cfg]
                if cfg != 'wire_only':
                    for directory in dependencies:
                        command += ['-L', 'dependency=' + directory]
                    command += ['--extern', 'nazo_state=' + native]
                if cfg == 'embedded_commands':
                    command += ['--extern', 'nazo_state_server=' + service]
                command += [source_path, '-o', str(output / label)]
                link_commands.append(command)
                execute(label, command)
                if {path: identify(path) for path in paths} != normal_libraries:
                    raise ValueError('normal library closure changed during ' + label)
                destination[label.removeprefix('control-')] = dict(
                    path=str(output / label), **identify(output / label))
            growth_binaries, growth_commands, growth_links = {}, [], []
            for label, cfg in [('growth-native-driver', None), ('growth-wire-driver', 'wire_only')]:
                libraries_before = {path: identify(path) for path in paths}
                if libraries_before != normal_libraries:
                    raise ValueError('normal library closure changed before ' + label)
                if {name: identify(HERE / name) for name in GROWTH_SOURCES} != growth_source_hashes:
                    raise ValueError('growth source inputs changed before ' + label)
                command = [rustc, *DRIVER_FLAGS, '--check-cfg', 'cfg(wire_only)',
                           '--check-cfg', 'cfg(embedded_commands)']
                if cfg is not None:
                    command += ['--cfg', cfg]
                else:
                    for directory in dependencies:
                        command += ['-L', 'dependency=' + directory]
                    command += ['--extern', 'nazo_state=' + native]
                command += [str(HERE / 'growth/driver.rs'), '-o', str(output / label)]
                growth_commands.append(command)
                execute(label, command)
                libraries_after = {path: identify(path) for path in paths}
                if libraries_after != normal_libraries:
                    raise ValueError('normal library closure changed during ' + label)
                if {name: identify(HERE / name) for name in GROWTH_SOURCES} != growth_source_hashes:
                    raise ValueError('growth source inputs changed during ' + label)
                with (output / label).open('rb') as produced:
                    if produced.read(4) != b'\x7fELF':
                        raise ValueError('growth link did not produce an ELF: ' + label)
                identity = dict(path=str(output / label), **identify(output / label))
                growth_binaries[label] = identity
                growth_links.append(dict(label=label, cfg=cfg, command=command,
                    normal_libraries_before=libraries_before, normal_libraries_after=libraries_after,
                    binary=identity))
            if (before != original.identity(repo) or source_hashes != hashes()
                    or digest(output / 'normal-build.json') != receipt['normal_build_manifest_sha256']):
                raise ValueError('source or captured normal build changed while linking')
            frozen(args.frozen_harness, 'build')
            base_controls = dict(base, binaries=controls,
                                 available_surfaces=['native', 'tcp', 'tcp4', 'commands', 'request'],
                                 native_surface_contract='full service feature union, not the independent Native-default baseline',
                                 commands=[command for command in link_commands
                                           if Path(command[-1]).name.startswith('control-')])
            write_json(output / 'controls-manifest.json', base_controls)
            growth_manifest = dict(schema='pr158-growth-churn-normal-links/v1', complete=True,
                source=before, base_manifest_path=str(output / 'normal-build.json'),
                base_manifest_sha256=digest(output / 'normal-build.json'),
                growth_source_hashes=growth_source_hashes, binaries=growth_binaries,
                normal_libraries=normal_libraries, commands=growth_commands, links=growth_links,
                driver_flags=DRIVER_FLAGS, rustc=rustc_version, cargo=cargo_version,
                normal_feature_contract=feature_contract(base), product_executions=0)
            write_json(output / 'growth-manifest.json', growth_manifest)
            manifest = dict(version=VERSION, complete=True,
                            builder_kind='single-normal-cargo-usage-growth-churn-r1-usage-components-default-r1',
                            base=base, base_manifest_path=str(output / 'normal-build.json'),
                            base_manifest_sha256=digest(output / 'normal-build.json'),
                            preclean_receipt_path=str(output / 'preclean.json'),
                            preclean_receipt_sha256=digest(output / 'preclean.json'),
                            source_hashes=source_hashes, binaries=lua_binaries,
                            feature_contract=feature_contract(base),
                            frozen_harness=str(args.frozen_harness.resolve()),
                            normal_libraries=normal_libraries,
                            linked_artifact_identities_after={path: identify(path) for path in paths},
                            commands=link_commands,
                            growth_manifest_path=str(output / 'growth-manifest.json'),
                            growth_manifest_sha256=digest(output / 'growth-manifest.json'),
                            growth_binaries=growth_binaries, growth_commands=growth_commands,
                            controls_manifest_path=str(output / 'controls-manifest.json'),
                            controls_manifest_sha256=digest(output / 'controls-manifest.json'),
                            available_surfaces=['tcp', 'tcp4', 'commands', 'request'],
                            provenance='One successful normal Cargo service lib+bin build; all repository-local producers freshly compiled after recorded preclean; exact-path dependency identities captured before and after each direct link. No failed-build inheritance.')
            if manifest['linked_artifact_identities_after'] != normal_libraries:
                raise ValueError('normal library closure changed at final publication')
            write_json(output / 'manifest.json', manifest)
            receipt['complete'] = True
            receipt['manifest_sha256'] = digest(output / 'manifest.json')
            save()
    except BaseException as error:
        receipt['failure'] = dict(type=type(error).__name__, message=str(error),
                                  normal_cargo_exit0=receipt.get('normal_cargo_exit0', False),
                                  normal_build_finished_success=receipt.get('normal_build_finished_success', False),
                                  normal_artifact_contract_validated=receipt.get('normal_artifact_contract_validated', False))
        save()
        raise
    print(output / 'manifest.json', flush=True)


if __name__ == '__main__':
    main()
