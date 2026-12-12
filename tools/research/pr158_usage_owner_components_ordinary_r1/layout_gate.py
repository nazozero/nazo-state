#!/usr/bin/env python3
"""Prospective layout comparison for two real ordinary-test stdout files.

This checks layout records only. The existing owned ordinary gate must still
verify each exact libtest name/count/exit, source/compiler contract and owner
quiescence before accepting either process or proceeding to the other tests.
No build or product process is started by this file.
"""
import argparse
import json
from pathlib import Path
import re
import sys


def parse_actual(text, policy):
    records = {}
    for prefix, fields in [
        ('COMPONENT_LAYOUT', policy['component_fields']),
        ('PUBLICATION_LAYOUT', policy['publication_fields']),
        ('SHARED_OWNER_LAYOUT', policy['shared_owner_fields']),
    ]:
        rows = re.findall(r'^' + re.escape(prefix) + r' (\{[^\n]+\})$', text, re.M)
        if len(rows) != 1:
            raise ValueError((prefix, 'expected one actual record', len(rows)))
        record = json.loads(rows[0])
        if set(record) != set(fields):
            raise ValueError((prefix, 'unexpected field set', sorted(record)))
        if not all(type(v) is int and v > 0 for v in record.values()):
            raise ValueError((prefix, 'expected positive absolute integer layouts', record))
        records[prefix] = record
    return records


def compare_actual(common_text, candidate_text, config, policy):
    actual = {role: parse_actual(text, policy) for role, text in [
        ('common', common_text), ('candidate', candidate_text)]}
    growth = {}
    for record in actual['common']:
        for field, before in actual['common'][record].items():
            after = actual['candidate'][record][field]
            if after > before:
                growth[record + '.' + field] = {'common': before, 'candidate': after}
    expected_component = policy['component_expected'][config]
    expected_publication = policy['publication_expected']
    component_match = all(actual[role]['COMPONENT_LAYOUT'] == expected_component[role]
                          for role in ['common', 'candidate'])
    publication_match = all(actual[role]['PUBLICATION_LAYOUT'] == expected_publication[role]
                            for role in ['common', 'candidate'])
    shared_match = actual['common']['SHARED_OWNER_LAYOUT'] == actual['candidate']['SHARED_OWNER_LAYOUT']
    return {
        'schema': 'pr158-owner-components-actual-layout-comparison/v1',
        'config': config, 'actual': actual, 'growth': growth, 'no_growth': not growth,
        'expected_component': expected_component,
        'expected_publication': expected_publication,
        'component_matches_fixed_expectation': component_match,
        'publication_matches_fixed_expectation': publication_match,
        'shared_owner_layouts_equal': shared_match,
        'layout_passed': not growth and component_match and publication_match and shared_match,
        'scope': 'Layout comparison only; not evidence of accepted source/compiler/tests/owner lifecycle.',
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--common-stdout', type=Path, required=True)
    parser.add_argument('--candidate-stdout', type=Path, required=True)
    parser.add_argument('--config', choices=['full_core', 'minus_search_watch'], required=True)
    parser.add_argument('--policy', type=Path, default=Path(__file__).with_name('layout-policy.json'))
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if args.output.exists():
        raise FileExistsError('preserve the original layout result: ' + str(args.output))
    try:
        result = compare_actual(args.common_stdout.read_text(), args.candidate_stdout.read_text(),
                                args.config, json.loads(args.policy.read_text()))
    except (ValueError, KeyError, OSError) as error:
        result = {'schema': 'pr158-owner-components-actual-layout-comparison/v1',
                  'config': args.config, 'layout_passed': False, 'failure': repr(error)}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
    print(json.dumps({'output': str(args.output), 'layout_passed': result['layout_passed']}))
    return 0 if result['layout_passed'] else 1


if __name__ == '__main__':
    sys.exit(main())
