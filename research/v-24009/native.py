from pathlib import Path
import os, sys, tempfile, subprocess
from services import frame
with tempfile.TemporaryDirectory() as t:
    d=Path(t);lease=d/'external';lease.touch();wal=d/'state.wal'
    good=frame(bytes([1,0,1,37,0]));bad=bytearray(frame(bytes([1,0,2,43,0])));bad[16]^=1
    for preceding in [False,True]:
        data=b'NZSTATE1'+(good if preceding else b'')+bad;wal.write_bytes(data)
        out=subprocess.check_output([sys.argv[1],d,'construct:37,drop:37' if preceding else ''],text=True,env={**os.environ,'V_LEASE':str(lease)})
        assert wal.read_bytes()==data;print(out.strip())

