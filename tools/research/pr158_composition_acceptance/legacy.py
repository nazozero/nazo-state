"""Read original legacy receipts without rewriting paths or old conclusions."""
import copy
from pathlib import Path

from common import (KINDS, CANDIDATE, FIRST_PRODUCER, LEGACY_PRODUCER, LEGACY_PREFIX,
                    config, contracts, first_producer, fixed_git_inputs, framework,
                    mapped_binary, payload_file, r2, read, require, sha, verified_transport)


def original_profile(manifest, source):
    require(manifest['complete'] is True and manifest['source'] == {
        'head': source['sha'], 'tree': source['tree'], 'dirty': False}, 'original source manifest differs')
    require(manifest['source_contract'] == source and manifest['profile'] == contracts.PROFILE,
            'original checked-in profile/source contract differs')
    require(manifest['driver_source_sha256'] == sha(r2.HERE / 'driver.rs'), 'original driver bytes differ')
    require(manifest['cargo_config'] == [] and manifest['rustc'].startswith('rustc 1.100.0 ')
            and manifest['environment']['CARGO_INCREMENTAL'] == '0', 'original compiler/configuration differs')
    for label in ('core', 'server'):
        require(sorted(manifest[label + '_features']) == source['features'][label],
                'original default feature closure differs')
    commands = manifest['actual_rustc_commands']
    require(len(commands) == 3 and {(row['crate'], row['kind']) for row in commands} == {
        ('nazo_state', 'lib'), ('nazo_state_server', 'lib'), ('nazo_state_server', 'bin')},
        'original first-party rustc producer inventory differs')
    for row in commands:
        options = framework.codegen_options(row['argv'])
        require(options.get('opt-level') == '3' and options.get('debuginfo') == '1'
                and options.get('codegen-units') == '1', 'original rustc release flags differ')
        require(options.get('lto') == 'thin' if row['kind'] == 'bin'
                else options.get('linker-plugin-lto') in ('', 'yes'),
                'original ThinLTO producer flags differ')
    return manifest


def ordinary_driver_contract(manifest, kinds):
    """Match the original argv, including cfg and exact reported runtime externs."""
    directories = sorted({str(Path(name).parent) for row in manifest['artifacts'] for name in row['filenames']})
    for kind in kinds:
        binary = manifest['binaries'][kind]
        argv = binary['actual_command']
        prefix = 'tools/research/pr158_typed_lifecycle/' if manifest['source']['head'] == CANDIDATE['sha'] else LEGACY_PREFIX
        sources = [value for value in argv if value.endswith('.rs')]
        require(len(sources) == 1 and Path(sources[0]).is_absolute()
                and sources[0].endswith('/' + prefix + 'driver.rs'), 'driver source locator differs')
        expected = [manifest['compiler_elf']['path'], *contracts.DRIVER_FLAGS,
                    '--check-cfg', 'cfg(wire_only)', '--check-cfg', 'cfg(embedded_commands)']
        if kind == 'wire-driver':
            names = ('libc',)
            expected += ['--cfg', 'wire_only', '--extern', 'libc=' + manifest['linked_rlibs']['libc']['path']]
            dependency = binary['signal_runtime_dependency']
            require(binary['product_dependencies'] == [] and dependency['name'] == 'libc'
                    and dependency['source_role'] == 'baseline'
                    and all(dependency[key] == manifest['linked_rlibs']['libc'][key] for key in ('sha256', 'retained_path')),
                    'wire driver dependency differs')
        else:
            require(kind in ('native-driver', 'commands-driver'), 'unexpected ordinary driver')
            if kind == 'commands-driver':
                expected += ['--cfg', 'embedded_commands']
            expected += [value for directory in directories for value in ('-L', 'dependency=' + directory)]
            names = ('nazo_state', 'libc', *(['nazo_state_server'] if kind == 'commands-driver' else []))
            expected += [value for name in names for value in
                         ('--extern', name + '=' + manifest['linked_rlibs'][name]['source_path'])]
            require(binary['linked_rlibs'] == {name: manifest['linked_rlibs'][name]['sha256'] for name in names},
                    'ordinary driver runtime rlib identity differs')
        expected += [sources[0], '-o', binary['source_path']]
        if argv != expected:
            mismatch = next((i for i in range(min(len(argv), len(expected))) if argv[i] != expected[i]),
                            min(len(argv), len(expected)))
            require(False, 'ordinary driver compiler/flags/cfg/runtime inputs differ: ' + kind
                    + '; first index=' + str(mismatch) + '; actual=' + repr(argv[mismatch:mismatch + 2])[:500]
                    + '; expected=' + repr(expected[mismatch:mismatch + 2])[:500])


def compatible_builds(manifests):
    # Historical host-derived shards and vanished producer paths are deliberately
    # not compared. Each source's feature closure is checked independently.
    for field in ('profile', 'driver_source_sha256', 'rustc', 'cargo', 'cargo_config'):
        values = [manifest[field] for manifest in manifests.values()]
        require(all(value == values[0] for value in values), 'build contract differs across arms: ' + field)
    compilers = [(m['compiler_elf']['sha256'], m['compiler_elf']['bytes']) for m in manifests.values()]
    require(len(set(compilers)) == 1, 'actual compiler ELF differs across arms')


def observed_record(root, reference):
    relative = Path(reference['path'])
    require(not relative.is_absolute() and '..' not in relative.parts, 'legacy record escaped its root')
    path = Path(root).resolve() / relative
    require(path.resolve() == path, 'legacy record is aliased')
    value = read(path)
    digest = sha(path)
    if reference['sha256'] is not None:
        require(digest == reference['sha256'], 'previously observed legacy record changed')
    return value, {'path': relative.as_posix(), 'sha256': digest,
                   'observation': 'previously-observed' if reference['sha256'] is not None else 'first-use-observed'}


def legacy_records(root, label, review, source, git_identity=None, archive_only=False):
    """All unknown small hashes are observations after verified archive bytes."""
    pin = review['legacy'][label]
    frozen = config()['legacy'][label]
    require(all(pin[key] == frozen[key] for key in ('source_sha', 'run_id', 'artifact_id', 'archive_sha256')),
            'legacy source/run/artifact was substituted')
    api, transport = verified_transport(root, pin, complete=not archive_only)
    original, manifest_ref = observed_record(root, pin['manifest'])
    plan, plan_ref = observed_record(root, pin['plan'])
    expected = (git_identity or fixed_git_inputs())['legacy']
    require(plan['sources']['baseline'] == source and source['sha'] == pin['source_sha']
            and plan['profile'] == contracts.PROFILE
            and plan['comparison'] == ('main-native-tcp' if label == 'main' else 'pr-commands-request'),
            'legacy baseline source/plan differs')
    require(api['workflow_run']['head_sha'] == plan['infra_head'] == LEGACY_PRODUCER
            and plan['infra_tree'] == expected['tree'] and plan['harness'] == expected['harness']
            and plan['driver_flags'] == contracts.DRIVER_FLAGS
            and plan['github']['GITHUB_SHA'] == LEGACY_PRODUCER
            and plan['github']['GITHUB_RUN_ID'] == str(pin['run_id'])
            and plan['github']['GITHUB_RUN_ATTEMPT'] == '1', 'legacy producer/Git/controller/attempt differs')
    original_profile(original, source)
    require(original['compiler_elf'] == plan['compiler_elf'], 'legacy manifest/plan compiler differs')
    drivers = ('native-driver', 'wire-driver') if label == 'main' else ('commands-driver',)
    ordinary_driver_contract(original, drivers)
    for name in ('server', *drivers):
        expected_path = 'builds/shared/wire-driver' if name == 'wire-driver' else 'builds/baseline/bin/' + name
        require(original['binaries'][name]['retained_path'] == expected_path,
                'legacy baseline selected a different retained role')
    records = {'manifest': manifest_ref, 'plan': plan_ref}
    recovery = None
    if label == 'main':
        recovery, recovery_ref = observed_record(root, pin['recovery'])
        records['recovery'] = recovery_ref
        baseline = recovery['cases']['baseline']
        require(baseline['completed_cases'] == 48
                and baseline['server_sha256'] == original['binaries']['server']['sha256'],
                'original main 48-case recovery evidence is not bound to its server')
        # Revalidate the already stored structured result with the unchanged
        # original predicate. This is not an oracle rerun or raw-cell analysis.
        fields = ('mode', 'disable_group', 'explicit_barrier', 'shared', 'width',
                  'recovered_keys', 'writers', 'waves', 'crash_signal')
        rows = baseline['combinations']
        require(len(rows) == 48 and all(isinstance(row, list) and len(row) == len(fields)
                and all(isinstance(value, str) for value in row) for row in rows),
                'original stored recovery result shape differs')
        normalized = '\n'.join(' '.join(name + '=' + value for name, value in zip(fields, row)) for row in rows)
        require([list(row) for row in framework.recovery_cases(normalized)] == rows,
                'original stored recovery combinations differ')
        require(recovery['source_sha256'] == expected['harness']['sync_group_recovery.rs']['sha256'],
                'original recovery ELF source differs from fixed Git')
        require(recovery['binary']['retained_path'] == 'builds/shared/sync-group-recovery',
                'original shared recovery locator differs')
        argv = recovery['command']
        sources = [value for value in argv if value.endswith('.rs')]
        require(len(sources) == 1 and sources[0].endswith('/' + LEGACY_PREFIX + 'sync_group_recovery.rs')
                and argv == [original['compiler_elf']['path'], *contracts.DRIVER_FLAGS, '--test',
                             sources[0], '-o', recovery['binary']['source_path']],
                'original recovery compiler/flags/source differ')
    return original, plan, recovery, records, transport


def legacy_payload(root, label, review, source):
    """Select only baseline from this artifact; its old candidate is never used."""
    root = Path(root).resolve()
    original, plan, original_recovery, records, transport = legacy_records(root, label, review, source)
    selected = ('server', 'native-driver', 'wire-driver') if label == 'main' else ('server', 'commands-driver')
    runtime = copy.deepcopy(original)
    runtime['binaries'], mapping = {}, {}
    for name in selected:
        runtime['binaries'][name], mapping[name] = mapped_binary(root, original['binaries'][name])
    evidence = {'records': records, 'transport': transport, 'artifact_id': review['legacy'][label]['artifact_id'],
                'source': original['source'], 'mapping': mapping, 'original_receipts_unchanged': True}
    recovery = None
    if label == 'main':
        baseline = original_recovery['cases']['baseline']
        binary, relocation = mapped_binary(root, original_recovery['binary'])
        recovery = {'binary': binary, 'source_sha256': original_recovery['source_sha256'],
                    'inherited_main': baseline, 'receipt': records['recovery'], 'mapping': relocation}
    return runtime, evidence, recovery


def current_payload(root, review):
    root = Path(root).resolve()
    pin = review['candidate']
    require(pin['reader_reviewed'] is True and pin['qualification'] == 'first-use-from-verified-zip',
            'new source/default reader review is incomplete')
    api, transport = verified_transport(root, pin)
    receipt, receipt_ref = observed_record(root, {'path': 'receipt.json', 'sha256': pin['receipt_sha256']})
    require(receipt['schema'] == 'pr158-composition-current-elf-v1'
            and receipt['profile'] == contracts.PROFILE and receipt['controller_inputs'] == first_producer()['inputs'],
            'new producer schema/profile/controller differs')
    require(api['workflow_run']['head_sha'] == receipt['producer']['head'] == FIRST_PRODUCER['head']
            and receipt['producer']['tree'] == FIRST_PRODUCER['tree'] and pin['producer'] == FIRST_PRODUCER,
            'new artifact belongs to another controller producer')
    producer_plan = read(payload_file(root, {'path': 'plan.json', 'sha256': receipt['producer']['plan_sha256']}))
    require(producer_plan['harness'] == receipt['controller_inputs']
            and producer_plan['infra_head'] == receipt['producer']['head']
            and producer_plan['infra_tree'] == receipt['producer']['tree']
            and producer_plan['sources'] == receipt['sources']
            and producer_plan['profile'] == receipt['profile']
            and producer_plan['compiler_elf'] == receipt['compiler_elf'], 'first producer plan differs from receipt')
    require(set(receipt['sources']) == {'candidate'}
            and receipt['sources']['candidate']['sha'] == CANDIDATE['sha']
            and receipt['sources']['candidate']['tree'] == CANDIDATE['tree'], 'new producer source differs')
    r2.verified_cache_evidence(root, receipt, 'candidate')
    manifest = read(payload_file(root, {'path': 'builds/candidate/manifest.json',
        'sha256': receipt['build_manifests']['candidate']}))
    original_profile(manifest, receipt['sources']['candidate'])
    ordinary_driver_contract(manifest, ('native-driver', 'commands-driver'))
    require(manifest['build_anchors']['first_party_artifacts'] and all(
        row['fresh'] is False for row in manifest['build_anchors']['first_party_artifacts']),
        'new first-party producer reused a cache')
    ledger = read(payload_file(root, manifest['retained_link_inputs']))
    require(ledger['complete'] is True and ledger['role'] == 'candidate', 'new link closure is incomplete')
    # Each retained input was hashed by the producer. Actual payload presence and
    # size are checked here; the immutable archive and root review bind its bytes.
    for row in ledger['files']:
        path = root / row['path']
        require(path.is_file() and path.resolve() == path and path.stat().st_size == row['bytes'],
                'new retained link input is missing or changed')
    runtime, mapping = copy.deepcopy(manifest), {}
    for kind in KINDS:
        require(manifest['binaries'][kind]['retained_path'] == 'builds/candidate/bin/' + kind,
                'current producer selected another retained role')
        runtime['binaries'][kind], mapping[kind] = mapped_binary(root, manifest['binaries'][kind])
    return runtime, {'receipt': receipt_ref, 'mapping': mapping, 'transport': transport,
                     'producer': FIRST_PRODUCER,
                     'manifest_sha256': receipt['build_manifests']['candidate']}, receipt
