from pathlib import Path
p=Path('source/src/byte_memory/mod.rs');s=p.read_text();a=s.index('        if !t.expire_if(');b=s.index('        self.note(shard, at);',a);s=s[:a]+'''        let Some(i)=t.find(hash,key) else{return Ok(false)};
        let Some(old)=t.entry(i,Instant::now) else{return Ok(false)};
        if !accept(old.expires_at) {return Ok(false)}
        t.set_expiry(i,at);
'''+s[b:];p.write_text(s)
p=Path('source/src/byte_memory/table.rs');s=p.read_text();at=s.index('    pub(super) fn expire_if');s=s[:at]+'''    pub(super) fn set_expiry(&mut self,b:Bucket,at:Option<Instant>) {
        match b {Bucket::Short(i)=>self.short.set_expiry(i,at),Bucket::Long(i)=>self.long.rows.get_bucket_mut(i).unwrap().expires_at=at,Bucket::Heap(i)=>self.heap.rows.get_bucket_mut(i).unwrap().expires_at=at}
    }
'''+s[at:];p.write_text(s)
p=Path('source/src/byte_memory/table/compact.rs');s=p.read_text();at=s.index('    pub(super) fn expire_if');s=s[:at]+'''    pub(super) fn set_expiry(&mut self,i:usize,at:Option<Instant>) {
        visit!(&mut self.width, bank => {bank.set_expiry(i,at,&mut self.time)})
    }
'''+s[at:];p.write_text(s)

p=Path('source/src/byte_memory/table/compact.rs');s=p.read_text();at=s.index('    fn expire_if');p.write_text(s[:at]+'    fn set_expiry(&mut self,i:usize,at:Option<Instant>,time:&mut Deadlines){let row=self.rows.get_bucket_mut(i).unwrap().borrow_mut();time.assign(&mut row.deadline,row.body.key(),at)}\n'+s[at:])
