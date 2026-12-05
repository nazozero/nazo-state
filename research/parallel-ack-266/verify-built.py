from pathlib import Path
import hashlib,tarfile,json
p=Path('test/base')
with tarfile.open('compact.tgz') as a:
 files={f.name:a.extractfile(f).read() for f in a if f.isfile() and (f.name.startswith(('src/','crates/','tests/')) or f.name in ('Cargo.toml','Cargo.lock'))}
 found={f.relative_to(p).as_posix() for d in ('src','crates','tests') for f in (p/d).rglob('*') if f.is_file()}|{'Cargo.toml','Cargo.lock'}
 mismatches=[k for k,b in files.items() if not (p/k).is_file() or (p/k).read_bytes()!=b]
 extra=sorted(found-files.keys());assert not extra and not mismatches,(extra,mismatches)
 print(json.dumps(dict(source_files=len(files),runtime_extra=extra,mismatches=mismatches,archive_sha256=hashlib.file_digest(open('compact.tgz','rb'),'sha256').hexdigest(),bench_examples=sorted(f.name for f in (p/'examples').glob('*266.rs')))))
