"""Compare complete invalid records vs a physically short final append, against both frozen ELFs."""
import binascii, json, struct, subprocess, sys, tempfile
from pathlib import Path
base,candidate=map(lambda s:Path(s).resolve(),sys.argv[1:3])
def frame(p):return struct.pack('<QQI',len(p),(~len(p))&((1<<64)-1),binascii.crc32(p))+p
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp);subprocess.run([base,'seed',root],check=True)
    directory=root/'short';wal=directory/'state.wal';prefix=wal.read_bytes()
    tests=[
        ('header_complement',struct.pack('<QQI',9,0,0),False),
        ('max_length_short_file',struct.pack('<QQI',(1<<64)-1,0,0),True),
        ('huge_count_empty_body',frame(b'\xff'*9+b'\x01'),False),
        ('length_varint_overflow',frame(b'\x01\x00'+b'\xff'*10+b'\x02'),False),
        ('missing_value_bytes',frame(b'\x01\x00\x00'+b'\xff'*9+b'\x01'),False)]
    for name,tail,truncated in tests:
        for exe in [base,candidate]:
            initial=prefix+tail;wal.write_bytes(initial)
            r=subprocess.run([exe,'short',directory],text=True,capture_output=True)
            if truncated:
                assert r.returncode==0 and r.stdout.split()[-1]=='8192' and wal.read_bytes()==prefix
            else:
                assert r.returncode!=0 and 'InvalidData' in r.stderr and wal.read_bytes()==initial,(name,r.stderr)
            print(json.dumps(dict(case=name,arm=exe.name,exit=r.returncode,truncated=truncated,error=r.stderr.strip())))

