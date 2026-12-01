import hashlib,json,os,platform,struct,sys
from pathlib import Path

def hashed(data):
    return hashlib.sha256(data).hexdigest()

def elf(path):
    data=path.read_bytes()
    assert data[:6]==b'\x7fELF\x02\x01'
    phoff=struct.unpack_from('<Q',data,32)[0]
    width,count=struct.unpack_from('<HH',data,54)
    segments=[]
    for i in range(count):
        tag,flag,offset,va,_,length,_,_=struct.unpack_from('<IIQQQQQQ',data,phoff+i*width)
        if tag==1 and flag&1:
            segments.append(dict(va=va,bytes=length,sha256=hashed(data[offset:offset+length])))
    return dict(path=str(path),bytes=len(data),elf_sha256=hashed(data),executable_loads=segments)

def read(path):
    try:
        return Path(path).read_text().strip()
    except OSError:
        return None

cpus=sorted(os.sched_getaffinity(0))
root=Path('/sys/fs/cgroup/cpu,cpuacct')
top={}
for cpu in cpus:
    thermal=Path(f'/sys/devices/system/cpu/cpu{cpu}/topology')
    top[cpu]={p:read(thermal/p) for p in ('physical_package_id','core_id','thread_siblings_list')}
result=dict(arch=platform.machine(),kernel=platform.release(),cpus=cpus,
            quota_us=read(root/'cpu.cfs_quota_us'),period_us=read(root/'cpu.cfs_period_us'),topology=top,
            host_exclusivity='unknown',executables={role:elf(Path(path)) for role,path in (arg.split('=',1) for arg in sys.argv[1:])})
print(json.dumps(result,indent=2))
