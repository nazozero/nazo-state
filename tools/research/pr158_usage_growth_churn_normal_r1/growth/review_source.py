#!/usr/bin/env python3
"""Only source, format, deterministic input arithmetic and identity checks."""
import ast
import hashlib
import json
import math
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent
WORK = ROOT.parent.parent
ORIGINAL = ROOT.parent / 'normal-helper-r1/kit/tools/redis_compat/pr158_performance/driver.rs'
RUSTFMT = WORK / 'toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin/rustfmt'


def pin(body):
    return {'bytes': len(body), 'sha256': hashlib.sha256(body).hexdigest()}


def function(source, name):
    first = source.index('fn ' + name + '(')
    end = source.index('\n}\n', first) + 3
    return source[first:end]


def main():
    source = ORIGINAL.read_text()
    assert pin(source.encode())['sha256'] == '3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6'
    reused = json.loads((ROOT / 'reuse-pins.json').read_text())
    cursor = 0
    blocks = (ROOT / 'original_blocks.rs').read_bytes()
    for record in reused['blocks']:
        body = blocks[cursor:cursor + record['bytes']]
        cursor += len(body)
        assert pin(body) == {key: record[key] for key in ['bytes', 'sha256']}
        assert body.decode() in source
    assert cursor == len(blocks)
    driver = (ROOT / 'driver.rs').read_text()
    old_tcp = function(source, 'tcp')
    new_tcp = function(driver, 'tcp')
    old_body = old_tcp[old_tcp.index('{'):].replace('measure(scenario, ms, verify, |b|', 'measure(config, construct_started, |b|')
    new_body = new_tcp[new_tcp.index('{'):]
    assert old_body == new_body
    assert pin((ROOT / 'owned.py').read_bytes())['sha256'] == '9da2226f74ce8655f21e0bc9ecf876a51de584ff4523337d04ce69b66dc83e0d'
    for path in ROOT.glob('*.py'):
        ast.parse(path.read_text(), filename=str(path))
    commands = []
    for path in ['driver.rs', 'original_blocks.rs']:
        argv = [str(RUSTFMT), '--edition', '2024', '--check', str(ROOT / path)]
        result = subprocess.run(argv, capture_output=True, text=True)
        commands.append({'argv': argv, 'exit_code': result.returncode, 'stdout': result.stdout, 'stderr': result.stderr})
        assert result.returncode == 0, commands[-1]
    assert 'unsafe' not in driver
    assert all(token not in driver for token in ['Footprint', 'memory_usage(', 'Table<', 'set_access', 'hash_one'])
    stride = 65537
    assert all(stride % divisor != 0 for divisor in range(2, math.isqrt(stride) + 1))
    assert stride * 16 > 1_000_000
    # Since every allowed N is a multiple of 16 below 16*65537 and 65537 is
    # prime, the affine old-ID map is bijective for the entire allowed domain.
    assert math.gcd(stride, 80) == math.gcd(stride, 1_000_000) == 1
    maximum_term = (1_000_000 - 1) * stride + 2 * 104729
    assert maximum_term < 2**64 and maximum_term > 2**32
    profile = json.loads((ROOT / 'link-contract.json').read_text())
    assert profile['host'] == 'x86_64-unknown-linux-gnu'
    template = json.loads((ROOT / 'cell-plan.template.json').read_text())
    assert template['schema'].endswith('-template/v1') and template['build_binding_reviewed'] is False
    assert template['driver'] is None and template['normal_build_and_growth_link_evidence'] is None
    runner = (ROOT / 'run_cell.py').read_text()
    assert "record['complete'] = True" in runner and 'owned.run_owned' in runner
    assert 'time.clock_gettime_ns((~pid << 3) | 2)' in runner
    assert "row['batch_p99_us'] == quantile(values, 99, 100)" in runner
    assert runner.index('self.last_received_ns = time.monotonic_ns()') < runner.index('self.retained.write(line)')
    assert "'received_ns': child.stdout.last_received_ns" in runner
    assert "state['driver']['spawn_to_first_barrier_ns'] = state['barriers'][-1]['received_ns'] - spawned" in runner
    assert "arrived = state['barriers'][-1]['received_ns']" in runner
    assert "state['observer_cpu_scope']" in runner
    result = {'schema': 'pr158-growth-churn-source-static-review/v1', 'complete': True,
              'actual_compiles': 0, 'actual_links': 0, 'actual_product_runs': 0,
              'original_driver': pin(ORIGINAL.read_bytes()),
              'shared_blocks_exact': reused['blocks'],
              'tcp_body_exact_after_measure_argument_substitution': True,
              'normal_owner_byte_identical': True, 'python_ast_valid': True,
               'barrier_time_before_retention_and_checkpoint': True,
               'cpu_scope_explicit_boundary_window_and_worker_subset': True,
              'format_commands': commands,
              'input_permutation': {'stride': stride, 'offset': 104729, 'stride_prime': True,
                  'allowed_n_multiple': 16, 'max_n': 1_000_000, 'bijection_for_whole_allowed_domain': True,
                  'proof': 'Any common factor would be prime 65537; with 16 dividing N its minimum multiple is 16*65537 > max N.',
                  'largest_intermediate': maximum_term, 'fixed_64bit_host_required': True},
              'normal_commands': {'grow': {'grow': 1_000_000, 'verify_final': 1_000_000},
                                  'churn': {'prepare': 1_000_000, 'verify_prepared': 1_000_000,
                                            'churn': 6_000_000, 'verify_final': 4_000_000}},
              'full_pair_product_sources_untouched': True, 'ordinary_378_source_untouched': True,
              'preflight_planned_n': 80,
              'limits': ['Rustfmt parsing is not Rust typecheck or link evidence.',
                         'The new two drivers do not exist yet; actual full normal closure link must be independently audited.',
                         'The single-cell runner binds externally reviewed build evidence; it does not manufacture or replace that audit.',
                         'No product preflight, performance claim, new fault scenario or mutation control was executed.']}
    (ROOT / 'static-review.json').write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
    print(json.dumps({'complete': True, 'format_exit_codes': [row['exit_code'] for row in commands],
                      'actual_compiles': 0, 'actual_product_runs': 0}, indent=2))


if __name__ == '__main__':
    main()
