from pathlib import Path
D=Path(__file__).resolve().parent
src=(D/'device.py').read_text()
def swap(a,b):
    global src
    assert src.count(a)==1,a
    src=src.replace(a,b)
swap("modes=('append','overwrite','shadow','ordered','mmap','direct','fdatasync_clean')","modes=('append','reserved','initialized','shadow')")
swap("path=root/f'control-{site}-{mode}-{rep}-{size}'","path=root/f'extent-{site}-{mode}-{rep}-{size}'")
swap("if mode not in ('append','fdatasync_clean'):\n            os.posix_fallocate(fd,0,32768)\n            os.fdatasync(fd)","""if mode in ('reserved','initialized'):
            os.posix_fallocate(fd,0,N*data_size)
            if mode=='initialized':
                for offset in range(0,N*data_size,65536):
                    n=min(65536,N*data_size-offset)
                    assert os.pwrite(fd,b'\\xa5'*n,offset)==n
            os.fdatasync(fd)
        elif mode=='shadow':
            os.posix_fallocate(fd,0,32768)
            assert os.pwrite(fd,b'\\xa5'*32768,0)==32768
            os.fdatasync(fd)""")
swap("if mode=='append':\n                assert os.write(fd,data)==data_size","if mode in ('append','reserved','initialized'):\n                assert os.write(fd,data)==data_size")
swap("if mode=='append':\n                payload=","if mode in ('append','reserved','initialized'):\n                payload=")
swap("out=D/'device.jsonl'","out=D/'extents.jsonl'")
swap("(D/'device-identity.json')","(D/'extents-identity.json')")
exec(compile(src,'device.py/extents','exec'))

