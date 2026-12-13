"""Hash every source blob in a clean or built export. Does not follow symlinks."""
import hashlib,sys,subprocess as sp
from pathlib import Path
def blob(b):
    return hashlib.sha1(b'blob '+str(len(b)).encode()+b'\0'+b).digest()
def tree(path):
    entries=[]
    for item in path.iterdir():
        assert not item.is_symlink()
        if item.is_dir():
            name=item.name.encode()
            value=tree(item)
            entries.append((name+b'/',b'40000 '+name+b'\0'+value))
        else:
            data=item.read_bytes()
            mode=b'100755 ' if item.stat().st_mode&0o111 else b'100644 '
            name=item.name.encode()
            entries.append((name,mode+name+b'\0'+blob(data)))
    full=b''.join(r for _,r in sorted(entries))
    return hashlib.sha1(b'tree '+str(len(full)).encode()+b'\0'+full).digest()
for x in sys.argv[1:]:
    d=Path(x)
    print(x,tree(d/'src').hex(),tree(d/'crates').hex(),blob((d/'Cargo.lock').read_bytes()).hex(),flush=True)
