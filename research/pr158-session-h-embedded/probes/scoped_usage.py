from pathlib import Path
root=Path("src/byte_memory")
p=root/"table/compact.rs"
s=p.read_text()
i=s.index('    pub(super) fn memory_usage(&self)')
s=s[:i]+'''    pub(super) fn row_usage(&self) -> (super::Footprint,usize) {
        visit!(&self.width, bank => {
            let mut fp=bank.allocated;
            // Only the excess key leaves storage when a deadline is removed.
            fp.allocated+=self.time.excess_keys;
            (fp,bank.rows.len())
        })
    }
    pub(super) fn reserved(&self,k:&[u8],v:&[u8])->bool {
        self.fits(k,v) && visit!(&self.width,bank=>bank.rows.len()<bank.rows.capacity())
    }
'''+s[i:]
p.write_text(s)
p=root/"table.rs"
s=p.read_text()
i=s.index('    pub(super) fn memory_usage(&self)')
s=s[:i]+'''    pub(super) fn reserved(&self,k:&[u8],v:&[u8])->bool {
        k.len()<=SHORT_KEY && self.short.reserved(k,v)
    }
    /// Deltas on rows only. Neither deletion nor a reserved insertion
    /// changes bucket, access directory or deadline array capacity.
    pub(super) fn row_usage(&self) -> super::MemoryUsage {
        let (short, count)=self.short.row_usage();
        let fp=short+self.heap.allocated+self.long.allocated;
        super::MemoryUsage{
            allocated_bytes:fp.allocated,
            payload_bytes:fp.payload,
            keys:count+self.heap.rows.len()+self.long.rows.len(),
            peak_bytes:0,
        }
    }
'''+s[i:]
p.write_text(s)
p=root/'usage.rs'
s=p.read_text().replace('''        let before = self.guard.memory_usage();
        TableWrite {''','''        self.tracked::<false>()
    }
    pub(super) fn rows(self) -> TableWrite<'a,true> {
        self.tracked::<true>()
    }
    fn tracked<const ROWS:bool>(self) -> TableWrite<'a,ROWS> {
        let before = if ROWS {self.guard.row_usage()} else {self.guard.memory_usage()};
        TableWrite {''')
s=s.replace("pub(crate) struct TableWrite<'a> {","pub(crate) struct TableWrite<'a,const ROWS:bool=false> {")
for a in ('Deref','DerefMut','Drop'):
    s=s.replace("impl "+a+" for TableWrite<'_>","impl<const ROWS:bool> "+a+" for TableWrite<'_,ROWS>")
s=s.replace('self.totals.publish(self.before, self.guard.memory_usage());','''let after=if ROWS{self.guard.row_usage()}else{self.guard.memory_usage()};
        self.totals.publish(self.before,after);''')
s=s.replace('        let mut t = pending.track();','''        if let Some(None)=found && at.is_none() && pending.reserved(key,val) {
            pending.rows().put(&self.hash,h,None,key,val,None);
            return true;
        }
        let mut t = pending.track();''')
p.write_text(s)
p=root/"mod.rs"
s=p.read_text()
i=s.index('    pub fn take(&self,')
j=s.index('    pub fn set(&self,',i)
assert s[i:j].count('.table.write()')==2
s=s[:i]+s[i:j].replace('.table.write()', '.table.prepare().rows()')+s[j:]
old='''                let mut t = guard.track();
                if index.is_some() {
                    t.touch(key);
                }
                let retired = index.and_then(|i| t.remove(i));
                (t, None, retired)'''
assert s.count(old)==1
s=s.replace(old,'''                let mut t=guard.rows();
                if index.is_some() {
                    t.touch(key);
                }
                let retired=index.and_then(|i|t.remove(i));
                self.note_search_post_image(&t,h,key);
                drop(t);
                drop(retired);
                return Ok(out);''')
p.write_text(s)
