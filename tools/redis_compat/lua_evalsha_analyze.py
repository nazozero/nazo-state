#!/usr/bin/env python3
"""Inherited histogram/CPU analysis plus exact semantic cache-hit source proof."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys

from lua_evalsha_gate import load_protocol, require


def validate_sources(panel, protocol):
    panel = Path(panel)
    meta = json.loads((panel / 'metadata.json').read_text())
    args = meta['arguments']
    for name, expected in [('paths', ','.join(protocol['paths'])), ('modes', 'memory'),
                           ('workloads', ','.join(protocol['workloads'])), ('catalog_state', 'as-is'),
                           ('blocks', 6), ('seconds', 1.5), ('min_samples', 1000), ('warmup_samples', 32), ('seed', 15804)]:
        require(args[name] == expected, 'frozen runner argument differs: ' + name)
    for role in ('parent', 'peer'):
        expected = protocol['parent_commit'] if role == 'parent' or meta['aa'] else protocol['candidate_commit']
        identity = meta[role + '_identity']
        require(identity['commit'] == expected, 'frozen role commit differs')
        for kind in ('driver', 'server'):
            require(meta['roles'][role][kind + '_sha256'] == identity['executables'][kind]['sha256'], 'frozen ELF identity differs')
    rows = [json.loads(line) for line in (panel / 'runs.jsonl').read_text().splitlines()]
    require(len(rows) == protocol['expected_aa_cells'], 'incomplete source-proof panel')
    counts = {}
    for row in rows:
        result = row['result']; name = row['workload']
        require(result['seconds'] >= protocol['seconds_per_cell'], 'actual complete-command window shorter than declared')
        if name in protocol['sources']:
            require(result.get('evalsha_identity') == protocol['sources'][name], 'source bytes/hash/semantics or cache-hit contract differs')
            expected = str(1 + 32 + result['samples']) if name == 'evalsha_write_128' else '0'
            require(result['final_value'] == expected and result['final_value_bytes'] == len(expected)
                and result['final_value_sha1'] == hashlib.sha1(expected.encode()).hexdigest(), 'acknowledged native terminal value differs')
            require(result['internal_incr_per_command'] == int(name == 'evalsha_write_128'), 'native update count differs')
            counts[name] = counts.get(name, 0) + 1
        else:
            require(result.get('evalsha_identity') is None, 'control unexpectedly declares source-hit work')
    require(counts == {name: 24 for name in protocol['sources']}, 'source workload inventory differs')
    return {'valid': True, 'source_cells': sum(counts.values()), 'counts': counts,
        'source_bytes': {name: item['source_bytes'] for name, item in protocol['sources'].items()}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('panels', type=Path, nargs='+'); parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args(); args.output.mkdir(parents=True, exist_ok=False)
    inherited = args.output / 'inherited'
    command = [sys.executable, str(Path(__file__).with_name('lua_research_analyze.py')),
        *map(str, args.panels), '--output', str(inherited)]
    result = subprocess.run(command, capture_output=True, text=True)
    (args.output / 'inherited.stdout').write_text(result.stdout); (args.output / 'inherited.stderr').write_text(result.stderr)
    summary = json.loads((inherited / 'summary.json').read_text()) if (inherited / 'summary.json').is_file() else {'valid': False}
    try:
        require(result.returncode == 0 and summary.get('valid') is True, 'inherited histogram/CPU/plan evidence invalid')
        protocol = load_protocol(Path(__file__).with_name('evalsha_protocol.json'))
        summary['evalsha_source_verification'] = [validate_sources(panel, protocol) for panel in args.panels]
    except Exception as error:
        summary.update(valid=False, evalsha_source_error=repr(error))
    summary['evalsha_analyzer_sha256'] = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
    (args.output / 'summary.json').write_text(json.dumps(summary, indent=2, allow_nan=False) + '\n')
    print(json.dumps({'valid': summary['valid'], 'output': str(args.output)}))
    return 0 if summary['valid'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
