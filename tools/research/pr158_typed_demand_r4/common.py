"""Frozen D12 inventory; the old D protocol remains an unchanged method source."""
import hashlib
import importlib.util
import json
from pathlib import Path
import sys
from types import SimpleNamespace

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
STOCK = HERE.parent/'pr158_typed_lifecycle'
RESUME = HERE.parent/'pr158_typed_lifecycle_resume'
_saved_path = sys.path[:]
try:
    sys.path.insert(0, str(STOCK))
    import study as stock
    sys.path.insert(0, str(HERE/'original'))
    import lua_demand_analyze as original
    import lua_demand_panel as original_panel
finally:
    sys.path[:] = _saved_path
if (Path(stock.__file__).resolve() != STOCK/'study.py'
        or Path(original.__file__).resolve() != HERE/'original/lua_demand_analyze.py'
        or Path(original_panel.__file__).resolve() != HERE/'original/lua_demand_panel.py'):
    raise RuntimeError('D12 imported a different frozen method/source helper')


def load_resume():
    """Bind the immutable sibling modules without replacing D12's common."""
    aliases = ('common', 'origin', 'verify')
    saved = {name:sys.modules.get(name) for name in aliases}
    saved_path, loaded = sys.path[:], {}
    try:
        sys.path.insert(0, str(RESUME))
        for name in aliases:
            private = '_pr158_d12_resume_'+name
            spec = importlib.util.spec_from_file_location(private, RESUME/(name+'.py'))
            module = importlib.util.module_from_spec(spec)
            sys.modules[private] = sys.modules[name] = module
            spec.loader.exec_module(module)
            loaded[name] = module
    finally:
        sys.path[:] = saved_path
        for name,module in saved.items():
            if module is None:
                sys.modules.pop(name, None)
            else:
                sys.modules[name] = module
    return SimpleNamespace(**loaded)


_resume = load_resume()
resume_common, resume_origin, resume_verify = _resume.common, _resume.origin, _resume.verify

read, save, require = stock.read, stock.save, stock.require
digest = stock.framework.digest
PANEL_SCHEMA = 'pr158-typed-demand-r4-panel-v1'
CONFIG_SCHEMA = 'pr158-typed-demand-r4-subset-v1'
PRODUCER = dict(sha='14271866608cc73d005b53294612c73168ba595d',
                tree='4f626b243c9c3150b03fb1d11a6686d290907c44', run_id=48990330050)
RESUME_INPUTS_SHA256 = '106f02edd2ce675ffecb19ad530ae6ef32ad538f87fec92d089e229be52e1ebb'
RESUME_REVIEW_SHA256 = 'e2bdf37cf5e72537e54ad6ebdc9dd47559b2dc9633cd4e58ec540a59df059592'
CASE_KEYS = (
    ('steady','embedded','memory','demand_hot_get_unused'),
    ('steady','embedded','memory','demand_hot_get_active'),
    ('steady','embedded','memory','demand_hot_eval'),
    ('steady','embedded','write','demand_hot_get_unused'),
    ('steady','embedded','write','demand_hot_eval'),
    ('steady','tcp','memory','demand_hot_get_unused'),
    ('steady','tcp','memory','demand_hot_get_active'),
    ('steady','tcp','memory','demand_hot_eval'),
    ('cold','embedded','memory','demand_cold_eval'),
    ('cold','tcp','memory','demand_cold_eval'),
    ('activation','tcp','memory','demand_pulse_eval'),
    ('activation','tcp','sync','demand_pulse_eval'),
)


def inputs():
    files = sorted(path for path in HERE.rglob('*') if path.is_file())
    require(not any(path.is_symlink() or '__pycache__' in path.parts for path in files), 'unexpected D12 helper input')
    return {str(path.relative_to(HERE)): dict(bytes=path.stat().st_size, sha256=digest(path)) for path in files}


def config(*, execution=False):
    value = read(HERE/'frozen-study.json')
    require(value['schema'] == CONFIG_SCHEMA and value['sources'] == stock.SOURCES
            and value['mixed_producer'] == PRODUCER, 'D12 source/producer identity changed')
    require(tuple(tuple(case[key] for key in original.CASE_FIELDS) for case in value['cases']) == CASE_KEYS,
            'D12 inventory changed')
    require((value['logical_cases'], value['blocks'], value['cells_per_phase'], value['separate_smoke_cells'],
             value['total_aa_ab_cells']) == (12,6,288,24,576), 'D12 count contract changed')
    require(value['global_budget_seconds'] == 16200 and value['cell_timeout_seconds'] == 180
            and value['minimum_free_bytes'] == 8*1024**3 and value['performance_accepted'] is False,
            'original D budget or adoption boundary changed')
    for name, pin in read(HERE/'provenance.json')['original_files'].items():
        path = HERE/name
        require(path.stat().st_size == pin['bytes'] and digest(path) == pin['sha256'], 'original D source changed: '+name)
    if execution:
        require(value['execution_enabled'] is True, 'D12 has not passed execution qualification')
    return value


def protocol():
    # This validates the ORIGINAL 54-case protocol and its original canonical
    # hash. Its old product/gate identities are historical, never current proof.
    return original.load_protocol(HERE/'original/demand_protocol.json')


def inventory(p):
    keys = set(CASE_KEYS)
    rows = [case for case in original.cases(p) if tuple(case[key] for key in original.CASE_FIELDS) in keys]
    require(len(rows) == 12 and len(keys) == 12, 'D12 subset is not present in the original inventory')
    return rows


def schedule(p, comparison):
    require(comparison in ('SMOKE','AA','AB'), 'unknown D12 phase')
    keys = {tuple(case[key] for key in original.CASE_FIELDS) for case in inventory(p)}
    source = original.smoke_plan(p) if comparison == 'SMOKE' else original.plan(p, comparison)
    rows = [row for row in source if tuple(row[key] for key in original.CASE_FIELDS) in keys]
    require(len(rows) == (24 if comparison == 'SMOKE' else 288), 'D12 filtered plan count differs')
    # Do not renumber cell/case/pair/order: first-role parity belongs to the
    # original full plan, including cases omitted from this subset.
    return rows


def canonical(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(',',':')).encode()).hexdigest()


def panel_name(comparison):
    return 'demand-'+comparison.lower()


def command_base(comparison):
    sequence = {'SMOKE':1, 'AA':2, 'AB':3}[comparison]
    return f'{sequence:03}-'+panel_name(comparison)+'-panel'


def panel_command(plan_path, plan_sha, comparison, controller_root, python_executable=None):
    return [python_executable or sys.executable, '-B', str(Path(controller_root)/'panel.py'), '--plan', str(plan_path),
            '--plan-sha256', plan_sha, '--comparison', comparison]
