"""Build pinned sources and the regression drivers; write an identity manifest."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tomllib

HERE = Path(__file__).resolve().parent


def digest(path):
    with Path(path).open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args])


def identity(repo):
    patch = git(repo, 'diff', '--binary', 'HEAD')
    untracked = git(repo, 'ls-files', '--others', '--exclude-standard', '-z').decode().split('\0')
    return dict(head=git(repo, 'rev-parse', 'HEAD').decode().strip(),
                head_tree=git(repo, 'rev-parse', 'HEAD^{tree}').decode().strip(),
                diff_sha256=hashlib.sha256(patch).hexdigest(),
                dirty=bool(patch or any(untracked)),
                untracked={p: digest(repo / p) for p in untracked if p})


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--repo', required=True, type=Path)
    p.add_argument('--output', required=True, type=Path)
    p.add_argument('--target-dir', required=True, type=Path)
    p.add_argument('--profile', choices=['release', 'ci-release', 'bounded'], default='release')
    p.add_argument('--jobs', type=int, default=1)
    p.add_argument('--allow-dirty', action='store_true')
    p.add_argument('--embedded-commands', action='store_true')
    p.add_argument('--native-only', action='store_true', help='build only the Native library and driver')
    a = p.parse_args()
    if a.native_only and a.embedded_commands:
        p.error('--native-only cannot be combined with --embedded-commands')
    repo, output, target = (v.resolve() for v in (a.repo, a.output, a.target_dir))
    if repo == output or repo in output.parents:
        p.error('keep build artifacts outside the measured repository')
    target.mkdir(parents=True, exist_ok=True)
    target_lock = (target/'.pr158_performance.lock').open('a')
    try:
        fcntl.flock(target_lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        p.error('another regression build owns this target directory')
    # Other cargo processes must not use this target concurrently either.
    before = identity(repo)
    if before['dirty'] and not a.allow_dirty:
        p.error('source is dirty; commit it or use --allow-dirty to record its patch identity')
    if a.embedded_commands and not (repo/'crates/nazo-state-server/src/embedded.rs').exists():
        p.error('this revision does not contain EmbeddedCommands; do not substitute Native')
    output.mkdir(parents=True, exist_ok=False)
    (output/'source.patch').write_bytes(git(repo, 'diff', '--binary', 'HEAD'))
    env = os.environ.copy()
    env.update(CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS=str(a.jobs), CARGO_INCREMENTAL='0')
    if a.profile != 'bounded':
        # The CI variant only changes the explicitly recorded service CGU setting.
        for k in tuple(env):
            if k.startswith('CARGO_PROFILE_RELEASE_') or k in ('RUSTC_WRAPPER', 'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WORKSPACE_WRAPPER'):
                env.pop(k)
    else:
        env.update(CARGO_PROFILE_RELEASE_LTO='off', CARGO_PROFILE_RELEASE_CODEGEN_UNITS='128',
                   CARGO_PROFILE_RELEASE_DEBUG='0', RUSTC_WRAPPER=str(HERE/'bounded_rustc.sh'))
    cargo = env.get('CARGO', 'cargo')
    rustc = env.get('RUSTC', 'rustc')
    manifest = dict(source=before, repository=str(repo), profile=a.profile,
                    service_codegen_units=128 if a.profile == 'ci-release' else 256 if a.profile == 'bounded' else None,
                    native_only=a.native_only, available_surfaces=[],
                    checked_in_release_profile=tomllib.loads((repo/'Cargo.toml').read_text()).get('profile', {}).get('release', {}),
                    rustc=subprocess.check_output([rustc, '-Vv'], env=env, text=True),
                    cargo=subprocess.check_output([cargo, '-V'], env=env, text=True).strip(),
                    driver_source_sha256=digest(HERE/'driver.rs'),
                    environment={k: v for k, v in env.items() if k.startswith('CARGO_PROFILE_') or k in (
                        'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_BOOTSTRAP', 'RUSTC',
                        'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'CARGO_BUILD_TARGET',
                        'CARGO_TARGET_DIR', 'CARGO_BUILD_JOBS', 'CARGO_INCREMENTAL')},
                    wrapper_sha256=digest(env['RUSTC_WRAPPER']) if env.get('RUSTC_WRAPPER') else None,
                    commands=[], artifacts={}, binaries={})
    (output/'manifest.incomplete.json').write_text(json.dumps(manifest, indent=2)+'\n')

    def build(label, options):
        cmd = [cargo, 'build', '--release', '--offline', '--locked', '--message-format=json-render-diagnostics', *options]
        if a.profile == 'bounded':
            cmd += ['--config', 'profile.release.package.nazo-state-server.codegen-units=256']
        elif a.profile == 'ci-release':
            cmd += ['--config', 'profile.release.package.nazo-state-server.codegen-units=128']
        manifest['commands'].append(cmd)
        artifacts = []
        with (output/f'{label}.jsonl').open('w') as log, (output/f'{label}.log').open('w') as errors:
            child = subprocess.Popen(cmd, cwd=repo, env=env, stdout=subprocess.PIPE, stderr=errors, text=True)
            for line in child.stdout:
                log.write(line)
                try:
                    item = json.loads(line)
                except ValueError:
                    continue
                if item.get('reason') == 'compiler-artifact':
                    artifacts.append(item)
            child.stdout.close()
            if child.wait():
                raise RuntimeError(f'{label} build failed; see {errors.name}')
        manifest['artifacts'][label] = artifacts
        return artifacts

    def library(artifacts, name):
        entries = [f for x in artifacts if x['target']['name'] == name for f in x['filenames'] if f.endswith('.rlib')]
        if len(entries) != 1:
            raise RuntimeError(f'expected one {name} library, found {entries}')
        return entries[0]

    flags = ['-C', 'opt-level=3', '-C', 'codegen-units='+('128' if a.profile == 'bounded' else '1'),
             '-C', 'lto='+('off' if a.profile == 'bounded' else 'thin'),
             '-C', 'debuginfo='+('0' if a.profile == 'bounded' else '1'), '--edition=2024']

    def driver(label, artifacts, cfg=None, extra=()):
        cmd = [rustc, *flags, '--check-cfg', 'cfg(wire_only)', '--check-cfg', 'cfg(embedded_commands)']
        if cfg:
            cmd += ['--cfg', cfg]
        for directory in sorted({str(Path(f).parent) for x in artifacts for f in x['filenames']}):
            cmd += ['-L', 'dependency='+directory]
        if cfg != 'wire_only':
            cmd += ['--extern', 'nazo_state='+library(artifacts, 'nazo_state')]
        cmd += list(extra) + [str(HERE/'driver.rs'), '-o', str(output/label)]
        manifest['commands'].append(cmd)
        with (output/f'{label}.log').open('w') as log:
            subprocess.run(cmd, env=env, stdout=log, stderr=log, check=True)
        manifest['binaries'][label] = dict(path=str(output/label), sha256=digest(output/label))

    # Cargo's mtime-based freshness can accept another worktree's artifacts.
    # Remove both first-party packages on every source build; preserve dependencies.
    clean = [cargo, 'clean', '--release', '--offline', '--locked', '-p', 'nazo-state', '-p', 'nazo-state-server']
    manifest['commands'].append(clean)
    with (output/'clean.log').open('w') as log:
        subprocess.run(clean, cwd=repo, env=env, stdout=log, stderr=log, check=True)
    # Compile Native separately so server features cannot silently change its contract.
    native = build('native', ['-p', 'nazo-state', '--lib', '--features', 'fixed-clock'])
    driver('native-driver', native)
    manifest['available_surfaces'].append('native')
    if not a.native_only:
        driver('wire-driver', [], 'wire_only')
        server = build('server', ['-p', 'nazo-state-server', '--bin', 'nazo-state-server'])
        executable = next(x['executable'] for x in server if x.get('executable') and x['target']['name'] == 'nazo-state-server')
        shutil.copy2(executable, output/'server')
        manifest['binaries']['server'] = dict(path=str(output/'server'), sha256=digest(output/'server'))
        manifest['available_surfaces'].extend(['tcp', 'tcp4'])
    if a.embedded_commands:
        # fixed-clock is needed by the adapter's persistent modes; record the feature union.
        adapted = build('commands', ['-p', 'nazo-state-server', '--lib', '--features', 'nazo-state/fixed-clock'])
        driver('commands-driver', adapted, 'embedded_commands', ['--extern', 'nazo_state_server='+library(adapted, 'nazo_state_server')])
        manifest['available_surfaces'].extend(['commands', 'request'])
    if before != identity(repo):
        raise RuntimeError('source changed during the build; discard these binaries')
    manifest['complete'] = True
    (output/'manifest.json').write_text(json.dumps(manifest, indent=2)+'\n')
    (output/'manifest.incomplete.json').unlink()
    target_lock.close()
    print(output/'manifest.json', flush=True)


if __name__ == '__main__':
    main()
