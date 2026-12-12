"""Non-shipping causal controls. nouse and both deliberately break accounting."""
from pathlib import Path
import sys
which = sys.argv[1]
assert which in ('nouse', 'lazy', 'both')
if which in ('lazy', 'both'):
    p=Path('src/byte_memory/table.rs')
    old='''        if self.heap.access.is_some() {
            let _ = self.locate(h, k, Instant::now);
        }
        let word = self.capture_access(self.find(h, k));'''
    new='''        if self.heap.access.is_none() {
            return self.upsert_inner(hasher, h, k, v, at);
        }
        let _ = self.locate(h, k, Instant::now);
        let word = self.capture_access(self.find(h, k));'''
    old+='\n        let result = self.upsert_inner'
    new+='\n        let result = self.upsert_inner'
    assert p.read_text().count(old)==1
    p.write_text(p.read_text().replace(old,new))
if which in ('nouse','both'):
    p=Path('src/byte_memory/usage.rs')
    old='let before = guard.memory_usage();'
    s=p.read_text().replace(old,'let before = MemoryUsage::default();')
    old='self.totals.publish(self.before, self.guard.memory_usage());'
    assert s.count(old)==1
    p.write_text(s.replace(old,''))
