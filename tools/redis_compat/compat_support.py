import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory


def wire_text(value):
    return ["$", value.encode().hex()]


def wire_integer(value):
    return [":", str(value)]


def wire_array(*items):
    return ["*", list(items)]


def compare_modes(description, reference, server, exercise, *, language_differences=None):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    rows = []
    checks = differences = language_checks = 0
    language_differences = language_differences or {}
    for version in (2, 3):
        with reference(args, 'bare') as port:
            expected = exercise(port, version)
        if not args.nazo_server:
            rows.append({'version': version, 'reference': expected})
            continue
        for mode in (None, 'write', 'sync'):
            with (TemporaryDirectory() as directory,
                  server(args.nazo_server, Path(directory), mode) as port):
                actual = exercise(port, version)
            for index, (left, right) in enumerate(zip(expected, actual, strict=True)):
                checks += 1
                if left[0] == right[0] and left[0] in language_differences:
                    # Redis embeds Lua 5.1; Nazo-State deliberately embeds 5.5.
                    # A declared language difference is still tested against
                    # two exact outcomes, not removed from the oracle.
                    language_checks += 1
                    expected_reference, expected_candidate = language_differences[left[0]]
                    equal = left[1] == expected_reference and right[1] == expected_candidate
                else:
                    equal = left == right
                if not equal:
                    differences += 1
                    print(json.dumps({'version': version, 'mode': mode, 'index': index,
                                      'reference': left, 'candidate': right}), flush=True)
            rows.append({'version': version, 'mode': mode or 'memory', 'reference': expected, 'candidate': actual})
    summary = {'checks': checks, 'language_checks': language_checks,
               'host_checks': checks - language_checks, 'differences': differences}
    args.output.write_text(json.dumps(dict(**summary, rows=rows), separators=(',', ':')) + '\n')
    print(json.dumps(summary))
    raise SystemExit(bool(differences))


def check_snapshots(description, cross_load, full_snapshot):
    parser = argparse.ArgumentParser(description=description)
    for name in ('redis-server', 'nazo-server'):
        parser.add_argument('--' + name, required=True, type=lambda p: Path(p).resolve())
    args = parser.parse_args()
    cross_load(args)
    full_snapshot(args, False)
    full_snapshot(args, True)


def record_check(summary, output, mode, protocol, label, actual, expected):
    summary['checks'] += 1
    equal = actual == expected
    summary['failures'] += not equal
    output.write(json.dumps({'mode': mode, 'protocol': protocol, 'case': label,
                             'actual': actual, 'expected': expected, 'equal': equal}) + '\n')
    output.flush()


def run_checks(description, run):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    with args.output.open('w') as output:
        summary = run(args, output)
    print(json.dumps(summary, sort_keys=True))
    raise SystemExit(bool(summary['failures']))
