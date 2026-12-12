"""Test-only clock returning 123 for the first sample, then 124. Never used in timed ELFs."""
from pathlib import Path
import sys
p=Path("src/byte_memory/access.rs")
s=p.read_text()
assert s.count("fn seconds() -> u32 {")==1
s=s.replace("fn seconds() -> u32 {","""#[cfg(test)]
pub(super) static H_TICK: AtomicU32 = AtomicU32::new(0);
fn seconds() -> u32 {
    #[cfg(test)]
    match H_TICK.load(Ordering::Relaxed) {
        123 => { H_TICK.store(124,Ordering::Relaxed); return 123; }
        124 => return 124,
        _ => {}
    }
""")
p.write_text(s)
p=Path("src/byte_memory/table/memory_tests.rs")
s=p.read_text()+'''
#[test]
fn h_lru_crossing() {
    use crate::byte_memory::access::H_TICK;
    use std::sync::atomic::Ordering::Relaxed;
    let db=ByteStore::new(1);
    let keys=[b"a".as_slice(),b"b".as_slice()];
    for k in keys {db.put(k,b"x",None).unwrap();}
    db.configure_access(config(AccessMode::Lru)).unwrap();
    for k in keys {stamp(&db,k,(123 << 8)|5);}
    H_TICK.store(123,Relaxed);
    db.read_many_all(&keys, |rows| assert_eq!(rows,&[Some(b"x".as_slice());2])).unwrap();
    let mut idle = keys.map(|k|db.key_memory(k).unwrap().idle_seconds);
    idle.sort();
    println!("cross-second sorted idle_seconds={idle:?}");
    assert_eq!(idle, EXPECT);
}
'''
p.write_text(s.replace('idle, EXPECT', 'idle, [1,1]' if sys.argv[1]=='shared' else 'idle, [0,1]'))
