"""Report ELF sections and distinct code addresses for EXISTS entry points."""
import hashlib, json, re, subprocess, sys
from pathlib import Path

def measure(exe):
    def cmd(*args):
        return subprocess.check_output([*args,exe],text=True)
    sections = cmd('size','-A')
    syms = cmd('nm','-S','-C','--defined-only')
    entries = []
    for line in syms.splitlines():
        m=re.match(r'([0-9a-f]+) ([0-9a-f]+) ([tT]) (.+)',line)
        if m:
            entries.append((int(m[1],16),int(m[2],16),m[4]))
    def group(pattern):
        v={a:b for a,b,name in entries if re.search(pattern,name)}
        return dict(distinct_addresses=len(v),bytes=sum(v.values()))
    return dict(sha256=hashlib.sha256(Path(exe).read_bytes()).hexdigest(),
                file_bytes=Path(exe).stat().st_size,gnu_size_text=int(cmd('size').splitlines()[1].split()[0]),
                dot_text=int(re.search(r'^\.text\s+(\d+)',sections,re.M)[1]),
                text_function_names=len(entries),text_function_addresses=len({x[0] for x in entries}),
                exists_n=group(r'as nazo_service_research::engine::Engine>::exists_n::<\d+>$'),
                exists=group(r'^nazo_service_research::engine::exists::<'),
                sections=sections.splitlines()[1:])
if __name__=='__main__':
    print(json.dumps({a:measure(b) for a,b in zip(sys.argv[1::2],sys.argv[2::2])},indent=2))
