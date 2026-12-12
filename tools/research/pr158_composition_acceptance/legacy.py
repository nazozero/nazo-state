"""Read original legacy receipts without rewriting paths or old conclusions."""
import copy
from pathlib import Path

from common import (KINDS, CANDIDATE, artifact_metadata, config, contracts, framework,
                    inputs, mapped_binary, payload_file, r2, read, require, sha)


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
    require({(row['crate'], row['kind']) for row in commands} == {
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


def legacy_payload(root, label, review, source):
    """Select only baseline from this artifact; its old candidate is never used."""
    root = Path(root).resolve()
    pin = review['legacy'][label]
    frozen = config()['legacy'][label]
    require(all(pin[key] == frozen[key] for key in ('source_sha', 'run_id', 'artifact_id')),
            'legacy source/run/artifact was substituted')
    if frozen['archive_sha256'] is not None:
        require(pin['archive_sha256'] == frozen['archive_sha256'], 'legacy fixed digest differs')
    require(pin['actual_inputs_reviewed'] is True, 'legacy actual input review is missing')
    api = artifact_metadata(root / 'artifact-api.json', pin)
    original = read(payload_file(root, pin['manifest']))
    plan = read(payload_file(root, pin['plan']))
    require(plan['sources']['baseline'] == source and source['sha'] == pin['source_sha']
            and plan['profile'] == contracts.PROFILE, 'legacy baseline source/plan differs')
    require(api['workflow_run']['head_sha'] == plan['infra_head'], 'legacy artifact belongs to another producer')
    original_profile(original, source)
    selected = ('server', 'native-driver', 'wire-driver') if label == 'main' else ('server', 'commands-driver')
    runtime = copy.deepcopy(original)
    runtime['binaries'], mapping = {}, {}
    for name in selected:
        runtime['binaries'][name], mapping[name] = mapped_binary(root, original['binaries'][name])
    if label == 'main':
        wire = original['binaries']['wire-driver']
        require(wire['product_dependencies'] == [] and 'wire_only' in wire['actual_command'],
                'shared wire driver is not the original product-independent ELF')
    evidence = {'manifest': pin['manifest'], 'plan': pin['plan'], 'artifact_id': pin['artifact_id'],
                'source': original['source'], 'mapping': mapping, 'original_receipts_unchanged': True}
    recovery = None
    if label == 'main':
        original_recovery = read(payload_file(root, pin['recovery']))
        baseline = original_recovery['cases']['baseline']
        require(baseline['completed_cases'] == 48
                and baseline['server_sha256'] == original['binaries']['server']['sha256'],
                'original main 48-case recovery evidence is not bound to its server')
        require(original_recovery['source_sha256'] == plan['harness']['sync_group_recovery.rs']['sha256'],
                'original recovery ELF source identity differs')
        binary, relocation = mapped_binary(root, original_recovery['binary'])
        recovery = {'binary': binary, 'source_sha256': original_recovery['source_sha256'],
                    'inherited_main': baseline, 'receipt': pin['recovery'], 'mapping': relocation}
    return runtime, evidence, recovery


def current_payload(root, review):
    root = Path(root).resolve()
    pin = review['candidate']
    require(pin['actual_inputs_reviewed'] is True, 'new source/default build review is incomplete')
    api = artifact_metadata(root / 'artifact-api.json', pin)
    receipt_path = payload_file(root, {'path': 'receipt.json', 'sha256': pin['receipt_sha256']})
    receipt = read(receipt_path)
    require(receipt['schema'] == 'pr158-composition-current-elf-v1'
            and receipt['profile'] == contracts.PROFILE and receipt['controller_inputs'] == inputs(),
            'new producer schema/profile/controller differs')
    require(api['workflow_run']['head_sha'] == receipt['producer']['head'],
            'new artifact belongs to another controller producer')
    require(set(receipt['sources']) == {'candidate'}
            and receipt['sources']['candidate']['sha'] == CANDIDATE['sha']
            and receipt['sources']['candidate']['tree'] == CANDIDATE['tree'], 'new producer source differs')
    r2.verified_cache_evidence(root, receipt, 'candidate')
    manifest = read(payload_file(root, {'path': 'builds/candidate/manifest.json',
        'sha256': receipt['build_manifests']['candidate']}))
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
        runtime['binaries'][kind], mapping[kind] = mapped_binary(root, manifest['binaries'][kind])
    return runtime, {'receipt_sha256': sha(receipt_path), 'mapping': mapping,
                     'manifest_sha256': receipt['build_manifests']['candidate']}, receipt
