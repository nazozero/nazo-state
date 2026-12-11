"""Write a new immutable preparation delta receipt; no build or product execution."""
import argparse
import difflib
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    target = args.output.resolve()
    target.mkdir(parents=True, exist_ok=False)
    origin = json.loads((HERE/'inheritance-a8e.json').read_text())
    rows = {}
    for relative, old in origin['original_files'].items():
        archived, active = HERE/'inherited-a8e'/relative, HERE/relative
        assert digest(archived) == old['sha256'] and archived.stat().st_size == old['bytes']
        entry = dict(original=old, archived_complete_file='inherited-a8e/'+relative)
        if not active.exists():
            entry['status'] = 'archived_only'
        else:
            entry['restored'] = dict(sha256=digest(active), bytes=active.stat().st_size)
            entry['status'] = 'active_unchanged' if entry['restored'] == old else 'active_modified'
            if entry['status'] == 'active_modified':
                difference = ''.join(difflib.unified_diff(archived.read_text().splitlines(True),
                    active.read_text().splitlines(True), fromfile='a8e/'+relative, tofile='restored/'+relative))
                output = target/(relative.replace('/','__')+'.diff')
                output.write_text(difference)
                entry['exact_diff'] = dict(path=output.name, sha256=digest(output), bytes=output.stat().st_size)
        rows[relative] = entry
    source = {}
    for path in sorted(HERE.rglob('*')):
        if not path.is_file():
            continue
        relative = str(path.relative_to(HERE))
        if relative.startswith(('preparation-diffs/', 'inherited-a8e/')) or '__pycache__' in path.parts:
            continue
        source[relative] = dict(sha256=digest(path), bytes=path.stat().st_size)
    value = dict(schema='session-c-restored-source-delta-v1', complete=True,
                 scope='source preparation at this receipt creation; later clock injection requires a new named receipt',
                 original_commit=origin['source_commit'], original_tree=origin['source_tree'],
                 original_files=rows, restored_inputs_excluding_diff_receipts_and_duplicate_archives=source,
                 modified_files=[name for name,row in rows.items() if row['status']=='active_modified'],
                 no_old_unpublished_resp3_byte_identity_claim=True,
                 compiler_executed=False, product_executed=False, performance_executed=False)
    (target/'manifest.json').write_text(json.dumps(value,indent=2)+'\n')
    print(json.dumps(dict(manifest=str(target/'manifest.json'),sha256=digest(target/'manifest.json'),
                         original_files=len(rows),modified_files=len(value['modified_files']))))


if __name__ == '__main__':
    main()
