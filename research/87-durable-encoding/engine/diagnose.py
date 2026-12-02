"""Independent call counts, allocated blocks and hardware-counter availability. Linux x86_64 only."""
import ctypes
import os
import platform
import subprocess
import sys
import tempfile
from pathlib import Path

work=Path(sys.argv[1]).resolve()
lib=work/"syncdiag.so"
subprocess.run(["cc","-shared","-fPIC","-O2","-Wall",str(Path(__file__).with_name("syncdiag.c")),"-ldl","-o",lib],check=True)
if platform.machine()=="x86_64":
    for name,num in [("cycles",0),("instructions",1),("cache-misses",3),("branch-misses",5)]:
        from struct import pack_into
        attr=bytearray(128);pack_into("=IIQ",attr,0,0,128,num);pack_into("=Q",attr,40,1<<5|1<<6)
        libc=ctypes.CDLL(None,use_errno=True)
        fd=libc.syscall(298,(ctypes.c_char*128).from_buffer(attr),0,-1,-1,0)
        print("# perf_event_open",name,os.strerror(ctypes.get_errno()) if fd<0 else "available")
        if fd>=0: os.close(fd)
print("width\tthreads\tformat\tvalue\tstage\tfdatasync\tsync_ok\tfdatasync_wall_ns\tfsync_including_open\tlogical_B\tallocated_B")
with tempfile.TemporaryDirectory(dir=work) as t:
    root=Path(t); corpus=root/"corpus"; corpus.write_bytes(os.urandom(4096*512))
    for width,threads in [(32,1),(4096,4)]:
        for form in ["v1","f12"]:
            for typ in ["seq","bulk"]:
                db=root/f"{width}-{form}-{typ}"
                for stage in ["write","checkpoint"]:
                    r=subprocess.run([work/("probe-"+form),stage,typ,db,corpus,str(width),"512",str(threads)],env={**os.environ,"LD_PRELOAD":str(lib)},check=True,capture_output=True,text=True)
                    file=(db/"state.wal").stat(); nums=list(map(int,r.stderr.strip().split("\t")))
                    assert len(nums)==4 and nums[0]==nums[1]
                    assert (stage=="checkpoint" and nums[0]==0) or (stage=="write" and (nums[0]==512 if threads==1 else 128<=nums[0]<=512))
                    print(width,threads,form,typ,stage,*nums,file.st_size,file.st_blocks*512,sep="\t")
