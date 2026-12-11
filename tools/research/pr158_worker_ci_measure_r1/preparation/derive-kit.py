"""Source-only narrow derivation of the frozen Completion R2 six-job kit. No runtime imports."""
from pathlib import Path
import copy
import hashlib
import json
import shutil

ROOT = Path('/workspace/scratch/pr158-recovery-20261211-9b')
OLD = ROOT / 'recovery/completion-ci-measure-r2'
BUILD = ROOT / 'recovery/worker-affinity-service-build-r1'
NEW = ROOT / 'recovery/worker-ci-measure-r1'
WORKFLOW = 'pr158-worker-measure-r1.yml'
BUILDER_HEAD = 'bd6f1282a288c2b462e8b11db740664d2504517c'
RUN = 48870209774


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read(path):
    return json.loads(path.read_text())


def save(path, data):
    path.write_text(json.dumps(data, indent=2, sort_keys=True) + '\n')


def replace_exact(text, changes):
    for old, new in changes:
        assert old in text, old
        text = text.replace(old, new)
    return text


def main():
    assert not NEW.exists()
    old_pins = read(OLD / 'source-pins.json')
    for name, row in old_pins.items():
        path = OLD / name
        assert path.stat().st_size == row['bytes'] and sha(path) == row['sha256'], name
    build_pins = read(BUILD / 'source-pins.json')
    for name, row in build_pins.items():
        path = BUILD / name
        assert path.stat().st_size == row['bytes'] and sha(path) == row['sha256'], name
    assert read(BUILD / 'remote-publication.json')['commit'] == BUILDER_HEAD
    NEW.mkdir()
    for name in old_pins:
        destination = NEW / (WORKFLOW if name == 'pr158-completion-measure-r2.yml' else name)
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(OLD / name, destination)
    history = NEW / 'inherited-completion'
    history.mkdir()
    for name in ('source-pins.json', 'source-receipt.json', 'source-static-checks.json', 'remote-publication.json', 'PLAN.md'):
        shutil.copy2(OLD / name, history / name)
    provenance = NEW / 'builder-provenance'
    provenance.mkdir()
    for name in ('products.json', 'remote-publication.json', 'source-pins.json', 'source-receipt.json', 'ci-build.py'):
        shutil.copy2(BUILD / name, provenance / name)
    oracle = ROOT / 'recovery/worker-r3-oracle-root-review-r1.json'
    assert sha(oracle) == '8711a85208c0aac7c088b96763dfe19d54492f8b7a7b59e97854c087807ea9f5'
    shutil.copy2(oracle, provenance / oracle.name)
    builder_names = list(read(OLD / 'builder-sources.json'))
    assert len(builder_names) == 14
    for name in builder_names:
        shutil.copy2(BUILD / name, NEW / 'builder' / name)
    save(NEW / 'builder-sources.json', {name: sha(NEW / 'builder' / name) for name in builder_names})
    products = read(OLD / 'products.json')
    definitions = read(BUILD / 'products.json')['roles']
    updated = {}
    for role, old_role in [('parent', 'parent'), ('worker', 'completion')]:
        value = copy.deepcopy(products[old_role])
        value.update(archive_role=role,
                     artifact=f'pr158-o3-worker-affinity-d349-default-{role}-{RUN}',
                     builder_kind='single-normal-cargo-worker-affinity-d349-default-r1',
                     ci_wrapper_sha256=sha(BUILD / 'ci-build.py'), harness=BUILDER_HEAD,
                     run_id=RUN, source=definitions[role]['head'], tree=definitions[role]['tree'])
        updated[role] = value
    save(NEW / 'products.json', updated)
    pending = read(OLD / 'artifact-pins.pending.json')
    pending['schema'] = 'pr158-worker-default-artifact-pins-r1'
    pending['products']['worker'] = pending['products'].pop('completion')
    assert pending['complete'] is False and pending['source_pins_sha256'] is None
    assert all(value is None for row in pending['products'].values() for value in row.values())
    save(NEW / 'artifact-pins.pending.json', pending)

    replacements = {
        'artifact_import.py': [
            ('Exact default-CGU1 common/completion artifacts;', 'Exact default-CGU1 common/worker-affinity artifacts;'),
            ('pr158-completion-default-artifact-pins-r2', 'pr158-worker-default-artifact-pins-r1'),
            ('pr158-ci-completion-default-service-build-r1', 'pr158-ci-worker-affinity-default-service-build-r1'),
        ],
        'ci-measure.py': [
            ('exact default-CGU1 completion pair', 'exact default-CGU1 worker-affinity R3 pair'),
            ('pr158-completion-default-measure-execution-r2', 'pr158-worker-default-measure-execution-r1'),
            ('ccc32529 common parent / 4b02be63 pending-count plus first-Arc completion',
             'f602aeb3 common parent / 80aaf7fc lazy worker with runtime-affinity capture; R3 oracle correction'),
            ('completion measurement wrapper received signal ', 'worker measurement wrapper received signal '),
            ('pr158-completion-measure-r2.yml', WORKFLOW),
            ("'c0': 'completion'", "'c0': 'worker'"),
            ('pr158-completion-default-job-plan-r2', 'pr158-worker-default-job-plan-r1'),
            ('Exact fresh default-CGU1 full-service pair; no CGU128 or old-D completion inheritance',
             'Exact fresh default-CGU1 full-service Worker R3 pair; no Completion, CGU128 or old-D inheritance'),
        ],
        'lua/run.py': [('pr158-completion-default-lua-explicit-connection-runner-r2',
                        'pr158-worker-default-lua-explicit-connection-runner-r1')],
        'verify_lua.py': [('pr158-completion-default-lua-explicit-connection-runner-r2',
                           'pr158-worker-default-lua-explicit-connection-runner-r1')],
    }
    for name, changes in replacements.items():
        (NEW / name).write_text(replace_exact((OLD / name).read_text(), changes))
    plan = read(OLD / 'plan.json')
    plan['schema'] = 'pr158-worker-default-measure-plan-r1'
    plan['roles']['c0'] = 'worker'
    plan['source_scope'] = ('f602aeb3 common parent versus 80aaf7fc Worker R3 lazy-start/runtime-affinity candidate, '
                            'based on d349; exact default-CGU1 normal full-service closure only. Completion candidate is not included.')
    save(NEW / 'plan.json', plan)
    workflow = read(OLD / 'pr158-completion-measure-r2.yml')
    workflow['name'] = 'PR158 Worker R3 default-CGU1 six independent paired panels r1'
    workflow['on']['push']['branches'] = ['research/pr158-worker-default-measure-r1']
    workflow['concurrency']['group'] = 'pr158-worker-default-measure-r1'
    text = json.dumps(workflow, indent=2)
    text = replace_exact(text, [
        ('pr158_completion_ci_measure_r2', 'pr158_worker_ci_measure_r1'),
        ('pr158-o3-completion-d349-default-parent-48849615216', updated['parent']['artifact']),
        ('pr158-o3-completion-d349-default-completion-48849615216', updated['worker']['artifact']),
        ('48849615216', str(RUN)),
        ('Download exact default-CGU1 completion artifact', 'Download exact default-CGU1 Worker R3 artifact'),
        ('artifacts/completion', 'artifacts/worker'),
        ('pr158-completion-default-r2-', 'pr158-worker-default-r1-'),
    ])
    save(NEW / WORKFLOW, json.loads(text))
    measurement = read(OLD / 'measurement-sources.json')
    for family, names in measurement.items():
        for name in names:
            measurement[family][name] = sha(NEW / family / name)
    save(NEW / 'measurement-sources.json', measurement)
    save(NEW / 'derivation.json', {
        'schema': 'pr158-worker-measure-source-derivation-r1', 'source_only': True,
        'product_executions': 0, 'compilers_executed': 0,
        'old_kit': str(OLD), 'old_source_pins_sha256': sha(OLD / 'source-pins.json'),
        'old_source_receipt_sha256': sha(OLD / 'source-receipt.json'),
        'worker_builder': str(BUILD), 'worker_builder_public_head': BUILDER_HEAD,
        'worker_builder_source_pins_sha256': sha(BUILD / 'source-pins.json'),
        'exact_executable_replacements': replacements,
        'artifact_binding': 'Unbound. No artifact-pins.json is created. Actual archive/manifest/ZIP identities must be separately supplied and frozen.',
        'historical_files': 'Inherited Completion R1/R2 parser failures, budget diagnosis and proof files remain explicitly historical; none is a Worker actual measurement.',
    })
    print(NEW)


if __name__ == '__main__':
    main()
