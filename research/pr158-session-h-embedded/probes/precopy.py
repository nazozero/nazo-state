from pathlib import Path
p=Path('src/byte_memory/table/compact.rs')
s=p.read_text();i=s.index('    pub(super) fn take_live_at')
s=s[:i]+'''    pub(super) fn inline_at(&self,i:usize)->bool{
        visit!(&self.width, bank => bank.rows.get_bucket(i).unwrap().body.allocated_bytes()==0)
    }
'''+s[i:];p.write_text(s)
p=Path('src/byte_memory/table.rs');s=p.read_text();i=s.index('    pub(super) fn take_live_at')
s=s[:i]+'''    pub(super) fn inline_at(&self,bucket:Bucket)->bool {
        matches!(bucket,Bucket::Short(i) if self.short.inline_at(i))
    }
'''+s[i:];p.write_text(s)
p=Path('src/byte_memory/mod.rs');s=p.read_text();i=s.index('            validate(entry.value)?;');j=s.index('            self.note_search_catalog(key, None);',i)
s=s[:i]+'''            validate(entry.value)?;
            // Inline storage cannot be transferred. Copy it directly from the
            // live borrow instead of relocating the enclosing row first.
            let inline = guard.inline_at(bucket).then(|| entry.value.to_vec());
            let mut table=guard.track();
            table.touch(key);
            let value=match inline{
                Some(v)=>{table.remove(bucket);v}
                None=>table.take_live_at(bucket),
            };
'''+s[j:];p.write_text(s)
