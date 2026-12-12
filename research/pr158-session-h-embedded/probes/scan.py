from pathlib import Path
p=Path('src/byte_memory/usage.rs')
s=p.read_text().replace('    lanes: [Lane; LANES],','''    lanes: [Lane; LANES],
    sampling: std::sync::atomic::AtomicBool,
    observer: parking_lot::Mutex<()>,''')
s=s.replace('''        if prev!=next { Totals::delta(&lane.0,prev,next); }
        if keys_before!=keys_after { Totals::delta(&lane.1,keys_before,keys_after); }''','''        if prev!=next { lane.0.fetch_add(next.wrapping_sub(prev),Ordering::SeqCst); }
        if keys_before!=keys_after { lane.1.fetch_add(keys_after.wrapping_sub(keys_before),Ordering::SeqCst); }
        // An excluded write cannot release its source guard before the cut.
        if self.totals.sampling.load(Ordering::SeqCst) {
            drop(self.totals.observer.lock());
        }''')
i=s.index('    pub(super) fn read(&self)-> MemoryUsage {')
j=s.index('pub(crate) struct TableLock',i)
s=s[:i]+'''    pub(super) fn read(&self)-> MemoryUsage {
        // No table access or caller work while the cut is open.
        let _read=self.observer.lock();
        self.sampling.store(true,Ordering::SeqCst);
        let mut result=MemoryUsage { allocated_bytes:self.allocated.load(Ordering::Relaxed),
                                     ..MemoryUsage::default() };
        for lane in &self.lanes {
            result.payload_bytes=result.payload_bytes.wrapping_add(lane.0.load(Ordering::SeqCst));
            result.keys=result.keys.wrapping_add(lane.1.load(Ordering::SeqCst));
        }
        self.sampling.store(false,Ordering::SeqCst);
        result.peak_bytes=self.peak.load(Ordering::Relaxed);
        result
    }
}

'''+s[j:]
assert s.count("observer.lock()")==2
p.write_text(s)
