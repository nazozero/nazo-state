"""Local mechanism tests on A 450bfe8f plus the LRU publication fix. No use of benchmark inputs."""
from pathlib import Path
import sys
for name in sys.argv[1:]:
    file=Path(name)/'src/byte_memory/usage.rs'
    if name=='charge':
        # Diagnostic ceiling only: counts become invalid. Do not run a service here.
        s=Path('before.rs').read_text()
        i=s.index('impl Totals {')
        s=s[:i]+'''fn live() -> bool {
    static ENABLED:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
    *ENABLED.get_or_init(||std::env::var_os("H_COMPENSATION_COST").is_none())
}
'''+s[i:]
        s=s.replace('if before.payload_bytes != after.payload_bytes {','if !live() {return}\n        if before.payload_bytes != after.payload_bytes {')
        s=s.replace('if prev != val.len() {','if prev != val.len() && live() {')
        assert s.count('live()')==3
        file.write_text(s)
    elif name=='pulse':
        s=file.read_text()
        old='''            // This is only a contention signal. Both updates always execute.'''
        assert s.count(old)==1
        s=s.replace(old,'''            // Sample only the contention *hint*, never the published deltas.
            // A full report ends a split. Do not probe the same shared line with
            // a redundant load on every direct update immediately afterwards.
            thread_local!{static TICK:std::cell::Cell<u8>=const{std::cell::Cell::new(0)};}
            let inspect=TICK.with(|t|{
                let n=t.get().wrapping_add(1);
                t.set(n);
                n==0
            });
            if !inspect {
                if bytes!=0 { self.payload.fetch_add(bytes, Ordering::SeqCst); }
                if keys!=0 { self.keys.fetch_add(keys, Ordering::SeqCst); }
                return
            }
            // A split never replays the change.''')
        file.write_text(s)
    else:raise ValueError(name)
