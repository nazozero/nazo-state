#!/usr/bin/env python3
"""Build a frozen full-production feature union and Session G's three drivers.

Run heavy builds under the cross-session heavy.lock. This research profile is
O3 / LTO off / debug 0 / CGU 128 for every package, not the release ThinLTO gate.
Existing Cargo JSON artifacts can be reused without rebuilding the parent.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess

HERE = Path(__file__).resolve().parent


def digest(path):
    with Path(path).open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args])


def identity(repo):
    patch = git(repo, 'diff', '--binary', 'HEAD')
    paths = git(repo, 'ls-files', '--others', '--exclude-standard', '-z').decode().split('\0')
    return {
        'head': git(repo, 'rev-parse', 'HEAD').decode().strip(),
        'tree': git(repo, 'rev-parse', 'HEAD^{tree}').decode().strip(),
        'diff_sha256': hashlib.sha256(patch).hexdigest(),
        'untracked': {p: digest(repo / p) for p in paths if p},
    }


def artifacts(path):
    result = []
    for line in path.read_text().splitlines():
        try:
            item = json.loads(line)
        except ValueError:
            continue
        if item.get('reason') == 'compiler-artifact':
            result.append(item)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--target-dir', type=Path)
    parser.add_argument('--reuse-cargo-json', type=Path)
    parser.add_argument('--reuse-source-manifest', type=Path,
                        help='required original build receipt when reusing Cargo artifacts')
    parser.add_argument('--driver-source', type=Path, default=HERE / 'driver.rs')
    parser.add_argument('--native-only', action='store_true')
    parser.add_argument('--jobs', type=int, default=2)
    a = parser.parse_args()
    if not a.reuse_cargo_json and not a.target_dir:
        parser.error('--target-dir is required for a build')
    if bool(a.reuse_cargo_json) != bool(a.reuse_source_manifest):
        parser.error('--reuse-cargo-json and --reuse-source-manifest must be supplied together')
    repo, output = a.repo.resolve(), a.output.resolve()
    if repo == output or repo in output.parents:
        parser.error('build evidence must be outside the measured source tree')
    output.mkdir(parents=True, exist_ok=False)
    env = os.environ.copy()
    for key in tuple(env):
        if key.startswith('CARGO_PROFILE_RELEASE_') or key in (
                'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER'):
            env.pop(key)
    env.update(CARGO_PROFILE_RELEASE_OPT_LEVEL='3', CARGO_PROFILE_RELEASE_LTO='off',
               CARGO_PROFILE_RELEASE_DEBUG='0', CARGO_PROFILE_RELEASE_CODEGEN_UNITS='128',
               CARGO_INCREMENTAL='0', CARGO_BUILD_JOBS=str(a.jobs))
    if a.target_dir:
        env['CARGO_TARGET_DIR'] = str(a.target_dir.resolve())
    cargo, rustc = env.get('CARGO', 'cargo'), env.get('RUSTC', 'rustc')
    before = identity(repo)
    manifest = {
        'schema': 'pr158.session-g.build.v1', 'source': before, 'repository': str(repo),
        'profile': 'research-o3-lto-off-cgu128-debug0',
        'feature_contract': 'full production service default union; no research-uring',
        'native_only': a.native_only, 'reused_cargo_json': None,
        'driver_source_sha256': digest(a.driver_source),
        'rustc': subprocess.check_output([rustc, '-Vv'], env=env, text=True),
        'cargo': subprocess.check_output([cargo, '-V'], env=env, text=True).strip(),
        'environment': {k: v for k, v in env.items() if k.startswith('CARGO_PROFILE_') or k in (
            'CARGO_INCREMENTAL', 'CARGO_BUILD_JOBS', 'CARGO_TARGET_DIR', 'CARGO_HOME', 'RUSTC')},
        'commands': [], 'binaries': {}, 'artifacts': [], 'complete': False,
    }
    (output / 'source.patch').write_bytes(git(repo, 'diff', '--binary', 'HEAD'))
    (output / 'manifest.incomplete.json').write_text(json.dumps(manifest, indent=2) + '\n')
    cargo_json = output / 'cargo.jsonl'
    if a.reuse_cargo_json:
        cargo_json = a.reuse_cargo_json.resolve()
        original = json.loads(a.reuse_source_manifest.read_text())
        original_head = original.get('head', original.get('source', {}).get('head'))
        original_env = original.get('environment', {})
        expected_profile = {k: env[k] for k in (
            'CARGO_PROFILE_RELEASE_OPT_LEVEL', 'CARGO_PROFILE_RELEASE_LTO',
            'CARGO_PROFILE_RELEASE_DEBUG', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS')}
        if not original.get('complete') or original_head != before['head'] or any(
                original_env.get(k) != v for k, v in expected_profile.items()):
            raise RuntimeError('reused source/profile receipt does not match the requested build')
        if before['diff_sha256'] != hashlib.sha256(b'').hexdigest() or before['untracked']:
            raise RuntimeError('reused parent source must be clean')
        if original.get('rustc', '').strip() != manifest['rustc'].strip():
            raise RuntimeError('reused compiler differs')
        manifest['reused_cargo_json'] = {
            'path': str(cargo_json), 'sha256': digest(cargo_json),
            'original_manifest': str(a.reuse_source_manifest.resolve()),
            'original_manifest_sha256': digest(a.reuse_source_manifest),
            'original_head': original_head, 'original_environment': original_env,
        }
        for row in artifacts(cargo_json):
            for filename in row['filenames']:
                expected = original.get('frozen_dependencies', {}).get(Path(filename).name)
                if expected and digest(filename) != expected:
                    raise RuntimeError('frozen dependency hash changed: ' + filename)
        if digest(original['server']['path']) != original['server']['sha256']:
            raise RuntimeError('frozen server hash changed')
    else:
        # The target directory belongs to this session. Reuse dependency builds
        # across isolated worktrees, but remove both first-party packages before
        # every candidate build so an mtime-based stale artifact cannot survive.
        clean = [cargo, 'clean', '--release', '--offline', '--locked',
                 '-p', 'nazo-state', '-p', 'nazo-state-server']
        manifest['commands'].append(clean)
        with (output / 'clean.log').open('w') as log:
            subprocess.run(clean, cwd=repo, env=env, stdout=log, stderr=log, check=True)
        command = [cargo, 'build', '--release', '--offline', '--locked', '--message-format=json']
        if a.native_only:
            command += ['-p', 'nazo-state', '--lib', '--no-default-features', '--features',
                        'fixed-clock,key-watch,json,search,vector,timeseries,probabilistic']
        else:
            command += ['-p', 'nazo-state-server', '--lib', '--bin', 'nazo-state-server']
        manifest['commands'].append(command)
        with cargo_json.open('w') as stdout, (output / 'cargo.log').open('w') as stderr:
            subprocess.run(command, cwd=repo, env=env, stdout=stdout, stderr=stderr, check=True)
    built = artifacts(cargo_json)
    manifest['artifacts'] = built

    def library(name):
        found = sorted({f for item in built if item['target']['name'] == name
                        for f in item['filenames'] if f.endswith('.rlib')})
        if len(found) != 1:
            raise RuntimeError(f'expected one {name} rlib: {found}')
        manifest.setdefault('libraries', {})[name] = {'path': found[0], 'sha256': digest(found[0])}
        return found[0]

    native = library('nazo_state')
    service = None if a.native_only else library('nazo_state_server')
    directories = sorted({str(Path(f).parent) for item in built for f in item['filenames']})
    roles = [('native-driver', None)]
    if not a.native_only:
        roles += [('commands-driver', 'embedded_commands'), ('wire-driver', 'wire_only')]
    for role, cfg in roles:
        command = [rustc, '--edition=2024', '-C', 'opt-level=3', '-C', 'lto=off',
                   '-C', 'codegen-units=128', '-C', 'debuginfo=0',
                   '--check-cfg', 'cfg(wire_only)', '--check-cfg', 'cfg(embedded_commands)']
        if cfg:
            command += ['--cfg', cfg]
        if cfg != 'wire_only':
            command += ['--extern', 'nazo_state=' + native]
        if cfg == 'embedded_commands':
            command += ['--extern', 'nazo_state_server=' + service]
        for directory in directories:
            command += ['-L', 'dependency=' + directory]
        command += [str(a.driver_source.resolve()), '-o', str(output / role)]
        manifest['commands'].append(command)
        with (output / (role + '.log')).open('w') as log:
            subprocess.run(command, env=env, stdout=log, stderr=log, check=True)
        manifest['binaries'][role] = {'path': str(output / role), 'sha256': digest(output / role)}
    if not a.native_only:
        server = [item['executable'] for item in built
                  if item.get('executable') and item['target']['name'] == 'nazo-state-server']
        if len(server) != 1:
            raise RuntimeError(f'expected one server binary: {server}')
        shutil.copy2(server[0], output / 'server')
        manifest['binaries']['server'] = {'path': str(output / 'server'), 'sha256': digest(output / 'server')}
    if before != identity(repo):
        raise RuntimeError('source changed during build; evidence is incomplete')
    if manifest['driver_source_sha256'] != digest(a.driver_source):
        raise RuntimeError('driver changed during build; evidence is incomplete')
    manifest['complete'] = True
    (output / 'manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')
    (output / 'manifest.incomplete.json').unlink()
    print(output / 'manifest.json', flush=True)


if __name__ == '__main__':
    main()
