"""Inventory exactly the nonhidden study files retained by the dedicated workflow."""
import hashlib
import json
import os
from pathlib import Path

EXCLUSIONS = ('private-target/**', 'private-cargo-home/**', 'worktrees/**',
              'builds/*/deps/**', 'builds/*/server', 'wire-build/wire-driver',
              'wire-tests', 'wire-tests/**', 'test-binaries/**')


def excluded(relative):
    parts = Path(relative).parts
    if any(part.startswith('.') for part in parts):
        return True
    if parts[0] in ('private-target', 'private-cargo-home', 'worktrees', 'test-binaries', 'wire-tests'):
        return True
    if len(parts) >= 3 and parts[0] == 'builds' and parts[2] in ('deps', 'server'):
        return True
    return parts == ('wire-build', 'wire-driver')


def write(root):
    root = Path(root)
    files = {}
    for directory, dirs, names in os.walk(root):
        dirs[:] = sorted(name for name in dirs if not excluded(str((Path(directory)/name).relative_to(root))))
        for name in sorted(names):
            path = Path(directory)/name
            relative = str(path.relative_to(root))
            if relative == 'artifact-inventory.json' or excluded(relative):
                continue
            if path.is_symlink():
                raise ValueError('artifact inventory refuses symlink: ' + relative)
            with path.open('rb') as stream:
                digest = hashlib.file_digest(stream, 'sha256').hexdigest()
            files[relative] = dict(sha256=digest, bytes=path.stat().st_size)
    value = dict(schema='session-c-retained-artifact-inventory-v1', complete=True,
                 files=files, file_count=len(files), bytes=sum(item['bytes'] for item in files.values()),
                 upload_exclusions=list(EXCLUSIONS), hidden_paths_uploaded=False,
                 self_excluded='artifact-inventory.json',
                 separate_static_validation_root='uploaded separately; has its own result and fixture receipts',
                 omitted_binary_scope='mutable target, dependencies/cache and auxiliary test ELFs; available primary bodies retained under executed-elf, with exact observed roles in stage receipts',
                 inventory_scope='complete inventory of available retained files; not a claim that the experiment or all three ELF captures completed')
    (root/'artifact-inventory.json').write_text(json.dumps(value, indent=2)+'\n')
    return value
