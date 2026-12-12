from pathlib import Path
def edit(p,old,new):
    p=Path('src/byte_memory',p)
    s=p.read_text()
    assert s.count(old)==1,(p,old)
    p.write_text(s.replace(old,new))
edit('table/compact.rs','''    pub(super) fn take_live_at(&mut self, i: usize) -> Vec<u8> {
        visit!(&mut self.width, bank => {
            let mut row=bank.rows.get_bucket_entry(i).unwrap_or_else(|_| unreachable!("occupied bucket")).remove().0;
            bank.allocated -= row.body.footprint();
            row.assign(&mut self.time,None);
            row.body.into_value()
''','''    pub(super) fn take_live_at(&mut self, i: usize) -> (Vec<u8>,usize) {
        visit!(&mut self.width, bank => {
            let mut row=bank.rows.get_bucket_entry(i).unwrap_or_else(|_| unreachable!("occupied bucket")).remove().0;
            let charge=row.body.footprint();
            bank.allocated -= charge;
            // Slots retain their capacity. Overflow deadlines also free an owned key.
            let keys=self.time.excess_keys;
            row.assign(&mut self.time,None);
            (row.body.into_value(), charge.allocated + (keys-self.time.excess_keys))
''')
edit('table.rs','let old = self.short.take_live_at(i);','let (old, _) = self.short.take_live_at(i);')
edit('table.rs','''    pub(super) fn take_live_at(&mut self, bucket: Bucket) -> Vec<u8> {
        match bucket {
            Bucket::Short(i) => self.short.take_live_at(i),
            Bucket::Heap(i) => self.heap.remove(i).body.data,
            Bucket::Long(i) => {
                let row = self.long.remove(i).body;
                let mut v = row.bytes.into_vec();
                v.truncate(row.value_len & !PACKED_NO_EVICT);
                v
''','''    /// Return the owner and the number of bytes no longer charged to the table.
    pub(super) fn take_live_at(&mut self, bucket: Bucket) -> (Vec<u8>,usize) {
        match bucket {
            Bucket::Short(i) => self.short.take_live_at(i),
            Bucket::Heap(i) => {
                let row=self.heap.remove(i).body;
                let charge=row.allocated_bytes();
                (row.data,charge)
            },
            Bucket::Long(i) => {
                let row = self.long.remove(i).body;
                let charge=row.allocated_bytes();
                (row.into_value(),charge)
''')
edit('transaction.rs','Some(table.take_live_at(b))','Some(table.take_live_at(b).0)')
edit('usage.rs','    pub(super) fn replace_compact(','''    /// Removal never shrinks a bank, access map or deadline directory.
    /// Use the physical owner's charge instead of inspecting all three banks twice.
    pub(super) fn take_live(mut self,bucket:super::table::Bucket,key:&[u8])->Vec<u8> {
        self.guard.touch(key);
        let (value,allocated_bytes)=self.guard.take_live_at(bucket);
        self.totals.publish(MemoryUsage {
            allocated_bytes,
            payload_bytes:key.len()+value.len(),
            keys:1,
            peak_bytes:0,
        },MemoryUsage::default());
        value
    }

    pub(super) fn replace_compact(''')
edit('mod.rs','''            let mut table = guard.track();
            table.touch(key);
            let value = table.take_live_at(bucket);
            self.note_search_catalog(key, None);
            drop(table);
''','''            let mut guard=guard;
            let value = guard.take_live(bucket,key);
            self.note_search_catalog(key, None);
            drop(guard);
''')
edit('usage.rs','fn take_live(mut self,','fn take_live(&mut self,')
