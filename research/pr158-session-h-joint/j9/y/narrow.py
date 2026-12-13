"""Two isolated owner-side controls. Original access, retirement and receipt ordering."""
from pathlib import Path
import sys
arm=sys.argv[1]
root=Path(arm)/'src/byte_memory'
def patch(name,*edits):
    p=root/(name+'.rs')
    v=p.read_text()
    for a,b,n in edits:
        assert v.count(a)==n,(p,a,v.count(a))
        v=v.replace(a,b)
    p.write_bytes(v.encode())
if arm=='narrow':
    patch('table/compact',
          ('    pub(super) fn memory_usage(&self) -> super::super::MemoryUsage {',
          '''    pub(super) fn removed_extent(&self) -> (super::Footprint, usize) {
        visit!(&self.width,bank=>{
            let mut bytes = bank.allocated;
            bytes.allocated += self.time.excess_keys;
            (bytes, bank.rows.len())
        })
    }
    pub(super) fn memory_usage(&self) -> super::super::MemoryUsage {''',1))
    patch('table',('    pub(super) fn memory_usage(&self) -> super::MemoryUsage {',
        '''    // A single take retains table capacity, access words and deadline
    // storage. Only resident bodies and keys in the overflow directory leave.
    pub(super) fn removed_extent(&self) -> super::MemoryUsage {
        let (short, n) = self.short.removed_extent();
        let value = short + self.heap.allocated + self.long.allocated;
        super::MemoryUsage {
            allocated_bytes: value.allocated,
            payload_bytes: value.payload,
            keys: n + self.heap.rows.len() + self.long.rows.len(),
            peak_bytes: 0,
        }
    }
    pub(super) fn memory_usage(&self) -> super::MemoryUsage {''',1))
    patch('usage',('    pub(super) fn prepare(&self) -> Prepared<\'_> {',
        '''    pub(super) fn for_removal(&self) -> TableWrite<'_, true> {
        let guard=self.inner.write();
        let before=guard.removed_extent();
        TableWrite { guard, totals: &self.totals, before }
    }
    pub(super) fn prepare(&self) -> Prepared<'_> {''',1),
        ("pub(crate) struct TableWrite<'a> {","pub(crate) struct TableWrite<'a, const REMOVE: bool = false> {",1),
        *[(f"impl {t} for TableWrite<'_> {{",f"impl<const REMOVE:bool> {t} for TableWrite<'_,REMOVE> {{",1) for t in ('Deref','DerefMut','Drop')],
        ('self.totals.publish(self.before, self.guard.memory_usage());',
          'let after=if REMOVE {self.guard.removed_extent()}else{self.guard.memory_usage()};self.totals.publish(self.before,after);',1))
    base='let mut table = self.shards[self.shard_id(h)].table.write();\n        '
    patch('mod',*[(base+tail,base.replace('.write()', '.for_removal()')+tail,1) for tail in
               ('let (value, retired) = table.take(h, key);','let Some((bucket, entry)) = table.locate(h, key, Instant::now) else {\n            return Ok(None);')])
elif arm=='debit':
    patch('table',('pub(crate) struct Footprint {\n    allocated: usize,\n    payload: usize,',
        'pub(crate) struct Footprint {\n    pub(super) allocated: usize,\n    pub(super) payload: usize,',1),
        ('fn remove_key(&mut self, hash: u64, key: &[u8])','fn remove_key(&mut self, hash: u64, key: &[u8], removed:&mut Option<Footprint>)',1),
        ('self.allocated -= entry.get().body.footprint();\n        Some(entry.remove().0)',
        '''let bytes = entry.get().body.footprint();
        self.allocated -= bytes;
        let row = entry.remove().0;
        *removed = Some(bytes);
        Some(row)''',1),
        ('pub(super) fn take(&mut self, h: u64, key: &[u8])','pub(super) fn take(&mut self, h: u64, key: &[u8], removed:&mut Option<Footprint>)',1),
        ('.remove_key(h, key)', '.remove_key(h, key, removed)',2),
        ('self.short.take_key(h, key)', 'self.short.take_key(h, key, removed)',1))
    patch('table/compact',
        ('fn take_key(&mut self, h: u64, key: &[u8], time: &mut Deadlines)',
         'fn take_key(&mut self, h: u64, key: &[u8], time: &mut Deadlines, removed:&mut Option<super::Footprint>)',1),
        ('self.allocated -= entry.get().body.footprint();\n        Some(Self::take_item(entry.remove().0, time))',
        '''let mut bytes=entry.get().body.footprint();
        self.allocated -= bytes;
        let item=entry.remove().0;
        // The overflow map retains its buckets but releases this key.
        if item.body.stored_deadline()==BY_KEY {bytes.allocated+=key.len()}
        *removed=Some(bytes);
        Some(Self::take_item(item, time))''',1),
        ('pub(super) fn take_key(&mut self, h: u64, key: &[u8])',
         'pub(super) fn take_key(&mut self, h: u64, key: &[u8], removed:&mut Option<super::Footprint>)',1),
        ('b.take_key(h, key, &mut self.time)','b.take_key(h, key, &mut self.time, removed)',1),
        ('compact.take_key(hash.hash_bytes(&keys[1023]), &keys[1023]),','compact.take_key(hash.hash_bytes(&keys[1023]), &keys[1023], &mut None),',1))
    patch('tests',('t.take(h, a).0','t.take(h, a, &mut None).0',1))
    patch('mod',('''let mut table = self.shards[self.shard_id(h)].table.write();
        let (value, retired) = table.take(h, key);
        self.note_search_catalog(key, None);
        drop(table);''',
        '''let (value,retired)=self.shards[self.shard_id(h)].table.prepare().take(self,h,key);''',1))
    patch('usage',("impl<'a> Prepared<'a> {",'''// Consume the actual removed footprint, including an expired row.
struct Retired<'a> {
    totals: &'a Totals,
    removed: Option<super::table::Footprint>,
}
impl Drop for Retired<'_> {
    fn drop(&mut self) {
        if let Some(bytes)=self.removed {
            let before=MemoryUsage {allocated_bytes:bytes.allocated,payload_bytes:bytes.payload,keys:1,peak_bytes:0};
            self.totals.publish(before,MemoryUsage::default());
        }
    }
}
impl<'a> Prepared<'a> {
    pub(super) fn take(mut self,store:&super::ByteStore,h:u64,key:&[u8]) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
        let mut change=Retired{totals:self.totals,removed:None};
        let old=self.guard.take(h,key,&mut change.removed);
        store.note_search_catalog(key,None);
        old
    }''',1))
else: raise ValueError(arm)
