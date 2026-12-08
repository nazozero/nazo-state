"""Run the frozen TCP gate with finite TTL. Takes frozen tcp_checkpoint.py, two instrumented servers, CSV directory, disk scratch."""
from pathlib import Path
import subprocess,sys
orig,old,new,out,disk=map(Path,sys.argv[1:])
s=orig.read_text()
def replace(a,b):
    global s
    assert s.count(a)==1
    s=s.replace(a,b)
replace('        send(0,resp(b"NZSYNC"),b"+OK\\r\\n")\n        (d/"ARM").touch()', '        send(0,resp(b"PEXPIRE",bytes([0]),b"600000"),b":1\\r\\n")\n        send(0,resp(b"NZSYNC"),b"+OK\\r\\n")\n        (d/"ARM").touch()')
replace('        f.close();s.close()', '''        s.sendall(resp(b"PTTL",bytes([0])))
        assert 0 < int(f.readline().strip()[1:]) <= 600000
        f.close();s.close()''')
out.mkdir(exist_ok=True);disk.mkdir(exist_ok=True)
trial=out/'gate.py';trial.write_text(s)
subprocess.run([sys.executable,trial,old,new,out,disk],check=True)
