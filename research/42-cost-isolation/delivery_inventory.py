#!/usr/bin/env python3
"""Inventory only deliverable UTF-8 evidence; never stage, upload, or read ELFs."""
import argparse
import datetime
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
PREFIX = HERE.relative_to(ROOT).as_posix()
REQUIRED_TEXT_RESULTS = [
    'memory-control/results/fixed-v2',
    'transaction-clock-control/results/fixed-five-processes',
]
def fixed_names(directory):
    # Exact measured files only: do not promote a newly-created unrelated file
    # by force-adding a historically ignored results directory.
    index = {'SUMMARY.md', 'summary.json', 'plan.json'}
    stems = ([f'threads-{n}' for n in (1, 4)] if directory == REQUIRED_TEXT_RESULTS[0]
             else [f'pid-{i:02}-threads-{n}' for i in range(5) for n in (1, 4)])
    return index | {stem + suffix for stem in stems for suffix in ('.jsonl', '.stderr', '-environment.json')}

FORBIDDEN_PARTS = {'target', '__pycache__', '.git'}
FORBIDDEN_SUFFIXES = {'.so', '.rlib', '.rmeta', '.o', '.a', '.zip', '.gz', '.zst', '.xz', '.crate', '.profraw'}
SECRET_PATTERNS = {
    'private_key': rb'-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----',
    'github_token': rb'(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,})',
    'openai_project_key': rb'sk-proj-[A-Za-z0-9_-]{30,}',
    'aws_access_key': rb'AKIA[A-Z0-9]{16}',
    'large_base64_run': rb'[A-Za-z0-9+/]{4096,}={0,2}',
}

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', type=Path, help='Optional detailed inventory outside the audited directory')
    parser.add_argument('--list-results0', action='store_true', help='Output NUL-delimited exact repository-relative measured result paths after validation')
    args = parser.parse_args()
    if args.output and args.output.resolve().is_relative_to(HERE):
        raise SystemExit('Inventory output must be outside its own audited tree')
    raw = subprocess.check_output(['git', '-C', str(ROOT), 'ls-files', '--cached', '--others', '--exclude-standard', '-z', '--', PREFIX])
    git_paths = {p for p in raw.decode().split('\0') if p and (ROOT / p).is_file()}
    paths = set(git_paths)
    required = []
    for directory in REQUIRED_TEXT_RESULTS:
        target = HERE / directory
        if not target.is_dir(): raise SystemExit('Required measured result directory missing: ' + directory)
        files = sorted(p for p in target.rglob('*') if p.is_file())
        actual = {p.relative_to(target).as_posix() for p in files}
        expected = fixed_names(directory)
        if actual != expected:
            raise SystemExit(f'{directory}: unexpected/missing measured files: {sorted(actual ^ expected)}')
        required.append({'directory': directory, 'files': len(files), 'bytes': sum(p.stat().st_size for p in files)})
        paths.update(p.relative_to(ROOT).as_posix() for p in files)
    rows, findings = [], []
    for name in sorted(paths):
        path = ROOT / name
        if path.is_symlink() or FORBIDDEN_PARTS.intersection(path.relative_to(HERE).parts) or path.suffix in FORBIDDEN_SUFFIXES:
            findings.append({'path': name, 'kind': 'forbidden_binary_path_or_link'}); continue
        data = path.read_bytes()
        try: data.decode('utf-8')
        except UnicodeDecodeError:
            findings.append({'path': name, 'kind': 'non_utf8'}); continue
        if b'\0' in data or data.startswith(b'\x7fELF'):
            findings.append({'path': name, 'kind': 'binary_bytes'}); continue
        for kind, pattern in SECRET_PATTERNS.items():
            if re.search(pattern, data): findings.append({'path': name, 'kind': kind})
        rows.append({'path': name, 'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest(), 'git_candidate': name in git_paths})
    groups = {}
    for row in rows:
        part = row['path'][len(PREFIX) + 1:].split('/')[0]
        group = groups.setdefault(part, {'files': 0, 'bytes': 0})
        group['files'] += 1; group['bytes'] += row['bytes']
    result = {'schema': 1, 'captured_utc': datetime.datetime.now(datetime.timezone.utc).isoformat(),
        'scope': 'local deliverable text inventory, not proof of a remote archive',
        'files': len(rows), 'bytes': sum(r['bytes'] for r in rows), 'groups': groups,
        'required_text_results': required, 'required_results_not_in_git_candidate': sorted(paths - git_paths),
        'scan_findings': findings, 'scan_boundary': 'UTF-8/NUL/path checks and limited common credential/base64 patterns; not an exhaustive secret-detection proof',
        'entries': rows}
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(result, indent=2) + '\n')
    if findings: raise SystemExit(f'Delivery inventory contains {len(findings)} items requiring review; no staging or upload performed')
    if args.list_results0:
        for tree in REQUIRED_TEXT_RESULTS:
            for name in sorted(fixed_names(tree)): sys.stdout.buffer.write(f'{PREFIX}/{tree}/{name}'.encode() + b'\0')
    else:
        print(json.dumps({k:v for k,v in result.items() if k not in ('entries','groups','required_results_not_in_git_candidate')}, indent=2))

if __name__ == '__main__': main()
