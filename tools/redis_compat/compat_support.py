import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from servers import reference, server


def wire_text(value):
    return ["$", value.encode().hex()]


def wire_integer(value):
    return [":", str(value)]


def wire_array(*items):
    return ["*", list(items)]


def record_replies(client, rows):
    def row(label, *args, conn=client):
        result = conn.request(*args)
        rows.append((label, result))
        return result

    return row


def compare_modes(description, exercise, *, language_differences=None):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server', type=lambda p: Path(p).resolve())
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


def comparison(equal):
    """None means no candidate ran. A RESP null is itself a tagged reply."""
    return dict(equal=equal, comparison='reference-only' if equal is None else
                'matched' if equal else 'difference')


def paired_replies(reference, candidate):
    """Match ordered (..., command, reply) transcripts, including any case labels."""
    if candidate is None:
        for row in reference:
            yield (*row, None)
        return
    for expected, actual in zip(reference, candidate, strict=True):
        if expected[:-1] != actual[:-1]:
            raise ValueError(f"mismatched requests: {expected[:-1]} != {actual[:-1]}")
        yield (*expected, actual[-1])


def match_observations(expected, rows, key):
    """Consume a fresh set of required identities for each mode and protocol."""
    remaining = dict(expected)
    if not remaining:
        raise ValueError("empty reference selection")
    for row in rows:
        identity = key(row)
        if identity not in remaining:
            raise ValueError(f"unexpected or duplicate observation: {identity}")
        reference = remaining.pop(identity)
        if "command" in reference and list(reference["command"]) != list(row["command"]):
            raise ValueError(f"cached command identity mismatch: {identity}")
        yield reference, row
    if remaining:
        raise ValueError(f"missing {len(remaining)} observations, first: {next(iter(remaining))}")


def record_group(summary, output, mode, protocol, group, expected, rows):
    diff = [dict(reference=want, candidate=got)
            for want, got in zip(expected, rows, strict=True) if want != got]
    summary['checks'] += len(rows)
    summary['differences'] += len(diff)
    print(json.dumps(dict(implementation=mode, protocol=protocol, group=group,
                          observations=rows, differences=diff)), file=output, flush=True)


def record_check(summary, output, label, *, actual, expected, **context):
    summary['checks'] += 1
    equal = actual == expected
    summary['failures'] += not equal
    output.write(json.dumps(dict(**context, case=label, actual=actual,
                                 expected=expected, equal=equal)) + '\n')
    output.flush()


def service_parser(description=None, *, server_type=str, require_nazo=False):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument('--redis-server', type=server_type, required=True)
    parser.add_argument('--nazo-server', '--candidate', type=server_type, required=require_nazo)
    parser.add_argument('--output', type=Path, required=True)
    return parser


def module_parser(description=None, *, server_type=Path, require_nazo=False):
    parser = service_parser(description, server_type=server_type, require_nazo=require_nazo)
    parser.add_argument('--modules', type=Path, required=True)
    return parser


def write_report(parser, run):
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    return result


def run_differences(parser, run):
    if write_report(parser, run)['differences']:
        raise SystemExit(1)


def run_checks(description, run):
    summary = write_report(module_parser(description), run)
    raise SystemExit(bool(summary['failures']))
