#!/usr/bin/env python3
"""Audit all 108 full-window smoke cells without issuing a performance verdict."""
import argparse
import json
from pathlib import Path
import sys

from lua_demand_analyze import audit_smoke, load_protocol


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('protocol', 'input', 'output'):
        parser.add_argument('--' + name, type=Path, required=True)
    args = parser.parse_args()
    if args.output.exists():
        raise ValueError('existing smoke evidence cannot be overwritten')
    try:
        result = audit_smoke(args.input.resolve(), load_protocol(args.protocol))
        if result.get('valid') is not True:
            raise ValueError('smoke audit did not return valid evidence')
    except BaseException as error:
        result = {'valid': False, 'comparison': 'SMOKE', 'scope': 'contract-only-no-adoption',
                  'no_adoption': True, 'error': repr(error)}
    args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
    print(json.dumps({key: result.get(key) for key in
                     ('valid', 'comparison', 'scope', 'cells', 'no_adoption', 'error')}),
          file=sys.stdout if result['valid'] else sys.stderr, flush=True)
    return 0 if result['valid'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
