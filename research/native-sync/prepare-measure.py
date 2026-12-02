#!/usr/bin/env python3
"""Reuse the qualified native driver/probe with a new predeclared panel."""
from pathlib import Path

area=Path(__file__).resolve().parent
prior=Path("/workspace/nazo-c-next-native")
p=area/"source/acceptance/closed/main.rs"
s=p.read_text()
probe='''fn syscall_probe(timed: bool) -> Option<unsafe extern "C" fn(libc::c_int)> {
    if !timed {
        return None;
    }
    let ptr = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"native_cnext_probe".as_ptr()) };
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(libc::c_int)>(ptr) })
    }
}

'''
anchors=[
  ("fn main() -> Result<()> {",probe+"fn main() -> Result<()> {"),
  ("        let cpu_window_start = Instant::now();",'''        let marker = syscall_probe(timed);
        if let Some(marker) = marker {
            unsafe { marker(1) };
        }
        let cpu_window_start = Instant::now();'''),
  ("        let cpu_window_ns = cpu_window_start.elapsed().as_nanos() as u64;",'''        let cpu_window_ns = cpu_window_start.elapsed().as_nanos() as u64;
        if let Some(marker) = marker {
            unsafe { marker(0) };
        }'''),
]
for a,b in anchors:
    assert s.count(a)==1,a
    s=s.replace(a,b)
p.write_text(s)
if (area/"run.py").is_file():
    raise SystemExit(0)
r=(prior/"run.py").read_text()
r=r.replace("/workspace/nazo-c-next-native",str(area))
i=r.index("    old=PREV/'build-active")
j=r.index("    assert set(CPU)",i)
r=r[:i]+'''    old=ROOT/'stock-build/release/acceptance-closed'
    arms={a:('nazo',256,current) for a in ('plain','direct','reuse')}
    arms.update(stock=('nazo',256,old),kevy=('kevy',256,current))
    old_build=dict(commit=(ROOT/'source-commit.txt').read_text().strip(),
                   archive_sha256=sha(ROOT/'nazo-native-sync-726dd6b3.tar'),
                   control_elf_sha256=sha(old))
'''+r[j:]
i=r.index("    panel('sync4'")
j=r.index("    src=ROOT/'source'",i)
r=r[:i]+'''    refs=['plain','direct','reuse','kevy']
    for cell,n,b in [('q4-4k',4,4096),('q1-4k',1,4096),('q1-64',1,64)]:
        panel(cell,'changing_write','durable',n,b,5,refs,['throughput','latency'])
    panel('plain-check','changing_write','durable',1,64,3,['stock','plain'],['throughput'])
    panel('diagnostic4','changing_write','durable',4,4096,3,refs,['throughput'],True)
    panel('diagnostic1','changing_write','durable',1,64,3,refs,['throughput'],True)
'''+r[j:]
r=r.replace("base='ce9613752e4dcde5eaca050302e612e53300a7e2'","base='726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63'")
r=r.replace("patch_sha256=sha(ROOT/'adapter.patch'),","patch_sha256=sha(ROOT/'make-study.py'),")
r=r.replace("                env=os.environ.copy()\n","""                env=os.environ.copy()
                env['NAZO_SYNC_PATH']=row['arm'] if row['arm'] in ('direct','reuse') else 'plain'
""")
r=r.replace("        reference='vec'","        reference='plain'")
r=r.replace("pairs_vs_vec=pair","pairs_vs_plain=pair")
r=r.replace("'c-next-native'","'sync-path-study'")
r=r.replace("0x42f10000+rep","0xC2100000+rep")
r=r.replace("seconds=.6 if diag else 2.5 if mode=='durable' and phase=='latency' else 1.0","seconds=.75 if diag else 2.0 if phase=='latency' else 1.0")
(area/"run.py").write_text(r)

