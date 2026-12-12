"""Separate mixed-producer resume envelope; frozen R2 inputs stay unchanged."""
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
STOCK = HERE.parent/'pr158_typed_lifecycle'
ROOT = HERE.parents[2]
_saved_path = sys.path[:]
try:
    sys.path.insert(0, str(STOCK))
    import study as stock
finally:
    sys.path[:] = _saved_path
if Path(stock.__file__).resolve() != STOCK/'study.py':
    raise RuntimeError('resume imported a different stock study module')

read, save, require = stock.read, stock.save, stock.require
digest = stock.framework.digest
SCHEMA = 'pr158-typed-lifecycle-mixed-producer-v1'


def inputs():
    paths = sorted(path for path in HERE.rglob('*') if path.is_file() and path.name != 'REVIEW.json')
    require(not any(path.is_symlink() or '__pycache__' in path.parts for path in paths), 'unexpected resume helper input')
    result = {str(path.relative_to(HERE)):dict(bytes=path.stat().st_size,sha256=digest(path)) for path in paths}
    workflow = ROOT/'.github/workflows/pr158-typed-lifecycle-link-resume.yml'
    if workflow.is_file():
        result['@workflow'] = dict(bytes=workflow.stat().st_size,sha256=digest(workflow))
    return result


def config(*, execution=False):
    value = read(HERE/'frozen-resume.json')
    require(value['schema'] == 'pr158-typed-lifecycle-link-resume-v1' and value['sources'] == stock.SOURCES,
            'resume source identity changed')
    require(value['baseline_rebuild_allowed'] is False and value['performance_accepted'] is False,
            'baseline rebuild or adoption is forbidden')
    require((value['ordinary_cases'],value['pairs_per_phase'],value['maximum_windows']) == (15,4,240)
            and value['measurement_budget_seconds'] == 3600 and value['build_budget_seconds'] == 18000
            and value['build_jobs'] == 2, 'frozen ordinary/profile budget changed')
    if execution:
        require(value['execution_enabled'] is True, 'resume has not passed execution qualification')
    return value


def file_at(root, relative, pin=None):
    root, relative = Path(root).resolve(), Path(relative)
    require(not relative.is_absolute() and '..' not in relative.parts, 'input reference escaped its namespace')
    path = root/relative
    require(path.is_file() and path.resolve() == path, 'input reference is missing or aliased: '+str(relative))
    if pin:
        require(path.stat().st_size == pin['bytes'] and digest(path) == pin['sha256'], 'input bytes differ: '+str(relative))
    return path


def ref(scope, root, path):
    path, root = Path(path).resolve(), Path(root).resolve()
    require(path.is_relative_to(root) and path.is_file(), 'record escaped its input namespace')
    return dict(scope=scope,path=str(path.relative_to(root)),bytes=path.stat().st_size,sha256=digest(path))


def resolve(roots, record):
    require(record['scope'] in ('origin','new'), 'unknown producer namespace')
    return file_at(roots[record['scope']], record['path'], record)


def service_version(metadata, manifest):
    services = [item for item in manifest['artifacts'] if item['target']['name'] == 'nazo_state_server'
                and item['target']['kind'] == ['lib']]
    require(len(services) == 1, 'one actual service library artifact required for package version')
    packages = [item for item in metadata['packages'] if item['id'] == services[0]['package_id']]
    require(len(packages) == 1 and packages[0]['name'] == 'nazo-state-server'
            and packages[0]['id'] in metadata['workspace_members'], 'package version does not identify the compiled service')
    package = packages[0]
    require(isinstance(package['version'],str) and package['version'], 'service package version is empty')
    return {key:package[key] for key in ('id','name','version','manifest_path')}


def approve(review):
    value = config(execution=True)
    require(review['schema'] == 'pr158-typed-lifecycle-resume-review-v1'
            and review['decision'] == 'PASS_FOR_MACHINE_QUALIFIED_FIRST_SCREEN'
            and review['reviewed_by'].strip() and review['reviewed_at'].strip()
            and review['mixed_producer_and_toolchain_limits_reviewed'] is True
            and review['conditional_same_job_first_screen_reviewed'] is True, 'resume root review is pending')
    require(review['controller_inputs'] == inputs() and review['stock_inputs'] == stock.input_identities(),
            'resume review binds different helper bytes')
    for role,pin in value['sources'].items():
        gate = review['source_correctness'][role]
        require(all(gate[key] == pin[key] for key in ('sha','tree')) and gate['passed'] is True and gate['evidence'].strip(),
                role+': source correctness evidence is missing')
    return value
