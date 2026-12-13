"""Reduce guard recounts, without changing the observer or key/value format."""
from pathlib import Path
import sys
arm=sys.argv[1]
assert arm in ('last','sum','sumlast','slot')
root=Path(arm)/'src/byte_memory'
def change(s,a,b,n=1):
    assert s.count(a)==n,(a,s.count(a))
    return s.replace(a,b)
if arm in ('last','sumlast','slot'):
    file=root/'usage.rs'
    s=file.read_text()
    # Keep published deltas next to the Arc, not in Table (Table can move).
    s=change(s,'''    totals: Arc<Totals>,
}''','''    totals: Published,
}
// Only the holder of the shard's exclusive guard (or &mut TableLock)
// reads or replaces the previous contribution. The atomics allow shared
// references to the lock itself. Readers only ever see the instance totals.
struct Published {
    all: Arc<Totals>,
    allocated: AtomicUsize,
    payload: AtomicUsize,
    keys: AtomicUsize,
}
impl Published {
    fn last(&self) -> MemoryUsage {
        MemoryUsage {
            allocated_bytes: self.allocated.load(Ordering::Relaxed),
            payload_bytes: self.payload.load(Ordering::Relaxed),
            keys: self.keys.load(Ordering::Relaxed),
            peak_bytes: 0,
        }
    }
    fn publish(&self, after: MemoryUsage) {
        let before=self.last();
        self.all.publish(before,after);
        self.allocated.store(after.allocated_bytes, Ordering::Relaxed);
        self.payload.store(after.payload_bytes, Ordering::Relaxed);
        self.keys.store(after.keys, Ordering::Relaxed);
    }
    fn resize(&self, prev:usize, new:usize) {
        let payload=self.payload.load(Ordering::Relaxed);
        self.payload.store(payload-prev+new,Ordering::Relaxed);
        Totals::delta(&self.all.payload,prev,new);
    }
}''')
    s=change(s,'            totals,','''            totals:Published { all:totals,allocated:AtomicUsize::new(0),keys:AtomicUsize::new(0),payload:AtomicUsize::new(0) },''')
    s=change(s,"totals: &'a Totals,","totals: &'a Published,",3)
    s=change(s,'let before = table.memory_usage();','debug_assert_eq!(table.memory_usage(),self.totals.last());')
    s=change(s,'let before = self.guard.memory_usage();','debug_assert_eq!(self.guard.memory_usage(),self.totals.last());')
    s=change(s,'            before,\n','',2)
    s=change(s,'    before: MemoryUsage,\n','',2)
    s=change(s,'.publish(self.before, ','.publish(',2)
    if arm=='slot':
        s=change(s,'pending.totals.adjust(val.len().wrapping_sub(prev), 0);','pending.totals.resize(prev,val.len());')
        s=change(s,'Totals::delta(&self.all.payload,prev,new);','self.all.adjust(new.wrapping_sub(prev),0);')
    else:s=change(s,'Totals::delta(&pending.totals.payload, prev, val.len());','pending.totals.resize(prev, val.len());')
    file.write_text(s)
if arm in ('sum','sumlast'):
    # Return the compact group's count from the same match as its payload.
    file=root/'table/compact.rs'
    s=file.read_text()
    s=change(s,'let (table, payload) = visit!','let (table, payload, keys) = visit!')
    s=change(s,'::<Access>()), bank.allocated));','::<Access>()), bank.allocated,bank.rows.len()));')
    s=change(s,'keys: self.len(),','keys,')
    file.write_text(s)
    file=root/'table.rs'
    s=file.read_text()
    s=change(s,'keys: self.len(),','keys: short.keys + self.heap.rows.len() + self.long.rows.len(),')
    s=change(s,'let short = self.short.memory_usage();','''let short = self.short.memory_usage();
        // An empty, previously allocated hash table still occupies memory.
        if self.heap.rows.num_buckets() == 1 && self.long.rows.num_buckets() == 1
            && self.heap.access.is_none() && self.long.access.is_none() {
            return short;
        }''')
    file.write_text(s)
