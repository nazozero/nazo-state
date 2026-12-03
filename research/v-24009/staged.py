from pathlib import Path
import tempfile,subprocess,sys
from services import image,put,frame
with tempfile.TemporaryDirectory() as d:
    f=Path(d)/'state.wal'
    last=bytearray(frame(b'\x02'+put(b'k',b'z'*70003)+put(b'q',b'other')));last[16]^=1
    data=image(b'\x01'+put(b'earlier',b'w'*16033))+last;f.write_bytes(data)
    subprocess.run([sys.argv[1],d],check=True)
    assert f.read_bytes()==data

