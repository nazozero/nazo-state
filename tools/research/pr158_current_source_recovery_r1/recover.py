"""Recover the immutable current PR tree as an exact delta to the available ff77 tree."""
from pathlib import Path
import hashlib
import json
import subprocess
import tarfile

ROOT = Path.cwd()
SOURCE = ROOT / 'product'
OUT = ROOT / 'current-source-recovery'
OUT.mkdir(exist_ok=False)
BASE = 'ff77e624151ad976ce7ef4440fe2a95b3e96c507'
HEAD = '7b434a55b2d6718453ed5857234efed7c9eda8cb'
TREE = 'a3c943e2e5a95b24196718f14f611f824f8caddf'

def git(repo, *args, input=None):
    return subprocess.check_output(['git', '-C', str(repo), *args], input=input)

def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()

def tree_objects(repo, revision):
    tree = git(repo, 'rev-parse', revision + '^{tree}').decode().strip()
    objects = {tree}
    for row in git(repo, 'ls-tree', '-r', '-t', '-z', tree).split(b'\0'):
        if row:
            meta, _ = row.split(b'\t', 1)
            _, kind, oid = meta.decode().split()
            assert kind in ('tree', 'blob')
            objects.add(oid)
    return tree, objects

assert git(SOURCE, 'rev-parse', 'HEAD').decode().strip() == HEAD
base_tree, base_objects = tree_objects(ROOT, BASE)
tree, head_objects = tree_objects(SOURCE, HEAD)
assert tree == TREE
needed = sorted((head_objects - base_objects) | {HEAD})
pack = OUT / 'current-head-delta.pack'
with pack.open('xb') as dest:
    subprocess.run(['git', '-C', str(SOURCE), 'pack-objects', '--stdout', '--compression=6'],
                   input=('\n'.join(needed) + '\n').encode(), stdout=dest, check=True)
subprocess.run(['git', '-C', str(SOURCE), 'index-pack', str(pack)], check=True,
               stdout=(OUT / 'index-pack.log').open('w'))
(OUT / 'source-ls-tree.z').write_bytes(git(SOURCE, 'ls-tree', '-r', '-t', '-z', HEAD))
(OUT / 'commit.raw').write_bytes(git(SOURCE, 'cat-file', 'commit', HEAD))
(OUT / 'source-manifest.json').write_bytes((SOURCE / 'docs/convergence/source-manifest.json').read_bytes())
record = dict(schema='pr158-current-head-delta-r1', complete=True, source_commit=HEAD,
              source_tree=TREE, required_base_commit=BASE, required_base_tree=base_tree,
              required_base_objects=len(base_objects), complete_tree_objects=len(head_objects),
              packed_objects=len(needed), omitted_objects=len(head_objects & base_objects),
              shallow_boundary=HEAD, git_history_complete=False, pack_sha256=digest(pack),
              pack_bytes=pack.stat().st_size, helper_commit=git(ROOT, 'rev-parse', 'HEAD').decode().strip(),
              note='Exact immutable published source only. No product execution, rebuilt experiment or performance acceptance.')
(OUT / 'recovery.json').write_text(json.dumps(record, indent=2, sort_keys=True) + '\n')
inventory = [dict(path=p.name, bytes=p.stat().st_size, sha256=digest(p))
             for p in sorted(OUT.iterdir()) if p.is_file()]
(OUT / 'inventory.json').write_text(json.dumps(inventory, indent=2, sort_keys=True) + '\n')
archive = ROOT / 'pr158-current-head-source-r1.tar.gz'
with tarfile.open(archive, 'w:gz', compresslevel=6) as target:
    for path in sorted(OUT.iterdir()):
        if path.is_file():
            target.add(path, arcname='recovery/' + path.name, recursive=False)
receipt = dict(complete=True, archive_sha256=digest(archive), archive_bytes=archive.stat().st_size,
               source_commit=HEAD, source_tree=TREE, packed_objects=len(needed))
(ROOT / 'pr158-current-head-source-r1-archive.json').write_text(json.dumps(receipt, indent=2) + '\n')
print(json.dumps(receipt, indent=2))
