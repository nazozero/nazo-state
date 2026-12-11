#!/usr/bin/env python3
"""Supplemental read-only source/Cargo/manifest linkage for the framing ZIP.

This does not rerun the performance auditor or claim that missing ELF bytes
were hashed. Cargo JSON proves the listed features and exposed profile fields;
LTO/codegen-units are documented execution overrides, not verbose rustc flags.
"""
import argparse
import json
from pathlib import Path
import traceback
from framing_independent_recheck import Audit, Archive, BASE, CANDIDATE, TREES, sha

CORE = ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'search', 'timeseries', 'vector']
SERVICE = ['default', 'probabilistic', 'sentinel', 'timeseries', 'vector']
PROFILE = dict(opt_level='3', debuginfo=0, debug_assertions=False, overflow_checks=False, test=False)
OVERRIDES = dict(CARGO_PROFILE_RELEASE_OPT_LEVEL='3', CARGO_PROFILE_RELEASE_LTO='off',
                 CARGO_PROFILE_RELEASE_DEBUG='0', CARGO_PROFILE_RELEASE_CODEGEN_UNITS='128')


def relative(path):
    for marker in ('builds', 'runs', 'wire-build', 'correctness', 'commands', 'harness'):
        token = '/' + marker + '/'
        if token in path:
            return marker + '/' + path.split(token, 1)[1]
    raise ValueError('Unrecognized archived receipt path: ' + path)


def receipt(a, z, record, context):
    body = z.read(relative(record['path']))
    a.equal(sha(body), record['sha256'], context + ' SHA256')
    if 'bytes' in record:
        a.equal(len(body), record['bytes'], context + ' length')
    return body


def run(args, a):
    z = Archive(args.archive, a)
    manifests, sources = {}, {}
    a.report = dict(checks=0, sources={}, panels={}, correctness_identity={},
        evidence_boundary='No service/dependency ELF bodies in this workflow artifact. Source before/after and Cargo outputs are retained receipts. O3/features are actual Cargo artifact fields; LTO-off/CGU128 are explicit execution overrides, not independently observed verbose rustc arguments.')
    for arm, commit in [('baseline', BASE), ('framing', CANDIDATE)]:
        root = 'builds/' + arm + '/'
        m = z.obj(root + 'manifest.json'); manifests[arm] = m
        before, after, freeze = [z.obj(root + name + '.json') for name in ('source-before', 'source-after', 'freeze')]
        sources[arm] = before
        for title, observed in [('before', before), ('after', after)]:
            a.equal(observed['head'], commit, arm + title + ' commit')
            a.equal(observed['tree'], TREES[arm], arm + title + ' tree')
            a.equal(observed['dirty_status'], '', arm + title + ' clean source')
        a.equal(set(before['tracked_files']), set(after['tracked_files']), arm + ' source file set')
        for name, record in before['tracked_files'].items():
            a.equal(record, after['tracked_files'][name], arm + ' unchanged source ' + name)
        a.equal(m['head'], commit, arm + ' manifest commit')
        a.equal(m['head_tree'], TREES[arm], arm + ' manifest tree')
        a.equal(m['exit_code'], 0, arm + ' build exit')
        a.check(m['complete'] and m['sources_unchanged'], arm + ' build complete')
        a.equal(m['source_diff_sha256'], sha(b''), arm + ' clean source diff')
        for name, digest in m['source_sha256'].items():
            a.equal(digest, before['tracked_files'][name]['sha256'], arm + ' builder source ' + name)
        for key, value in OVERRIDES.items():
            a.equal(m['environment'][key], value, arm + ' execution override ' + key)
        a.equal(m['command'][1:], ['build', '--offline', '--locked', '--release', '--message-format=json-render-diagnostics',
                                  '-p', 'nazo-state-server', '--bin', 'nazo-state-server'], arm + ' actual Cargo command')
        a.check(m['rustc'].startswith('rustc 1.100.0 '), arm + ' exact Rust toolchain')
        actual = [json.loads(line) for line in z.read(root + 'build.jsonl').splitlines() if line.strip()]
        named = {x['target']['name']: x for x in actual if x.get('reason') == 'compiler-artifact'
                 and x['target']['name'] in ('nazo_state', 'nazo_state_server', 'nazo-state-server')}
        a.equal(len(named), 3, arm + ' three actual product artifacts')
        artifact_summary = []
        for artifact in m['artifacts']:
            name = artifact['target']['name']
            a.equal(artifact, named[name], arm + ' unchanged actual Cargo artifact ' + name)
            a.equal(artifact['features'], CORE if name == 'nazo_state' else SERVICE, arm + ' actual features ' + name)
            a.equal(artifact['profile'], PROFILE, arm + ' actual profile ' + name)
            a.equal(artifact['fresh'], False, arm + ' actual fresh flag ' + name)
            artifact_summary.append(dict(target=name, features=artifact['features'], profile=artifact['profile'], fresh=artifact['fresh']))
        a.equal(json.loads(receipt(a, z, freeze['manifest'], arm + ' freeze manifest')), m, arm + ' freeze-to-build binding')
        a.check(freeze['complete'] and freeze['sources_unchanged'], arm + ' freeze complete')
        a.equal(freeze['ref']['commit'], commit, arm + ' freeze commit')
        a.equal(freeze['ref']['tree'], TREES[arm], arm + ' freeze tree')
        frozen_server = [record for record in freeze['immutable_artifacts'] if record['path'] == m['server']['path']]
        a.equal(len(frozen_server), 1, arm + ' frozen server identity')
        a.equal(frozen_server[0]['sha256'], m['server']['sha256'], arm + ' server SHA linkage')
        log = z.read(root + 'build.log').decode()
        a.report['sources'][arm] = dict(commit=commit, tree=TREES[arm], tracked_files=len(before['tracked_files']),
            builder_source_hashes=len(m['source_sha256']), actual_cargo_artifacts=artifact_summary,
            server_identity=m['server'], source_path=freeze['source_path'],
            recorded_overrides=OVERRIDES, verbose_rustc_arguments_present='Running `' in log,
            lto_codegen_literals_present=('lto=' in log or 'codegen-units=' in log))
    a.equal(a.report['sources']['baseline']['source_path'], a.report['sources']['framing']['source_path'], 'same absolute build source path')
    changes = [name for name in sources['baseline']['tracked_files'] if sources['baseline']['tracked_files'][name] != sources['framing']['tracked_files'].get(name)]
    a.equal(set(changes), {'crates/nazo-state-server/src/lib.rs', 'docs/convergence/source-manifest.json'}, 'only frozen production source delta')
    a.report['recorded_changed_paths'] = changes
    wire = z.obj('wire-build/wire-manifest.json')
    a.check(wire['complete'], 'wire build complete')
    a.equal(sha(z.read('wire-build/driver.rs')), wire['source']['sha256'], 'wire actual source SHA')
    for panel in ('baseline-smoke', 'candidate-smoke', 'all-cases-aa', 'all-cases-ab'):
        config = z.obj('configs/' + panel + '.json')
        identity = z.obj('runs/' + panel + '/identity.json')
        a.equal(identity['wire_driver_attachment']['manifest'], wire, panel + ' exact wire manifest')
        for role, item in config['roles'].items():
            arm = 'framing' if role.startswith('candidate') else 'baseline'
            a.equal(json.loads(receipt(a, z, item, panel + '/' + role + ' source receipt')), manifests[arm], panel + '/' + role + ' actual manifest')
            a.equal(identity['manifests'][role], manifests[arm], panel + '/' + role + ' identity manifest')
        for row in z.lines('runs/' + panel + '/runs.jsonl'):
            a.equal(row['wire_sha256'], wire['binary']['sha256'], panel + ' row wire SHA')
        a.report['panels'][panel] = dict(manifest_roles=list(config['roles']), wire_sha256=wire['binary']['sha256'])
    for arm in ('baseline', 'candidate'):
        m = manifests['baseline' if arm == 'baseline' else 'framing']
        for suite in ('network_semantics', 'tracking_tcp', 'framing_wire_cases'):
            name = arm + '-' + suite
            r = z.obj('correctness/' + name + '/report.json')
            a.equal(r['binary_sha256'], m['server']['sha256'], name + ' measured same server SHA')
            a.equal(r['binary'], m['server']['path'], name + ' measured same server path')
            a.equal(r['script_sha256'], sha(z.read('harness/correctness/' + suite + '.py')), name + ' actual suite source')
            a.report['correctness_identity'][name] = dict(binary_sha256=r['binary_sha256'], script_sha256=r['script_sha256'])


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--archive', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    a = Audit()
    try:
        run(args, a)
    except Exception as error:
        a.errors.append(dict(type=type(error).__name__, message=str(error), traceback=traceback.format_exc()))
    a.report.update(checks=a.checks, integrity_errors=a.errors, integrity_passed=not a.errors)
    args.output.write_text(json.dumps(a.report, indent=2) + '\n')
    print(json.dumps(dict(checks=a.checks, integrity_errors=len(a.errors), first_errors=a.errors[:5])))
    raise SystemExit(1 if a.errors else 0)
