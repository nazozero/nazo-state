"""Exact Objects implementation extracted from independently reviewed TS auditor.
Source verify.py SHA256 18651d998e17b6c8a9179be63faacbb8b8a4ad63a2b2c422cd72749f057d42e7,
AST class Objects lines 52--139; no product execution or artifact interpretation.
Caller installs its own assertion callback before using this module.
"""
import hashlib
import json
import os
from pathlib import Path
import re
import select
import subprocess
import tempfile
import time

def check(value, message):
    if not value:
        raise AssertionError(message)

def sha(raw):
    return hashlib.sha256(raw).hexdigest()

class Objects:
    def __init__(self, repo, full_digests=True, cached=None):
        self.repo, self.trees, self.digests = repo, {}, {}
        self.full_digests = full_digests
        self.env = dict(os.environ, GIT_NO_LAZY_FETCH='1')
        self.cached_source = cached
        if cached is not None:
            raw = Path(cached['path']).read_bytes()
            check(sha(raw) == cached['sha256'], 'explicit independently recorded source-digest cache hash')
            value = json.loads(raw)
            check(value['schema'] == 'pr158.session-g.native-git-blob-digests.v1', 'recorded complete Git blob cache schema')
            for oid, entry in value['entries'].items():
                check(re.fullmatch('[0-9a-f]{40}', oid) and isinstance(entry['bytes'], int) and entry['bytes'] >= 0
                      and re.fullmatch('[0-9a-f]{64}', entry['sha256']), 'exact cached digest entry shape')
            self.digests.update(value['entries'])
        self.cached_entries, self.new_entries = len(self.digests), 0
    def git(self, *args):
        return subprocess.check_output(['git', '-C', str(self.repo), *args], timeout=90, env=self.env)
    def blob(self, commit, path): return self.git('show', commit + ':' + path)
    def tree(self, commit):
        if commit not in self.trees:
            entries = {}
            for raw in self.git('ls-tree', '-rz', commit).split(b'\0'):
                if not raw: continue
                meta, name = raw.split(b'\t', 1); mode, kind, oid = meta.decode().split()
                check(kind == 'blob' and mode in ('100644', '100755'), 'all original tracked entries are ordinary source files')
                entries[name.decode()] = {'mode': mode, 'git_blob': oid}
            self.trees[commit] = entries
        return self.trees[commit]
    def prepare_digests(self, commits):
        check(self.full_digests, 'independent full-source hashing explicitly enabled')
        needed = sorted({row['git_blob'] for commit in commits for row in self.tree(commit).values()} - set(self.digests))
        if not needed: return
        print(json.dumps({'stage': 'native_Git_source_digest', 'new_blobs': len(needed), 'cached_blobs': self.cached_entries,
                          'lazy_fetch_disabled': True, 'stream_deadline_seconds': 90}), flush=True)
        # A native Git batch avoids thousands of subprocesses and retains only
        # digests, never an in-memory source archive or a migrated worktree.
        with tempfile.TemporaryFile() as requests:
            requests.write(('\n'.join(needed) + '\n').encode()); requests.seek(0)
            child = subprocess.Popen(['git', '-C', str(self.repo), 'cat-file', '--batch'], stdin=requests, stdout=subprocess.PIPE, env=self.env)
            deadline, pending = time.monotonic() + 90, bytearray()
            def take(size=None):
                while (size is None and b'\n' not in pending) or (size is not None and len(pending) < size):
                    remaining = deadline - time.monotonic()
                    if remaining <= 0 or not select.select([child.stdout], [], [], remaining)[0]:
                        raise TimeoutError('Native Git source digest stream exceeded 90 seconds; full source verification incomplete')
                    block = os.read(child.stdout.fileno(), 1024 * 1024)
                    if not block: break
                    pending.extend(block)
                length = (pending.index(10) + 1 if 10 in pending else len(pending)) if size is None else min(size, len(pending))
                result = bytes(pending[:length]); del pending[:length]
                return result
            try:
                for expected in needed:
                    header = take().decode().strip().split()
                    check(len(header) == 3 and header[:2] == [expected, 'blob'], 'native batch exact original Git blob')
                    length = int(header[2]); remaining = length
                    sha1 = hashlib.sha1(b'blob ' + str(length).encode() + b'\0'); sha256 = hashlib.sha256()
                    while remaining:
                        block = take(min(remaining, 1024 * 1024))
                        check(bool(block), 'complete original source blob stream')
                        sha1.update(block); sha256.update(block); remaining -= len(block)
                    check(take(1) == b'\n' and sha1.hexdigest() == expected, 'exact original Git blob boundary and identity')
                    self.digests[expected] = {'bytes': length, 'sha256': sha256.hexdigest()}
                    self.new_entries += 1
                check(take(1) == b'' and child.wait(timeout=5) == 0, 'complete native source batch')
            finally:
                if child.poll() is None: child.kill(); child.wait()
                child.stdout.close()
        print(json.dumps({'stage': 'native_Git_source_digest_complete', 'new_blobs': self.new_entries,
                          'total_cached_blobs': len(self.digests)}), flush=True)
    def receipt(self, value, commit):
        check(value['sha'] == commit and value['tree'] == self.git('rev-parse', commit + '^{tree}').decode().strip()
              and value['clean'] is True, 'exact clean original source commit/tree')
        rows = {row['path']: row for row in value['files']}
        check(len(rows) == len(value['files']) and set(rows) == set(self.tree(commit)), 'complete original source file set')
        for path, row in rows.items():
            expected = self.tree(commit)[path]
            check({key: row[key] for key in ('mode', 'git_blob')} == expected,
                  'complete original tracked path/mode/Git blob map: ' + path)
            if self.full_digests:
                check({key: row[key] for key in ('bytes', 'sha256')} == self.digests[expected['git_blob']],
                      'independently hashed complete source body: ' + path)
            else:
                check(isinstance(row['bytes'], int) and row['bytes'] >= 0
                      and re.fullmatch('[0-9a-f]{64}', row['sha256']),
                      'recorded digest shape only; complete independent source SHA256 remains unknown')
        return {path: {key: row[key] for key in ('bytes', 'sha256')} for path, row in rows.items()}
