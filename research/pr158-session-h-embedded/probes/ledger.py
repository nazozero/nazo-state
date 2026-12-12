from pathlib import Path
p=Path("src/byte_memory/usage.rs")
s=p.read_text().replace('atomic::{AtomicUsize, Ordering}','atomic::{AtomicU8, AtomicUsize, Ordering}').replace('phase: std::sync::atomic::AtomicU8','phase: AtomicU8')
s=s.replace('const LANES:usize=8;', '''// Only payload/key counts can be split. The allocated/peak pair must
// observe every size transition, even between two full reports.
const LANES:usize=8;''')
s=s.replace("        let totals=&self.totals;\n        let lane=","""        // Use the same SC order for the delta, the phase, and every
        // sampled lane. An update missed by a lane load has its phase
        // check after that load, before unlocking the table.
        let totals=&self.totals;
        let lane=""")
s=s.replace('        let _guard=self.reader.lock();','''        // Serialize reports, never table access. A contended first
        // pass gets one bounded retry. In that pass a missed update
        // cannot complete before the last load, so a later dependent
        // write cannot overtake it. No spin/retry loop under load.
        let _guard=self.reader.lock();''')
s=s.replace('before!=after','before!=after')
p.write_text(s)
p=Path("src/byte_memory/mod.rs")
s=p.read_text().replace('    pub fn memory_usage(&self) -> MemoryUsage {','''    /// Read the per-field totals without taking any table locks.
    /// As before, different fields may reflect different instants.
    pub fn memory_usage(&self) -> MemoryUsage {''')
p.write_text(s)
p=Path("src/byte_memory/table/memory_tests.rs")
s=p.read_text()
i=s.index('    assert_eq!(store.memory_usage().allocated_bytes, allocated);')
s=s[:i]+'''    assert_eq!(store.memory_allocated().unwrap(), allocated);
'''+s[i:]
s+='''
#[test]
fn live_reports_cannot_skip_a_completed_move_between_tables() {
    // A writer publishes the replacement before taking the previous key.
    // A plain sum of independent counters can return 0 or 3 here.
    let db = ByteStore::new(256);
    let keys: Vec<_> = (0..256u64).map(u64::to_le_bytes).collect();
    let value = [5; 32];
    db.set(&keys[0], &value);
    let start = std::sync::Barrier::new(3);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                start.wait();
                for _ in 0..32_768 {
                    let report = db.memory_usage();
                    assert!(matches!(report.keys, 1 | 2));
                    assert!(matches!(report.payload_bytes, 40 | 80));
                }
            });
        }
        start.wait();
        for i in 0..32_768 {
            db.set(&keys[(i + 1) % keys.len()], &value);
            assert_eq!(db.take(&keys[i % keys.len()]).unwrap(), value);
        }
    });
    check(&db);
}
'''
p.write_text(s)
