"""Newly restored RESP3 request-shape panel; no candidate is executable yet."""
import importlib.util
import ast
import json
from pathlib import Path, PurePosixPath
import re
import sys

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('frozen_a8e_plans', HERE/'inherited-a8e/plans.py')
original = importlib.util.module_from_spec(spec)
spec.loader.exec_module(original)

BASE = '3207c15d75d926846fde6d3e368d4de81a4dca3d'
REFS = {'baseline': dict(original.REFS['baseline']),
        'spans': json.loads((HERE/'frozen-candidate.json').read_text())}
AA_FIRST, AB_FIRST, AA_BOUNDS, METRICS = original.AA_FIRST, original.AB_FIRST, original.AA_BOUNDS, original.METRICS
UnsupportedTopology, cpu_allocation = original.UnsupportedTopology, original.cpu_allocation
allocate_topology, parse_cpu_list, schedule = original.allocate_topology, original.parse_cpu_list, original.schedule
TIMED_MS, LOOP_BUDGET_MS, MAX_WAL_MIB = 3000, 12000, 512
MAX_MGET_WIDTH, MAX_DISTINCT_READ_KEYS = 512, 64
SHAPES = ('ordinary', 'attribute', 'streamed', 'chunked', 'combo')


def require_frozen():
    value = REFS['spans']
    hexadecimal = lambda text: isinstance(text, str) and re.fullmatch('[0-9a-f]{40}', text) is not None
    if value.get('status') != 'frozen' or not all(hexadecimal(value.get(key)) for key in ('commit', 'tree')):
        raise ValueError('candidate SHA/tree is UNFROZEN; restored preparation cannot execute')
    chain, paths = value.get('chain'), value.get('changed_paths')
    if not isinstance(chain, list) or not chain or not all(hexadecimal(item) for item in chain) or chain[-1] != value['commit'] or len(set(chain)) != len(chain):
        raise ValueError('freeze the exact complete candidate commit chain before execution')
    if not isinstance(paths, list) or not paths or len(set(paths)) != len(paths):
        raise ValueError('freeze the exact changed paths before execution')
    if any(not isinstance(path, str) or PurePosixPath(path).is_absolute() or '..' in PurePosixPath(path).parts for path in paths):
        raise ValueError('invalid frozen candidate path')
    if value['commit'] == BASE:
        raise ValueError('candidate cannot alias the baseline')
    return value


def require_execution_ready():
    value = require_frozen()
    parsed = ast.parse((HERE/'ci_study.py').read_text())
    clock = next(node.value.value for node in parsed.body if isinstance(node, ast.Assign)
                 and any(isinstance(target, ast.Name) and target.id == 'CLOCK_PREPARATION_OBSERVATION' for target in node.targets))
    if not isinstance(clock, str) or clock.startswith('UNFROZEN'):
        raise ValueError('actual root clock observation remains UNFROZEN; no product or TCP execution')
    return value


def cell(label, *, shape='ordinary', workload='get', surface='tcp', pipeline=1, protocol=3,
         mode='memory', mget_keys=1, purpose='RESP3 normalization study'):
    if shape not in SHAPES or (shape != 'ordinary' and protocol != 3):
        raise ValueError('extended benchmark requests require negotiated RESP3')
    result = dict(label=label, request_shape=shape, workload=workload, surface=surface,
                  pipeline=pipeline, resp_version=protocol, mode=mode, tracking_state='disabled',
                  value_bytes=32, keys=64, mget_keys=mget_keys, purpose=purpose,
                  wal_mib=4096 if mode == 'write' else 512)
    if workload == 'mget':
        result.update(reply_wire_bytes=original.array_wire_bytes(mget_keys, 32),
                      distinct_keys_per_command=min(mget_keys, 64),
                      ordered_positions_per_reply=mget_keys, repeated_key_geometry=mget_keys > 64,
                      response_scope='small fixed responses remain below the 32768-byte direct-array threshold')
    return result


def blueprint(study):
    if study != 'spans':
        raise ValueError('only the newly restored independent spans study is declared')
    cases = []
    for protocol in (2, 3):
        for pipeline in (1, 16):
            cases.append(cell(f'ordinary-get-resp{protocol}-p{pipeline}', protocol=protocol,
                              pipeline=pipeline, purpose='ordinary small scalar control'))
    for workload in ('set', 'mixed50'):
        cases.append(cell(f'ordinary-{workload}-resp3-p16', workload=workload, pipeline=16,
                          purpose='ordinary changing Memory write/mixed control'))
    for shape in ('attribute', 'streamed', 'chunked'):
        for pipeline in (1, 16):
            cases.append(cell(f'{shape}-get-p{pipeline}', shape=shape, pipeline=pipeline))
    for shape in ('attribute', 'streamed', 'chunked'):
        cases.append(cell(f'{shape}-mget-n64-p1', shape=shape, workload='mget', mget_keys=64))
    cases.append(cell('combo-mget-n512-p1', shape='combo', workload='mget', mget_keys=512,
                      purpose='wide ordered repeated-key request; 64 distinct keys'))
    cases.append(cell('tcp4-attribute-get-p1', shape='attribute', surface='tcp4'))
    cases.append(cell('tcp4-combo-mget-n64-p16', shape='combo', workload='mget', mget_keys=64,
                      surface='tcp4', pipeline=16))
    for protocol in (2, 3):
        cases.append(cell(f'ordinary-mget-n64-resp{protocol}-p16', workload='mget', mget_keys=64,
                          protocol=protocol, pipeline=16, purpose='ordinary wide-request control'))
    for mode in ('write', 'sync'):
        for shape in ('ordinary', 'combo'):
            cases.append(cell(f'{mode}-{shape}-set', shape=shape, workload='set', mode=mode,
                              pipeline=16 if mode == 'write' else 1,
                              purpose='actual changing durable writes, ACK/final state/SIGKILL/reopen'))
    # Predeclared before any performance execution: argc exactly matches the
    # parent span Vec capacity boundary; all original 24 cases remain above.
    cases.append(cell('attribute-mget-n63-p1', shape='attribute', workload='mget', mget_keys=63,
                      purpose='argc 64 exact-capacity control paired with existing attribute n64'))
    cases.append(cell('combo-mget-n511-p1', shape='combo', workload='mget', mget_keys=511,
                      purpose='argc 512 exact-capacity control paired with existing combo n512'))
    assert len(cases) == len({case['label'] for case in cases}) == 26
    for case in cases:
        assert case['keys'] == 64 and case['keys'] % case['pipeline'] == 0
        assert case['surface'] in ('tcp', 'tcp4')
        assert case['request_shape'] == 'ordinary' or case['resp_version'] == 3
        if case['workload'] == 'mget':
            assert 0 < case['mget_keys'] <= MAX_MGET_WIDTH
            assert case['reply_wire_bytes'] < 32768 and case['distinct_keys_per_command'] <= MAX_DISTINCT_READ_KEYS
    # Newly restored preparation: finite smokes; never admitted to AA/AB estimates.
    selected = {case['label']: case for case in cases}
    smokes = [selected[label] for label in ('attribute-get-p1', 'combo-mget-n512-p1', 'sync-combo-set')]
    return cases, smokes
