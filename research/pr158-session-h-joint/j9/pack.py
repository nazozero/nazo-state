"""Keep the original JSON lines (with their paths), product identities, short test receipts and failures."""
from pathlib import Path
import sys,gzip,json,hashlib,re
def hashof(data):
    return hashlib.sha256(data).hexdigest()
def collect(root, dst, tags):
    dst.mkdir(parents=True,exist_ok=True)
    for key in tags:
        source=root/f'sq6-{key}'
        out=source/'out'
        records={}
        meta={}
        for f in sorted(out.rglob('*')):
            if f.is_dir() or f.suffix in ('.py','.csv','.gz'):continue
            name=f.relative_to(out).as_posix()
            data=f.read_bytes()
            if not data:continue
            if f.suffix=='.jsonl':
                lines=data.splitlines()
                assert data==b''.join(v+b'\n' for v in lines),name
                for line in lines:json.loads(line)
                records[name]=dict(rows=len(lines),sha256=hashof(data))
                continue
            text=data.decode()
            if f.suffix=='.log':
                # These are just build/test receipts. Preserve diagnostic identities and failures,
                # no build progress, large logs or compiler output archives.
                text='\n'.join(s for s in text.splitlines() if re.search(
                    r'(^[0-9a-f]{40,64}( |$)|Build ID|^error|^failures:|: FAILED|^warning:|^test result:|^Running |^Finished |^ *Finished |^ *Running |^start |^built |^thread |^assertion|^  left:|^ right:|^test .+ \.\.\. FAILED|^sha256sum:|last-verb-check|^note:|^lru_|LRU birth=|inspect=|clock_control::|^RACE|^old=|^h-lru|^clock|^result|^case[ =]|^matched )',s))
                if not text:continue
            assert len(text)<25000,(key,name)
            meta[name]=dict(sha256=hashof(data),lines=text.splitlines())
        for f in sorted(source.iterdir()):
            if not f.is_file() or f.is_symlink() or f.stat().st_size>=8:continue
            code=f.read_text().strip()
            if code.isdigit():meta['../'+f.name]=int(code)
        for f in ('run.log','time-new.log','time-next.log','time-first.log','serial.log','isolate-next.log','serial-m.log'):
            if (source/f).is_file():
                meta['../'+f]=[s for s in (source/f).read_text().splitlines()
                    if re.search('UTC|windows|[Ee]rror|Traceback|exceed|sum |observations|^resuming|^pausing|^sq6-|test result|failed|syntax|^\\s*assert',s)][:50]
        if records:
            with (dst/(key+'.jsonl.gz')).open('wb') as z, gzip.GzipFile(filename='',mode='wb',fileobj=z,mtime=0) as w:
                for name in records:
                    for line in (out/name).read_bytes().splitlines():
                        w.write(b'{"from":'+json.dumps(name).encode()+b',"data":'+line+b'}\n')
        (dst/(key+'.json')).write_text(json.dumps(dict(original=records,receipts=meta),ensure_ascii=False,indent=1)+'\n')
        print(key,sum(v['rows'] for v in records.values()),len(meta))
if __name__=='__main__':
    collect(Path(sys.argv[1]),Path(sys.argv[2]),sys.argv[3:])
