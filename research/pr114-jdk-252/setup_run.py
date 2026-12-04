import os,hashlib
from pathlib import Path
p=Path('/tmp/nazo-main-memory-perf'); old=Path('/tmp/nazo-tail-04')
host='jdk';idx=3
servers=[72,71,74,76];clients=[73,75,77,78]
mask=lambda pins:','.join(map(str,pins))
digest=lambda p:hashlib.sha256(Path(p).read_bytes()).hexdigest()

