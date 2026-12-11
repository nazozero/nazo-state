"""Exact experimental variable; additional feature drift is an error."""
BASE = 'b266f875110e982443b9a03512973e52739253b2'
SCHEMA = 'pr158-session-f-modularity-build-v1'
EMPTY_SHA256 = 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855'
LOCAL = ['probabilistic', 'timeseries', 'vector']
CORE_LOCAL = ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'search', 'timeseries', 'vector']
SERVICE = {'full': sorted(['cluster', 'default', 'replication', 'sentinel', *LOCAL]), 'reduced': LOCAL}
CORE = {'full': sorted([*CORE_LOCAL, 'replication']), 'reduced': CORE_LOCAL}
PROFILE_ENV = {'CARGO_PROFILE_RELEASE_OPT_LEVEL':'3', 'CARGO_PROFILE_RELEASE_LTO':'off',
               'CARGO_PROFILE_RELEASE_DEBUG':'0', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS':'128'}
WIRE_CODEGEN = {'opt-level':'3', 'lto':'off', 'debuginfo':'0', 'codegen-units':'128'}
WIRE_SCHEMA = 'pr158-std-wire-v1'
HELPER_SHA256 = {
 'tools/redis_compat/pr158_performance/driver.rs':'3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6',
 'tools/redis_compat/pr158_performance/run.py':'47353f98fddb3335b6b968111ab6a198772384f19a33133f3782be4b2b3a8820',
 'tools/redis_compat/topology.py':'09b26c5ad5a3530925a7ed14a83294bd04a554cc31e9273c341164f427a22a11',
 'tools/redis_compat/wire.py':'b8734218f9935f72aa74e4d88b181bea90fcbf1f14b5433b8dbd8da4339cb622'}
def cargo_arguments(arm):
    if arm not in SERVICE:
        raise ValueError('only full/reduced feature arms are valid')
    args=['build','--offline','--locked','--release','--message-format=json-render-diagnostics',
          '-p','nazo-state-server','--bin','nazo-state-server']
    if arm=='reduced':
        args += ['--no-default-features','--features','vector,timeseries,probabilistic']
    return args
