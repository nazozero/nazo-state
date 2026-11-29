#!/usr/bin/env python3
"""Software cpu-clock sampling of a newly spawned child and its threads only.

No hardware PMU, system-wide capture, existing-PID attach or privilege change.
This diagnostic is separate from performance observations. Linux x86_64 only.
"""
import argparse
import collections
import ctypes
import fcntl
import hashlib
import json
import mmap
import os
from pathlib import Path
import signal
import struct
import subprocess
import sys
import tempfile
import time


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', required=True)
    parser.add_argument('--frequency', type=int, default=199)
    parser.add_argument('--timeout', type=float, default=60)
    parser.add_argument('command', nargs=argparse.REMAINDER)
    a = parser.parse_args()
    command = a.command[1:] if a.command[:1] == ['--'] else a.command
    exe = Path(command[0]).resolve()
    result = dict(command=command, event='software cpu-clock:user',
                  frequency_hz=a.frequency, scope='spawned child and inherited threads',
                  binary_sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
                  hardware_counters=False, maps=[], sample_count=0, lost_samples=0)
    libc = ctypes.CDLL(None, use_errno=True)
    fd, ring, child = -1, None, None
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        try:
            child = subprocess.Popen([sys.executable, '-c',
                'import os,signal,sys; os.kill(os.getpid(),signal.SIGSTOP); os.execv(sys.argv[1],sys.argv[1:])',
                str(exe), *command[1:]], stdout=out, stderr=err)
            os.waitpid(child.pid, os.WUNTRACED)
            attr = ctypes.create_string_buffer(128)
            sample_type = 1 | 2 | 4 | 32  # IP,TID,TIME,CALLCHAIN
            flags = 1 | 2 | 32 | 64 | (1 << 10) | (1 << 12)
            struct.pack_into('IIQQQQQ', attr, 0, 1, 128, 0,
                             a.frequency, sample_type, 0, flags)
            struct.pack_into('I', attr, 48, 1)
            fd = libc.syscall(298, ctypes.byref(attr), child.pid, -1, -1, 0)
            if fd < 0:
                raise OSError(ctypes.get_errno(), os.strerror(ctypes.get_errno()))
            page = mmap.PAGESIZE
            ring = mmap.mmap(fd, page * 129, flags=mmap.MAP_SHARED,
                             prot=mmap.PROT_READ | mmap.PROT_WRITE)
            offset, size = struct.unpack_from('QQ', ring, 1040)
            if not offset:
                offset, size = page, page * 128
            tail, stacks, records, seen = 0, collections.Counter(), collections.Counter(), set()
            fcntl.ioctl(fd, 0x2403, 0)
            fcntl.ioctl(fd, 0x2400, 0)
            os.kill(child.pid, signal.SIGCONT)
            start = time.monotonic()

            def read_ring():
                nonlocal tail
                # x86_64 aligned head read plus its load ordering; this is not a
                # portable implementation of the weak-memory perf mmap protocol.
                head = struct.unpack_from('Q', ring, 1024)[0]
                while tail < head:
                    pos = tail % size
                    def get(n):
                        first = min(n, size - pos)
                        return ring[offset+pos:offset+pos+first] + ring[offset:offset+n-first]
                    typ, misc, length = struct.unpack('IHH', get(8))
                    if not 8 <= length <= size:
                        raise RuntimeError(f'invalid record {typ}/{length}')
                    data = get(length)
                    records[typ] += 1
                    if typ == 9:
                        ip, pid, tid, stamp, count = struct.unpack_from('QIIQQ', data, 8)
                        chain = struct.unpack_from('Q' * count, data, 40)
                        stack = tuple(x for x in chain if x < 0xffff000000000000)
                        stacks[(tid, ip, stack)] += 1
                        result['sample_count'] += 1
                    elif typ == 2:
                        result['lost_samples'] += struct.unpack_from('Q', data, 16)[0]
                    tail += length
                struct.pack_into('Q', ring, 1032, tail)

            while child.poll() is None:
                read_ring()
                try:
                    maps = Path(f'/proc/{child.pid}/maps').read_text()
                    if str(exe) in maps and maps not in seen:
                        seen.add(maps)
                        result['maps'].append(maps)
                except OSError:
                    pass
                if time.monotonic() - start > a.timeout:
                    child.kill()
                    result['timed_out'] = True
                    break
                time.sleep(0.01)
            child.wait()
            fcntl.ioctl(fd, 0x2401, 0)
            read_ring()
            result.update(wall_seconds=time.monotonic()-start,
                          child_exit=child.returncode, records=dict(records),
                          stacks=[dict(tid=t, ip=hex(ip), stack=[hex(v) for v in s], count=n)
                                  for (t, ip, s), n in stacks.most_common()],
                          status='sampled' if result['sample_count'] else 'no_samples')
        except (OSError, RuntimeError) as error:
            result.update(status='unsupported_or_failed', error=str(error))
        finally:
            if child is not None and child.poll() is None:
                child.kill()
                child.wait()
            if ring is not None:
                ring.close()
            if fd >= 0:
                os.close(fd)
            out.seek(0)
            err.seek(0)
            result.update(stdout=out.read().decode(errors='replace'),
                          stderr=err.read().decode(errors='replace'))
    path = Path(a.output)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(result, indent=2)+'\n')
    print(json.dumps({k:v for k,v in result.items()
                      if k not in ['maps','stacks','stdout','stderr','command']}))


if __name__ == '__main__':
    main()
