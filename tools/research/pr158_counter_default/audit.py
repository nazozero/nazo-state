"""Small source/rustc audits reused from 9430f6ad; no product or benchmark execution.

The three rustc-command helpers and source/feature contract below retain the
original logic. The forbidden compiler specialization list additionally checks
explicit target-feature/tune-cpu flags. No full-panel Study/controller is copied.
"""
import hashlib
import os
from pathlib import Path
import re
import shlex
import subprocess
import tomllib

CAPABILITIES = {'lua', 'replication', 'cluster', 'sentinel', 'vector',
                'timeseries', 'probabilistic', 'json', 'search'}

def single_option(tokens, flag):
    values = [tokens[i+1] for i, token in enumerate(tokens[:-1]) if token == flag]
    if len(values) != 1:
        raise RuntimeError(f'expected one {flag}: {values}')
    return values[0]


def codegen_options(tokens):
    result = {}
    for i, token in enumerate(tokens):
        value = tokens[i+1] if token == '-C' and i+1 < len(tokens) else token[2:] if token.startswith('-C') else None
        if value is None:
            continue
        key, _, argument = value.partition('=')
        if key in result:
            raise RuntimeError('duplicate rustc codegen option: '+key)
        result[key] = argument
    return result


def first_party_commands(stderr, expected_features):
    """Read executed rustc commands, never infer release settings from a job name."""
    plain = re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', stderr)
    records = []
    for line in plain.splitlines():
        if ('Running `' not in line
                or not re.search(r'--crate-name (?:nazo_state|nazo_state_server)(?:\s|$)', line)):
            continue
        tokens = shlex.split(line.split('Running `', 1)[1].rsplit('`', 1)[0])
        crate = single_option(tokens, '--crate-name')
        if crate not in ('nazo_state', 'nazo_state_server'):
            continue
        kind = single_option(tokens, '--crate-type')
        options = codegen_options(tokens)
        required = {'opt-level': '3', 'codegen-units': '1', 'debuginfo': '1'}
        if any(options.get(key) != value for key, value in required.items()):
            raise RuntimeError(f'actual {crate}/{kind} is not default O3/ThinLTO/CGU1/debug1: {options}')
        if options.get('debug-assertions', 'off') not in ('off', 'no', 'false'):
            raise RuntimeError('release debug assertions were overridden')
        if any(key in options for key in ('target-cpu', 'target-feature', 'tune-cpu', 'profile-generate', 'profile-use', 'incremental')):
            raise RuntimeError('unplanned compiler profile/CPU override')
        if kind == 'bin' and options.get('lto') != 'thin':
            raise RuntimeError('actual service linker did not use ThinLTO')
        if kind != 'bin':
            # Cargo may defer the library's ThinLTO to the final executable.
            # Both the original flags and the final executable are retained.
            if (options.get('lto') not in (None, 'thin')
                    or (options.get('embed-bitcode') in ('no', 'off', 'false') and 'linker-plugin-lto' not in options)):
                raise RuntimeError('library cannot participate in the checked-in ThinLTO profile')
        actual = sorted(token.split('=', 1)[1].strip('"') for i, token in enumerate(tokens)
                        if i and tokens[i-1] == '--cfg' and token.startswith('feature='))
        wanted = expected_features['core' if crate == 'nazo_state' else 'server']
        if actual != sorted(wanted):
            raise RuntimeError(f'actual rustc feature cfg differs for {crate}/{kind}: {actual} != {wanted}')
        records.append(dict(crate=crate, kind=kind, argv=tokens, codegen=options,
                            features=actual, original=line))
    identities = [(row['crate'], row['kind']) for row in records]
    if sorted(identities) != [('nazo_state', 'lib'), ('nazo_state_server', 'bin'), ('nazo_state_server', 'lib')]:
        raise RuntimeError('expected exactly the executed core library, service library and service binary commands')
    return records



def full_sha(value):
    if not isinstance(value,str) or not re.fullmatch('[0-9a-f]{40}',value):raise ValueError('complete lowercase 40-character commit SHA required')
    return value

def git(repo,*args):
    return subprocess.check_output(['git',*args],cwd=repo,text=True).strip()

def manifest(repo,sha,path):
    raw=subprocess.check_output(['git','show',sha+':'+path],cwd=repo)
    return tomllib.loads(raw.decode()),dict(path=path,blob=git(repo,'rev-parse',sha+':'+path),bytes=len(raw),sha256=hashlib.sha256(raw).hexdigest())

def local_closure(table,seeds):
    selected=set(seeds);todo=list(seeds)
    while todo:
        feature=todo.pop()
        if feature not in table:raise ValueError('undeclared local feature '+feature)
        for dep in table[feature]:
            if dep in table and dep not in selected:selected.add(dep);todo.append(dep)
    return selected

def feature_contract(core,service):
    sf=service.get('features',{});cf=core.get('features',{})
    public=local_closure(sf,['default'] if 'default' in sf else [])
    dependency=service['dependencies']['nazo-state']
    if not isinstance(dependency,dict):raise ValueError('explicit core dependency required')
    seeds=set(dependency.get('features',[]))
    if dependency.get('default-features',True) and 'default' in cf:seeds.add('default')
    for feature in public:
        for edge in sf[feature]:
            if edge.startswith('nazo-state/'):seeds.add(edge.split('/',1)[1])
            elif edge.startswith('nazo-state?/'):raise ValueError('optional core forwarding needs reviewed resolver contract')
    return dict(core=sorted(local_closure(cf,seeds)),server=sorted(public))

def source_contract(repo,sha,final=False,commands=False):
    full_sha(sha)
    if git(repo,'cat-file','-t',sha)!='commit':raise ValueError('source is not a commit')
    core,cr=manifest(repo,sha,'Cargo.toml');service,sr=manifest(repo,sha,'crates/nazo-state-server/Cargo.toml')
    profile=core.get('profile',{}).get('release',{})
    if profile!={'debug':1,'lto':'thin','codegen-units':1}:raise ValueError('checked-in default release profile changed')
    features=feature_contract(core,service)
    if final and not CAPABILITIES<=set(features['server']):raise ValueError('full default graph must enable all nine capabilities')
    if commands and not git(repo,'ls-tree','--name-only',sha,'crates/nazo-state-server/src/embedded.rs'):raise ValueError('source lacks real EmbeddedCommands API')
    return dict(sha=sha,tree=git(repo,'rev-parse',sha+'^{tree}'),manifests=[cr,sr],features=features,
                checked_in_release_profile=profile,default_capabilities=sorted(CAPABILITIES) if final else None)



def clean_environment(cargo_home):
    # 9430 environment policy, with inherited profiler/allocator and CI CGU
    # helpers removed too. These are controller settings, not profile overrides.
    env = os.environ.copy()
    removed = []
    extra = {'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'RUSTC_BOOTSTRAP',
             'RUSTC', 'RUSTDOC', 'SERVICE_CGU', 'LD_PRELOAD', 'LD_LIBRARY_PATH',
             'GLIBC_TUNABLES', 'RUST_MIN_STACK', 'RUST_LOG', 'RUST_BACKTRACE',
             'RUST_LIB_BACKTRACE', 'H_PROFILE_FD', 'OWNER', 'VALUE_BYTES', 'KEYS',
             'RESIDENT_KEYS', 'KEY_BYTES', 'PIPELINE', 'BATCH_LIMIT', 'MIN_BATCHES',
             'MAX_MS', 'COMMAND_API', 'HISTOGRAM', 'REQUEST_BYTE_LIMIT',
             'HOLD_AFTER_VERIFY', 'WAL_BUDGET_SIGNAL'}
    for key in list(env):
        if (key.startswith(('CARGO_', 'NAZO_', 'MALLOC_', 'DYLD_'))
                or 'RUSTFLAGS' in key or key in extra):
            removed.append(key)
            del env[key]
    env.update(RUSTUP_TOOLCHAIN='1.100.0', CARGO_BUILD_JOBS='2',
               CARGO_INCREMENTAL='0', CARGO_TERM_COLOR='never',
               CARGO_HOME=str(cargo_home))
    return env, sorted(removed)


def reject_cargo_configuration(source, cargo_home):
    directories = [source, *source.parents]
    found = [str(directory / name) for directory in directories
             for name in ('.cargo/config', '.cargo/config.toml')
             if (directory / name).exists()]
    found += [str(cargo_home / name) for name in ('config', 'config.toml')
              if (cargo_home / name).exists()]
    if found:
        raise RuntimeError('unexpected Cargo configuration: ' + repr(found))
