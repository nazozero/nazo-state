"""One complete parent/candidate module oracle bound to this run's O3 core.

No module rewriting, stubs, extracted encoder, or allocator experiment. The
module binary is a finite correctness gate, not either service or a TCP sample.
"""
import hashlib
import json
from pathlib import Path
import re
import shutil

COMMON = ('limits.rs', 'resp.rs', 'resp/inline.rs', 'resp/quoted.rs')
PARENT_CODEC_SHA = '42e7970e1568c9269cca8ad8c8af92840d7da2494f70a996798fe6df5a7bf722'
FLAGS = ('--edition=2024', '-C', 'opt-level=3', '-C', 'lto=off', '-C', 'debuginfo=0', '-C', 'codegen-units=128')


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def check(ok, message):
    if not ok:
        raise ValueError('same-profile complete-module oracle: ' + message)


def record(path):
    path = Path(path).resolve()
    return dict(path=str(path), sha256=sha(path), bytes=path.stat().st_size)


def snapshots(root):
    return {str(path.relative_to(root)): record(path) for path in sorted(root.rglob('*.rs'))}


def capture_parent(study, source):
    destination = study.output/'cross-reference'
    destination.mkdir(exist_ok=False)
    source = Path(source)/'crates/nazo-state-server/src'
    for name in (*COMMON, 'resp_codec.rs'):
        target = destination/name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source/name, target)
        check(sha(target) == sha(source/name), 'parent complete module copy changed ' + name)
        target.chmod(0o444)
    check(sha(destination/'resp_codec.rs') == PARENT_CODEC_SHA, 'complete 3207 reference codec differs')
    report = dict(complete=True, ref=study.report['builds']['baseline'],
                  source_path=str(source), files=snapshots(destination),
                  scope='captured before checkout leaves exact 3207 baseline')
    study_save(study.output/'cross-reference.json', report)
    return destination


def study_save(path, value):
    Path(path).write_text(json.dumps(value, indent=2)+'\n')


def run(study, manifest_receipt, candidate):
    manifest_path = Path(manifest_receipt['path'])
    check(sha(manifest_path) == manifest_receipt['sha256'], 'candidate manifest changed')
    manifest = json.loads(manifest_path.read_text())
    compiler_proof = manifest_path.parent/'actual-compiler.json'
    actual = json.loads(compiler_proof.read_text())
    check(actual['complete'], 'actual three-artifact compiler verification missing')
    check(actual['manifest_sha256'] == sha(manifest_path)
          and Path(actual['expected_rustc']).resolve() == Path(study.rustc).resolve(),
          'actual compiler proof is not bound to this exact manifest/compiler')
    check(manifest['head'] == candidate['commit'] and manifest['head_tree'] == candidate['tree'],
          'core manifest is not the selected exact candidate')
    reference = study.output/'cross-reference'
    parent_receipt = json.loads((study.output/'cross-reference.json').read_text())
    check(snapshots(reference) == parent_receipt['files'], 'parent snapshot changed before cross gate')
    source = Path(manifest['repo'])/'crates/nazo-state-server/src'
    target = study.output/'cross-profile'
    target.mkdir(exist_ok=False)
    modules = target/'sources'
    modules.mkdir()
    for name in COMMON:
        check(sha(source/name) == sha(reference/name), 'undeclared common module change ' + name)
        destination = modules/name
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source/name, destination)
    shutil.copyfile(source/'resp_codec.rs', modules/'resp_codec.rs')
    shutil.copyfile(reference/'resp_codec.rs', modules/'reference_codec.rs')
    check(sha(modules/'resp_codec.rs') == candidate['codec_sha256'], 'complete selected codec mismatch')
    check(sha(modules/'reference_codec.rs') == PARENT_CODEC_SHA, 'complete parent codec mismatch')
    for name in ('harness.rs', 'cross_source_tests.rs'):
        shutil.copyfile(study.harness/'cross-oracle'/name, modules/name)
    for path in modules.rglob('*.rs'):
        path.chmod(0o444)
    before = snapshots(modules)
    dependencies = {name: record(Path(manifest['dependency_directory'])/name)
                    for name in manifest['frozen_dependencies']}
    for name, item in dependencies.items():
        check(item['sha256'] == manifest['frozen_dependencies'][name], 'core dependency changed ' + name)
    core = manifest['core_rlib']
    check(sha(core['path']) == core['sha256'], 'same-run frozen core rlib changed')
    expected = json.loads((study.harness/'cross-oracle/expected-tests.json').read_text())
    check(len(expected) == len(set(expected)) == 26, 'oracle declared test set changed')
    binary = study.output/'test-binaries/cross-tests'
    binary.parent.mkdir(exist_ok=True)
    argv = [study.rustc, *FLAGS, '--crate-name', 'resp_module_review', '--test',
            '--extern', 'nazo_state='+core['path'], '-L', 'dependency='+manifest['dependency_directory'],
            modules/'harness.rs', '-o', binary]
    report = dict(schema='session-c-complete-module-o3-v1', complete=False,
                  scope='one combined module binary, complete parent plus selected candidate, 26 exact tests once',
                  source_before=before, parent_snapshot=record(study.output/'cross-reference.json'),
                  selected_product=candidate, core_build_manifest=record(manifest_path),
                  actual_product_compiler=record(compiler_proof), core_rlib=core,
                  dependencies_before=dependencies, compiler=record(study.rustc),
                  flags=list(FLAGS), compile_argv=[str(item) for item in argv], tests=[])
    study_save(target/'report.json', report)
    compile_log, _ = study.commands.run('cross-module-build', argv, modules, 240,
                                       env=study.env, recorded_env=study.overrides)
    report['compile_command'] = record(compile_log/'result.json')
    listing, _ = study.commands.text('cross-module-list', [binary, '--list'], modules)
    names = sorted(line[:-6] for line in listing.splitlines() if line.endswith(': test'))
    check(names == expected, 'actual test list differs from exact 26 declared tests')
    report['test_list'] = names
    report['test_elf'] = record(binary)
    study_save(target/'report.json', report)
    for index, name in enumerate(expected):
        log, _ = study.commands.run(f'cross-module-test-{index:02d}',
            [binary, '--exact', name, '--nocapture', '--test-threads=1'], modules, 90)
        text = (log/'stdout').read_text()
        check(re.search(r'test result: ok\. 1 passed; 0 failed; 0 ignored;', text) is not None,
              'named module test did not execute once: ' + name)
        report['tests'].append(dict(name=name, command=record(log/'result.json'),
                                    stdout=record(log/'stdout'), stderr=record(log/'stderr')))
        study_save(target/'report.json', report)
    after = snapshots(modules)
    check(after == before and snapshots(reference) == parent_receipt['files'], 'module source changed during tests')
    after_dependencies = {name: record(item['path']) for name, item in dependencies.items()}
    check(after_dependencies == dependencies, 'same-run dependency bytes changed during module tests')
    check(sha(study.rustc) == report['compiler']['sha256'], 'actual compiler changed')
    check(record(binary) == report['test_elf'], 'combined test ELF changed during the exact test list')
    report.update(complete=True, source_after=after, dependencies_after=after_dependencies,
                  test_count=len(report['tests']), allocation_experiment_executed=False,
                  elf_body_archived=False, elf_scope='auxiliary correctness binary; primary three ELFs archived separately')
    study_save(target/'report.json', report)
    return target/'report.json'
