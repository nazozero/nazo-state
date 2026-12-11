#!/usr/bin/env python3
"""Check exact source equality after erasing these files' standalone cfg(test) nodes.

This is a source boundary check, not rustc expansion or a machine-code claim.
It intentionally rejects unsupported attachment shapes instead of guessing.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

BASE = 'd5d228eece661e71526b4154a62ac390d3458260'
FILES = ('crates/nazo-state-server/src/reactor.rs', 'crates/nazo-state-server/src/script/work.rs')


def mask_literals(source):
    masked = list(source)
    index = 0
    while index < len(source):
        end = index
        if source.startswith('//', index):
            end = source.find('\n', index)
            if end < 0:
                end = len(source)
        elif source.startswith('/*', index):
            end, depth = index + 2, 1
            while end < len(source) and depth:
                if source.startswith('/*', end):
                    depth += 1
                    end += 2
                elif source.startswith('*/', end):
                    depth -= 1
                    end += 2
                else:
                    end += 1
            if depth:
                raise ValueError('unterminated Rust block comment')
        elif source[index] == '"':
            end = index + 1
            while end < len(source):
                if source[end] == '\\':
                    end += 2
                elif source[end] == '"':
                    end += 1
                    break
                else:
                    end += 1
            else:
                raise ValueError('unterminated Rust string')
        elif source[index] == 'r' and (match := re.match(r'r(#+)?"', source[index:])):
            terminator = '"' + (match.group(1) or '')
            found = source.find(terminator, index + len(match.group()))
            if found < 0:
                raise ValueError('unterminated Rust raw string')
            end = found + len(terminator)
        elif source[index] == "'" and (match := re.match(r"'(?:\\(?:u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.)|[^'\\\n])'", source[index:])):
            end = index + len(match.group())
        if end > index:
            for at in range(index, end):
                if masked[at] != '\n':
                    masked[at] = ' '
            index = end
        else:
            index += 1
    return ''.join(masked)


def erase(source):
    mask = mask_literals(source)
    ranges = []
    pattern = re.compile(r'(?m)^[ \t]*#\[cfg\(test\)\][ \t]*\n')
    for match in pattern.finditer(mask):
        if ranges and match.start() < ranges[-1][1]:
            continue
        index = match.end()
        while True:
            while index < len(mask) and mask[index].isspace():
                index += 1
            if mask.startswith('#[', index):
                end = mask.find(']', index + 2)
                if end < 0:
                    raise ValueError('unterminated attached attribute')
                index = end + 1
            else:
                break
        if not re.match(r'(let |if |(?:pub\([^)]*\) )?mod |owner_tests::before_claim\()', mask[index:]):
            raise ValueError('unsupported cfg(test) attachment at ' + str(index))
        stack = []
        end = None
        for at in range(index, len(mask)):
            char = mask[at]
            if char in '([{':
                stack.append(char)
            elif char in ')]}':
                if not stack or stack.pop() != {')': '(', ']': '[', '}': '{'}[char]:
                    raise ValueError('unbalanced Rust cfg node')
                if char == '}' and not stack:
                    end = at + 1
                    break
            elif char == ';' and not stack:
                end = at + 1
                break
        if end is None or re.match(r'\s*else\b', mask[end:]):
            raise ValueError('unsupported unterminated/else cfg attachment')
        ranges.append((match.start(), end))
    for start, end in reversed(ranges):
        source = source[:start] + source[end:]
    normalized = '\n'.join(line.rstrip() for line in source.splitlines() if line.strip()) + '\n'
    return normalized, len(ranges)


def check(repository):
    rows = []
    for name in FILES:
        before = subprocess.check_output(['git', '-C', str(repository), 'show', BASE + ':' + name]).decode()
        after = (repository / name).read_text()
        old, old_count = erase(before)
        new, new_count = erase(after)
        if old != new:
            raise ValueError('non-test source changed: ' + name)
        rows.append({'path': name, 'base_cfg_test_nodes': old_count, 'new_cfg_test_nodes': new_count,
            'base_sha256': hashlib.sha256(before.encode()).hexdigest(),
            'new_test_source_sha256': hashlib.sha256(after.encode()).hexdigest(),
            'erased_source_sha256': hashlib.sha256(new.encode()).hexdigest(), 'erased_equal': True})
    return {'valid': True, 'base': BASE, 'files': rows,
        'scope': 'Source-only structural erasure of supported standalone cfg(test) nodes; not rustc expansion or ELF identity. The new owner_tests module is reachable only under cfg(test).'}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--repository', type=Path, default=Path(__file__).resolve().parents[3])
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    try:
        result = check(args.repository)
    except Exception as error:
        result = {'valid': False, 'error': str(error)}
    args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
    print(json.dumps(result, sort_keys=True))
    return 0 if result['valid'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
