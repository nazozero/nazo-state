"""Pure read-only contracts, derived from the published PR158 normal importer.
No builder, compiler, product, subprocess, or dynamic helper execution.
"""
import hashlib
import json
import re
import shlex
from pathlib import Path, PurePosixPath
from urllib.parse import unquote

DRIVER_SHA = '3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6'
RUSTC_COMMIT = '0ef1bc386059596dada8fb65b50425aab2ea637a'
ORIGINAL_BUILDER_SHA = '21816fbe1904027e83638501e376e941291fa3e62acb310d796f9e7b94d6921b'
PROFILE = dict(opt_level='3', debuginfo=1, debug_assertions=False,
               overflow_checks=False, test=False)
NORMAL_PROFILE = PROFILE
SOURCE_CONTRACTS = {"6b95449d493b72690265a5ec23ec0c7dcad1bf8e":{"tree":"6892a9461443f7a5b9253d6e0a927e259284e4df","role":"main","core_features":["default","fixed-clock","persistence"],"server_features":[],"commands":False,"server_build_script":False},"e08ec3a4984c6d04eddd08bce13f3b87a95b2f20":{"tree":"882c9214b327023a414b7ddd898910a3977a2c79","role":"e08","core_features":["fixed-clock","json","key-watch","persistence","probabilistic","replication","search","timeseries","vector"],"server_features":["cluster","default","json","lua","probabilistic","replication","search","sentinel","timeseries","vector"],"commands":True,"server_build_script":True}}
COMPATIBILITY_POLICY = 'exact-main-e08-role-contracts-intentionally-different-full-default-closures-r1'

def require(value, message):
    if not value:
        raise ValueError(message)


def sha(path):
    with Path(path).open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def read(path):
    return json.loads(Path(path).read_text())


def save(path, value):
    path = Path(path)
    pending = path.with_name(path.name + '.pending')
    pending.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')
    pending.replace(path)


def cargo_rows(path):
    """Strict Cargo JSON plus explicitly identified -vv build-script forwarding."""
    def reject_constant(value):
        raise ValueError('non-JSON numeric constant: ' + value)

    def unique_object(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, 'duplicate JSON object key: ' + key)
            result[key] = value
        return result

    forwarded = re.compile(r'\[(?P<crate>[A-Za-z0-9_-]+) (?P<version>[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?)\] cargo::?[^\r\n]+')
    data = Path(path).read_bytes()
    lines = data.splitlines(keepends=True)
    records, forwarded_lines, line_numbers, prefixes = [], [], [], {}
    for number, raw in enumerate(lines, 1):
        line = raw.decode('utf-8')
        try:
            record = json.loads(line, parse_constant=reject_constant, object_pairs_hook=unique_object)
        except json.JSONDecodeError:
            match = forwarded.fullmatch(line.rstrip('\r\n'))
            require(match is not None, 'unknown non-JSON Cargo stdout at line ' + str(number))
            forwarded_lines.append(raw)
            line_numbers.append(number)
            prefix = match.group('crate') + ' ' + match.group('version')
            prefixes[prefix] = prefixes.get(prefix, 0) + 1
        else:
            require(isinstance(record, dict), 'Cargo JSON record is not an object at line ' + str(number))
            records.append(record)
    finished = [row for row in records if row.get('reason') == 'build-finished']
    require(len(finished) == 1 and finished[0]['success'] is True,
            'retained Cargo stream did not finish successfully')
    return dict(artifacts=[row for row in records if row.get('reason') == 'compiler-artifact'],
                receipt=dict(total_lines=len(lines), json_records=len(records),
                    forwarded_lines=len(forwarded_lines), forwarded_line_numbers=line_numbers,
                    forwarded_prefix_counts=prefixes,
                    forwarded_bytes=sum(map(len, forwarded_lines)),
                    forwarded_sha256=hashlib.sha256(b''.join(forwarded_lines)).hexdigest(),
                    full_stream_sha256=hashlib.sha256(data).hexdigest(),
                    accepted_non_json='Only [crate semver] cargo:... or cargo::...; raw stream is retained unchanged'))


def selected(rows, name, kind, features, fresh):
    values = [row for row in rows if row['target']['name'] == name and row['target']['kind'] == kind]
    require(len(values) == 1 and values[0]['profile'] == PROFILE
            and sorted(values[0]['features']) == features and values[0]['fresh'] is fresh,
            'normal source/feature/profile/freshness mismatch for ' + name)
    return values[0]


def link_profiles(ordinary, expected_count):
    commands = [command for command in ordinary['commands'] if Path(command[0]).name == 'rustc']
    require(len(commands) == expected_count, 'ordinary driver link command count differs')
    for command in commands:
        options = [command[i + 1] for i, token in enumerate(command[:-1]) if token == '-C']
        require(options == ['opt-level=3', 'codegen-units=1', 'lto=thin', 'debuginfo=1']
                and '--edition=2024' in command
                and not any('target-cpu' in token or 'target-feature' in token for token in command),
                'ordinary Rust driver optimization or CPU contract differs')


def normal_rustc_contract(path, expected_features):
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
        actual_features = sorted(argv[index + 1][len('feature='):].strip('"')
                                 for index, word in enumerate(argv[:-1])
                                 if word == '--cfg' and argv[index + 1].startswith('feature='))
        if actual_features != expected_features[name]:
            raise ValueError('actual rustc feature cfg differs for ' + name + '/' + kind)
        commands.append(dict(crate_name=name, crate_type=kind, argv=argv,
                             features=actual_features, codegen_options=options,
                             checked_in_release_cgu1=True))
    if sorted((item['crate_name'], item['crate_type']) for item in commands) != [
            ('nazo_state', 'lib'), ('nazo_state_server', 'bin'), ('nazo_state_server', 'lib')]:
        raise ValueError('Cargo verbose log lacks the exact three fresh normal first-party rustc commands')
    return commands


def feature_contract(manifest):
    # Paths differ across worktrees; actual target names/kinds/features do not.
    return {label: sorted({json.dumps([row['target']['name'], row['target']['kind'],
                                     sorted(row.get('features', []))])
                           for row in rows})
            for label, rows in manifest['artifacts'].items()}


def expected_source(contract):
    expected = SOURCE_CONTRACTS.get(contract['source'])
    require(expected is not None and contract['tree'] == expected['tree']
            and contract['role'] == expected['role']
            and contract['builder_kind'] == 'single-normal-cargo-global-main-e08-default-r1',
            'exact main/e08 source/tree/role differs')
    return expected


def source_contract(manifest, contract):
    base = manifest['base']
    require(manifest.get('complete') is True
            and manifest.get('version') == 'pr158-lua-recovery-r1'
            and manifest['builder_kind'] == contract['builder_kind']
            and manifest['source_hashes'] == contract['builder_sources'],
            'exact pinned normal helper source set differs')
    release_contract(base, contract)
    return manifest['builder_kind'], expected_source(contract)


def comparison_contract(manifest, contract):
    """Preserve every feature and artifact/profile for this exact current source."""
    kind, expected = source_contract(manifest, contract)
    server_features = expected['server_features']
    base = manifest['base']
    if (set(base['artifacts']) != {'normal'}
            or manifest['feature_contract'] != feature_contract(base)):
        raise ValueError('stored raw feature union differs from actual normal artifacts')
    repo = PurePosixPath(base['repository'])
    if not repo.is_absolute() or '..' in repo.parts:
        raise ValueError('normal repository identity is not an absolute canonical path')
    rows = base['artifacts']['normal']
    selected = {}
    for name, relative, expected_features in (
            ('nazo_state', 'src/lib.rs', expected['core_features']),
            ('nazo_state_server', 'crates/nazo-state-server/src/lib.rs', server_features)):
        matches = [row for row in rows
                   if row['target']['name'] == name and row['target']['kind'] == ['lib']]
        if len(matches) != 1:
            raise ValueError('normal first-party library roster differs: ' + name)
        row = matches[0]
        if (row['target']['src_path'] != str(repo / relative)
                or sorted(row['features']) != expected_features
                or row['profile'] != NORMAL_PROFILE or row['fresh'] is not False):
            raise ValueError('normal first-party source/features/profile differ: ' + name)
        selected[name] = row['package_id']
    server_id = selected['nazo_state_server']
    local_rows, server_targets, records, features = [], [], [], set()
    for row in rows:
        if row['profile']['test'] is not False:
            raise ValueError('test artifact is not a normal build input')
        package = row['package_id']
        target = dict(row['target'])
        source_path = target.pop('src_path')
        normalized_package = package
        if package.startswith('path+file://'):
            location, separator, fragment = package[len('path+file://'):].partition('#')
            location = PurePosixPath(unquote(location))
            source_path = PurePosixPath(source_path)
            if (not separator or not fragment or '..' in location.parts
                    or '..' in source_path.parts or row['fresh'] is not False):
                raise ValueError('invalid or reused repository-local producer')
            relative_package = location.relative_to(repo).as_posix()
            target['src_path'] = source_path.relative_to(repo).as_posix()
            normalized_package = ['repository', relative_package, fragment]
            local_rows.append(row)
            if package == selected['nazo_state'] and relative_package != '.':
                raise ValueError('Native producer is outside the repository root')
            if package == server_id and relative_package != 'crates/nazo-state-server':
                raise ValueError('service producer is outside its first-party package')
        elif package in selected.values():
            raise ValueError('first-party library has a non-local package identity')
        actual_features = sorted(row['features'])
        if len(actual_features) != len(set(actual_features)):
            raise ValueError('duplicate feature marker in normal artifact')
        if package == server_id:
            if actual_features != server_features:
                raise ValueError('one service target has a different full feature roster')
            server_targets.append((tuple(target['kind']), target['name'], target['src_path']))
            if target['kind'] in (['lib'], ['bin']) and row['profile'] != NORMAL_PROFILE:
                raise ValueError('service library/bin release profile differs')
        features.add(json.dumps([target['name'], target['kind'], actual_features]))
        records.append(json.dumps(dict(package=normalized_package, target=target,
                                       features=actual_features, profile=row['profile']), sort_keys=True))
    if local_rows != base['local_producer_artifacts']:
        raise ValueError('captured first-party producer list differs from the normal stream')
    expected_targets = [
        (('lib',), 'nazo_state_server', 'crates/nazo-state-server/src/lib.rs'),
        (('bin',), 'nazo-state-server', 'crates/nazo-state-server/src/main.rs'),
    ]
    if expected['server_build_script']:
        expected_targets.append((('custom-build',), 'build-script-build',
                                 'crates/nazo-state-server/build.rs'))
    if sorted(server_targets) != sorted(expected_targets):
        raise ValueError('full service build-script/lib/bin roster differs')
    # Keep multiplicity: equally named/profiled Cargo dependency variants must
    # not be collapsed into one presumed producer. Output/cache paths differ.
    return dict(policy=COMPATIBILITY_POLICY, source_role=expected['role'],
                expected_core_features=expected['core_features'],
                expected_server_features=server_features, feature_union={'normal': sorted(features)},
                normal_artifacts=sorted(records))


def release_contract(base, contract):
    expected = expected_source(contract)
    require(base.get('complete') is True
            and base['source']['head'] == contract['source']
            and base['source']['head_tree'] == contract['tree']
            and base['source']['dirty'] is False and not base['source']['untracked']
            and base['builder_kind'] == contract['builder_kind']
            and base['source_role'] == expected['role']
            and base['profile'] == 'release' and base['native_only'] is False
            and base['checked_in_release_profile'] == {'debug': 1, 'lto': 'thin', 'codegen-units': 1}
            and base['service_codegen_units'] == 1 and base['service_codegen_override_applied'] is False
            and base['wrapper_sha256'] is None and base['driver_source_sha256'] == DRIVER_SHA
            and 'release: 1.100.0\n' in base['rustc'] and RUSTC_COMMIT in base['rustc'],
            'exact default-CGU1 normal source/profile/compiler contract differs')
    environment = base['environment']
    require(not any(k in environment for k in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS',
                                              'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'RUSTC_BOOTSTRAP'))
            and not any(k.startswith('CARGO_PROFILE_RELEASE_') for k in environment),
            'unexpected compiler/profile overrides')

