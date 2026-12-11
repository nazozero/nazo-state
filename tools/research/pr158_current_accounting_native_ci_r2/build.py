"""Narrow Native-only reconstruction of the restored original CI builder."""
import argparse
import copy
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tomllib

from owned import require, save

HERE = Path(__file__).resolve().parent
FEATURES = {
    'default': ['default', 'fixed-clock', 'persistence', 'probabilistic', 'replication', 'timeseries', 'vector'],
    'full': ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'replication', 'search', 'timeseries', 'vector'],
}
PROFILE = dict(opt_level='3', debuginfo=1, debug_assertions=False, overflow_checks=False, test=False)


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def file_identity(path):
    path = Path(path).resolve()
    return dict(path=str(path), sha256=sha(path), bytes=path.stat().st_size)


def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args], text=True).strip()


def source_identity(repo):
    require(not git(repo, 'status', '--porcelain'), 'Native source is not clean')
    return dict(head=git(repo, 'rev-parse', 'HEAD'), head_tree=git(repo, 'rev-parse', 'HEAD^{tree}'),
                dirty=False, diff_sha256=hashlib.sha256(b'').hexdigest(), untracked={})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--target', required=True, type=Path)
    parser.add_argument('--features', choices=FEATURES, required=True)
    args = parser.parse_args()
    repo, output, target = (p.resolve() for p in (args.repo, args.output, args.target))
    require(not output.is_relative_to(repo) and not target.is_relative_to(repo), 'outputs must be outside source')
    before = source_identity(repo)
    profile = tomllib.loads((repo / 'Cargo.toml').read_text())['profile']['release']
    require(profile == {'debug': 1, 'lto': 'thin', 'codegen-units': 1}, 'checked-in release profile differs')
    output.mkdir(parents=True, exist_ok=False)
    target.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    for key in tuple(env):
        if key.startswith('CARGO_PROFILE_RELEASE_') or key in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS',
                'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'RUSTC_BOOTSTRAP', 'CARGO_BUILD_TARGET'):
            env.pop(key)
    env.update(CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS='1', CARGO_INCREMENTAL='0')
    rustc, cargo = 'rustc', 'cargo'
    manifest = dict(builder_kind='pr158-current-accounting-native-normal-ci-r2', complete=False, source=before,
        repository=str(repo), profile='ci-release', checked_in_release_profile=profile,
        service_codegen_units=128, native_only=True, available_surfaces=['native'], wrapper_sha256=sha(__file__),
        native_feature_contract=args.features,
        default_features_enabled=args.features == 'default',
        standalone_native_build=True, service_dependency_closure_proven=False,
        feature_roster_scope='core-default' if args.features == 'default' else 'same first-party features as current service Native dependency; independent Native Cargo closure',
        requested_features='fixed-clock' if args.features == 'default' else 'fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector',
        rustc=subprocess.check_output([rustc, '-Vv'], env=env, text=True),
        cargo=subprocess.check_output([cargo, '-V'], env=env, text=True).strip(),
        environment={k:v for k,v in env.items() if k.startswith('CARGO_PROFILE_') or k in
            ('CARGO_TARGET_DIR', 'CARGO_BUILD_JOBS', 'CARGO_INCREMENTAL', 'RUSTC', 'RUSTC_BOOTSTRAP',
             'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'CARGO_BUILD_TARGET')},
        commands=[], artifacts={}, binaries={}, driver_source_sha256=sha(HERE / 'ordinary/driver.rs'))
    require('commit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a\n' in manifest['rustc'], 'rustc identity differs')

    def checkpoint():
        save(output / 'manifest.incomplete.json', manifest)

    def command(label, argv, cargo_json=False):
        manifest['commands'].append(argv)
        checkpoint()
        stdout = output / (label + ('.jsonl' if cargo_json else '.stdout.log'))
        with stdout.open('x') as log, (output / (label + '.stderr.log')).open('x') as errors:
            result = subprocess.run(argv, cwd=repo, env=env, stdout=log, stderr=errors)
        require(result.returncode == 0, label + ' failed: ' + str(result.returncode))
        return [json.loads(line) for line in stdout.read_text().splitlines()
                if line.startswith('{')] if cargo_json else []

    checkpoint()
    with (target / '.pr158_performance.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        try:
            command('clean', [cargo, 'clean', '--release', '--offline', '--locked',
                             '-p', 'nazo-state', '-p', 'nazo-linux-io'])
            rows = command('native', [cargo, 'build', '--release', '--offline', '--locked', '--verbose',
                '--message-format=json-render-diagnostics', '-p', 'nazo-state', '--lib', '--features',
                manifest['requested_features'], *([] if args.features == 'default' else ['--no-default-features']),
                '--config', 'profile.release.package.nazo-state-server.codegen-units=128'], True)
            require(any(row.get('reason') == 'build-finished' and row['success'] for row in rows), 'Cargo build-finished missing')
            artifacts = [row for row in rows if row.get('reason') == 'compiler-artifact']
            # Preserve actual fresh compiler invocations as well as Cargo artifact profiles.
            manifest['first_party_verbose_commands'] = {
                name: [line.strip() for line in (output/'native.stderr.log').read_text().splitlines()
                       if 'Running ' in line and '--crate-name ' + name + ' ' in line]
                for name in ('nazo_state','nazo_linux_io')}
            require(all(len(lines) == 1 for lines in manifest['first_party_verbose_commands'].values()),
                    'expected one captured fresh rustc command for each first-party library')
            manifest['artifacts']['native'] = artifacts
            selected = {}
            for name, path in [('nazo_state', repo / 'src/lib.rs'),
                               ('nazo_linux_io', repo / 'crates/nazo-linux-io/src/lib.rs')]:
                found = [row for row in artifacts if row['target']['name'] == name
                         and row['target']['kind'] == ['lib'] and not row['profile']['test']]
                require(len(found) == 1 and found[0]['fresh'] is False
                        and found[0]['profile'] == PROFILE
                        and Path(found[0]['target']['src_path']).resolve() == path,
                        'first-party source/profile/freshness differs: ' + name)
                selected[name] = found[0]
            require(sorted(selected['nazo_state']['features']) == FEATURES[args.features], 'Native feature union differs')
            manifest['actual_first_party_artifacts'] = selected
            normal = sorted({path for row in artifacts for path in row['filenames'] if path.endswith(('.rlib', '.so'))})
            libraries = {path:file_identity(path) for path in normal}
            manifest['normal_libraries_before_driver'] = libraries
            checkpoint()

            def library(name):
                paths = [path for row in artifacts if row['target']['name'] == name
                         and row['target']['kind'] == ['lib'] and not row['profile']['test']
                         for path in row['filenames'] if path.endswith('.rlib')]
                require(len(paths) == 1, 'expected one exact normal library for ' + name)
                return paths[0]

            flags = ['-C', 'opt-level=3', '-C', 'codegen-units=1', '-C', 'lto=thin',
                     '-C', 'debuginfo=1', '--edition=2024', '--check-cfg', 'cfg(wire_only)',
                     '--check-cfg', 'cfg(embedded_commands)']
            directories = sorted({str(Path(path).parent) for row in artifacts for path in row['filenames']})
            driver_ids = {}
            for kind in (['ordinary', 'controls'] if args.features == 'full' else ['ordinary']):
                driver_source = HERE / kind / 'driver.rs'
                binary = output / (kind + '-native-driver')
                argv = [rustc, *flags]
                for directory in directories:
                    argv += ['-L', 'dependency=' + directory]
                argv += ['--extern', 'nazo_state=' + library('nazo_state')]
                if kind == 'controls':
                    argv += ['--extern', 'serde_json=' + library('serde_json')]
                argv += [str(driver_source), '-o', str(binary)]
                command(kind + '-driver', argv)
                driver_ids[kind] = file_identity(binary)
            after = {path:file_identity(path) for path in normal}
            require(libraries == after and before == source_identity(repo), 'normal libraries or source changed during driver links')
            manifest['normal_libraries_after_driver'] = after
            manifest['binaries'] = {'native-driver':driver_ids['ordinary']}
            manifest['linked_drivers'] = driver_ids
            manifest['complete'] = True
            save(output / 'manifest.json', manifest)
            if 'controls' in driver_ids:
                control = copy.deepcopy(manifest)
                control['driver_source_sha256'] = sha(HERE / 'controls/driver.rs')
                control['binaries'] = {'native-driver':driver_ids['controls']}
                control['driver_kind'] = 'borrowed-memory-capability-controls'
                control['ordinary_manifest'] = file_identity(output / 'manifest.json')
                save(output / 'controls-manifest.json', control)
            (output / 'manifest.incomplete.json').unlink()
        except BaseException as error:
            manifest['complete'] = False
            manifest['failure'] = dict(type=type(error).__name__, message=str(error))
            checkpoint()
            raise
    print(output / 'manifest.json', flush=True)


if __name__ == '__main__':
    main()
