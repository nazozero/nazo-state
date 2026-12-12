"""Diagnostic copy only. Count table exclusive acquisitions, not elapsed time."""
from pathlib import Path
p=Path("src/byte_memory/usage.rs")
s=p.read_text()
mark="self.inner.write()"
assert s.count(mark)==1
s=s.replace(mark,"{ #[cfg(test)] CALLS.set(CALLS.get()+1); self.inner.write() }")
s+="""
#[cfg(test)]
thread_local! {static CALLS: std::cell::Cell<u32>=const{std::cell::Cell::new(0)};}
#[test]
fn h_guard_count() -> std::io::Result<()> {
    use crate::{ByteStore, AccessConfig,AccessMode,native::Native};
    use std::time::Instant;
    for mode in [AccessMode::Disabled,AccessMode::Lru,AccessMode::Lfu,AccessMode::Lrm] {
        let raw=ByteStore::new(8);
        raw.configure_access(AccessConfig{mode,lfu_log_factor:0,lfu_decay_minutes:0})?;
        let db=Native::new(&raw);
        for watch in [false, true] {
            for (op,n) in [("new",32usize),("same",32),("wide",64),("heap",4096),("heap-again",4096)] {
                let t=if watch{Some(raw.watch_keys(&[b"k"])?)}else{None};
                let v=vec![if watch{3}else{4};n];
                CALLS.set(0);
                db.set(b"k",&v)?;
                let locks=CALLS.get();
                assert_eq!(db.get(b"k")?.as_ref(),Some(&v));
                if let Some(t)=t{assert!(!t[0].unchanged_at(Instant::now()));}
                println!("counter {mode:?} {watch} {op} {locks}");
            }
            assert!(db.del(b"k")?);
        }
    }
    Ok(())
}
"""
p.write_text(s)
