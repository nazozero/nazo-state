"""Assemble a reporting-only contrast on a copy of H35."""
from pathlib import Path
p=Path('delta/src/byte_memory/usage.rs')
s=p.read_text()
def edit(a,b):
    global s
    assert s.count(a)==1,a
    s=s.replace(a,b)
def cut(a,b,with_text):
    global s
    i=s.index(a)
    j=s.index(b,i)
    s=s[:i]+with_text+s[j:]
cut('    // Overflow and changes','    peak: AtomicUsize,','')
cut('    // Equal sums in both directions','    pub(super) fn read', '')
edit('''        MemoryUsage {
            allocated_bytes: self.allocated(),
            payload_bytes: self.payload(shards),
            keys: self.keys.load(Ordering::Relaxed),''','''        let (mut payload_bytes,mut keys)=(0usize,0usize);
        for shard in shards {
            let a=&shard.table.totals;
            payload_bytes=payload_bytes.saturating_add(a.payload.load(Ordering::Relaxed));
            keys=keys.saturating_add(a.keys.load(Ordering::Relaxed));
        }
        MemoryUsage {
            allocated_bytes: self.allocated(),
            payload_bytes,keys,''')
s=s.replace('plus: AtomicUsize','payload: AtomicUsize').replace('minus: AtomicUsize','keys: AtomicUsize')
cut('        let dst = if after > before','    fn publish(','''        let bytes=self.payload.load(Ordering::Relaxed);
        self.payload.store(bytes-before+after,Ordering::Relaxed);
    }
''')
edit('Totals::delta(&self.all.keys, before.keys, after.keys);','self.keys.store(after.keys, Ordering::Relaxed);')
edit('    use super::*;\n    use crate::{ByteStore, Change, MemoryIntrospection};','    use crate::{ByteStore, Change, MemoryIntrospection};')
s=s.replace('        let start = Totals::collect(&db.shards);\n','',1)
edit('        assert_eq!(Totals::collect(&db.shards), (start.0 + 65, start.1 + 65));','        assert_eq!(db.memory_usage().keys,0);')
s=s[:s.index('    fn payload_spills_during_collection')] + '''    fn reports_follow_each_shard_until_clear() {
        let db=ByteStore::new(64);
        let mut current=[0usize;128];
        for size in [64,65,64,1,8192,17,0] {
            for i in 0..128u64 {
                let k=i.to_le_bytes();
                db.set(&k,&vec![1;size]);
                current[i as usize]=k.len()+size;
                let m=db.memory_usage();
                assert_eq!(m.payload_bytes,current.iter().sum::<usize>());
                assert_eq!(m.keys,current.iter().filter(|&&n| n!=0).count());
                assert_eq!(db.memory_allocated().unwrap(),m.allocated_bytes);
            }
        }
        for i in 0..128u64 {
            assert!(db.take(&i.to_le_bytes()).is_some());
            let m=db.memory_usage();
            assert_eq!(m.keys,127-i as usize);
            assert_eq!(m.payload_bytes,m.keys*8);
        }
    }
}
'''
p.write_text(s)
p=Path('delta/src/byte_memory/mod.rs')
s=p.read_text()
cut('    /// Read per-field totals.', '    pub fn memory_usage(', '''    /// Resident allocation and peak are updated at their original boundaries.
    /// Key and payload totals sample individual shards without locking.
    /// Concurrent changes across shards can be missed or counted twice.
    /// These two fields are exact after writes settle, not an admission signal.
''')
p.write_text(s)
