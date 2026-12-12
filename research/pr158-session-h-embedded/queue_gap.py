"""Separate release images, identical-content copies and front-end names. No relink."""
import hashlib
import json
import random
import shutil
import struct
import tempfile
from pathlib import Path
import arun


def content(f):
    return hashlib.sha256(f.read_bytes()).hexdigest()


def elf(f):
    b = f.read_bytes()
    assert b[:6] == b'\x7fELF\x02\x01'
    sh = struct.unpack_from('<Q', b, 40)[0]
    step, n, i = struct.unpack_from('<HHH', b, 58)
    rows = [struct.unpack_from('<IIQQQQIIQQ', b, sh+k*step) for k in range(n)]
    names = rows[i][4]
    sects = {b[names+r[0]:names+r[0]+96].split(b'\0', 1)[0].decode(): r for r in rows if r[2]&2}
    def data(name):
        off, size = sects[name][4:6]
        return b[off:off+size]
    rel = {addr: ptr for addr,kind,ptr in struct.iter_unpack('<QQq',data('.rela.dyn')) if kind==8}
    hot = {}
    for name, h in sects.items():
        if h[1] != 8:
            hot[name] = (h[3], h[5], hashlib.sha256(data(name)).hexdigest())
    return hot, data('.data.rel.ro'), rel, b, sects['.data.rel.ro'][3]


def audit(a,b):
    s,t = elf(a), elf(b)
    assert s[0].keys() == t[0].keys()
    diffs = sorted(k for k in s[0] if s[0][k]!=t[0][k])
    print(json.dumps(dict(img=[content(a),content(b)], differing_sections=diffs,
                          text=[s[0]['.text'],t[0]['.text']])),flush=True)
    assert s[0]['.text']==t[0]['.text']
    def location(e, at):
        r = e[1]
        _,length,line,col = struct.unpack_from('<QQII', r, at-16)
        ptr = e[2][e[4]+at-16]
        assert length <= 1024
        return e[3][ptr:ptr+length].decode(),line,col
    offsets = {i//4*4 for i,(x,y) in enumerate(zip(s[1],t[1])) if x!=y}
    for i in sorted(offsets):
        print(json.dumps(dict(data_offset=i, before=location(s,i), after=location(t,i))))


if __name__ == '__main__':
    d = Path('bin')
    images = [d/f'native-{name}-builtin' for name in ('ship','carry')]
    audit(*images)
    rng = random.Random(65508192)
    op = ('queue8','queue8192')
    with tempfile.TemporaryDirectory(dir=d) as folder:
        names = []
        links = []
        try:
            for arm,img in zip(('r','c'),images):
                for i in range(3):
                    target = img.resolve()
                    if i:
                        target = Path(folder)/f'{arm}{i}'
                        shutil.copyfile(img,target)
                        target.chmod(0o755)
                        assert not img.samefile(target)
                        assert content(img)==content(target)
                    nm = f'{arm}{i}-builtin'
                    link = d/f'native-{nm}'
                    link.symlink_to(target.resolve())
                    links.append(link)
                    names.append(nm)
                    print(json.dumps(dict(alias=nm,image=str(img),inode=link.stat().st_ino,sha=content(link))))
            for r in range(6):
                if r%2==0:
                    orders={k:rng.sample(names,len(names)) for k in op}
                for k in rng.sample(op,len(op)):
                    for nm in (orders[k][::-1] if r%2 else orders[k]):
                        print(json.dumps(arun.run(nm,'native',k,r,3),separators=(',',':')),flush=True)
        finally:
            for link in links:
                link.unlink()
