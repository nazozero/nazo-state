#!/usr/bin/env python3
"""Generate the #70 fixed-work public closed driver from af3f425, verifying its identity."""
import hashlib
from pathlib import Path
import sys
client = Path(sys.argv[1]).read_text()
def swap(s,a,b):
    assert s.count(a)==1,a
    return s.replace(a,b)
client=swap(client,'let deadline = started + Duration::from_secs_f64(seconds);','''let _ = seconds;
                let limit = if timed { std::env::var("AUDIT_STEPS").unwrap().parse().unwrap() } else { 256_000 };
                let core = std::env::var("AUDIT_CPUS").unwrap_or_else(|_| "362,364,366,368".to_string())
                    .split(',').nth(index).unwrap().parse::<usize>().unwrap();
                unsafe {
                    let mut mask: libc::cpu_set_t = std::mem::zeroed();
                    libc::CPU_SET(core, &mut mask);
                    assert_eq!(libc::sched_setaffinity(0, std::mem::size_of_val(&mask), &mask), 0);
                }''')
client=swap(client,'if iterations.is_multiple_of(64)\n                        && (Instant::now() >= deadline || stop.load(Ordering::Relaxed))','if iterations == limit || (iterations.is_multiple_of(64) && stop.load(Ordering::Relaxed))')
digest = hashlib.sha256(client.encode()).hexdigest()
if digest != 'cfd25eaa7f9ccb29ddde11fe7cf1ae68559936611d0e0817553ca405f9c03d48':
    raise ValueError(digest)
Path(sys.argv[2]).write_text(client)
