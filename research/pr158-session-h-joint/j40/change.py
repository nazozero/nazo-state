"""One control for the existing heap bucket, with unchanged row replacement and callback."""
from pathlib import Path
import sys
base=Path(sys.argv[1])/'src/byte_memory'
def patch(name,b,a):
    p=base/name
    s=p.read_text()
    assert s.count(b)==1,(name,b)
    p.write_text(s.replace(b,a))
patch('table.rs','    pub(super) fn update_heap(','''    // No row, bucket or access directory can move during update_heap.
    pub(super) fn heap_values(&self) -> super::MemoryUsage {
        super::MemoryUsage {
            allocated_bytes: self.heap.allocated.allocated,
            payload_bytes: self.heap.allocated.payload,
            ..Default::default()
        }
    }
    pub(super) fn update_heap(''')
patch('usage.rs','    pub(super) fn replace_compact(','''    // Only update_heap has mutable access. Retain drop accounting across
    // notification, the sealed replacement and the catalog publication.
    pub(super) fn replace_heap(
        self, i: usize, key: &[u8], protected: bool, expires_at: Option<std::time::Instant>,
        replace: impl FnOnce(&mut super::table::Heap) -> Option<Vec<u8>>,
        finish: impl FnOnce(&Table, Option<std::time::Instant>),
    ) -> Option<Vec<u8>> {
        let mut row = TableWrite::<true> {
            before: self.guard.heap_values(),
            guard: self.guard,
            totals: self.totals,
        };
        let (at, retired) = row.guard.update_heap(i, key, protected, expires_at, replace);
        finish(&row.guard, at);
        retired
    }
    pub(super) fn replace_compact(''')
patch('usage.rs',"pub(crate) struct TableWrite<'a> {","pub(crate) struct TableWrite<'a, const HEAP_ONLY: bool = false> {")
patch('usage.rs',"""impl Drop for TableWrite<'_> {
    fn drop(&mut self) {
        self.totals.publish(self.before, self.guard.memory_usage());
""","""impl<const HEAP_ONLY: bool> Drop for TableWrite<'_, HEAP_ONLY> {
    fn drop(&mut self) {
        let now = if HEAP_ONLY { self.guard.heap_values() } else { self.guard.memory_usage() };
        self.totals.publish(self.before, now);
""")
patch('mod.rs','''                let mut t = guard.track();
                let (at, retired) = if let Some(table::Bucket::Heap(i)) = index
                    && t.heap_only()
                {
                    t.update_heap(i, key, protected, expires_at, |row| {
                        replace_heap(row, value)
                    })
                } else {
                    let retired = put(&mut t, &self.hash, h, index, key, value, expires_at);
                    if protected {
                        let bucket = t.find(h, key).unwrap();
                        t.set_no_evict(bucket, true);
                    }
                    (expires_at, retired)
                };
                (t, at, retired)''','''                if let Some(table::Bucket::Heap(i)) = index
                    && guard.heap_only()
                {
                    drop(guard.replace_heap(i, key, protected, expires_at, |row| replace_heap(row,value), |table, at| {
                        self.note_search_post_image(table,h,key);
                        self.note(s,key,at);
                    }));
                    return out;
                }
                let mut t = guard.track();
                let retired = put(&mut t, &self.hash, h, index, key, value, expires_at);
                if protected {
                    let bucket = t.find(h, key).unwrap();
                    t.set_no_evict(bucket, true);
                }
                (t, expires_at, retired)''')
