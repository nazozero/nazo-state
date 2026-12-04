import ctypes, errno, json, os, platform
libc=ctypes.CDLL(None,use_errno=True)
if platform.machine() != 'x86_64':
    print(json.dumps({'error':'unsupported syscall number for architecture','arch':platform.machine()}))
    raise SystemExit(1)
params=ctypes.create_string_buffer(120)
ctypes.set_errno(0)
fd=libc.syscall(425,ctypes.c_uint(2),ctypes.byref(params))
e=ctypes.get_errno() if fd<0 else 0
print(json.dumps({'machine':platform.node(),'arch':platform.machine(),'kernel':platform.release(),'entries':2,'flags':0,'fd_result':int(fd),'errno':e,'errno_name':errno.errorcode.get(e,'OK')}))
if fd>=0: os.close(fd)
