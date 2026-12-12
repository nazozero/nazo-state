from pathlib import Path
p=Path('src/byte_memory/mod.rs')
s=p.read_text()
i=s.index('    fn store_bytes(')
j=s.index('    #[cfg(feature="search")]\n    #[inline(never)]\n    fn put_observed',i)
s=s[:i]+'''    fn store_bytes(&self,key:&[u8],val:&[u8],at:Option<Instant>){
        self.store_bytes_if::<false>(key,val,at);
    }

    pub(crate) fn try_native_put(&self,key:&[u8],val:&[u8])->bool{
        #[cfg(feature="search")]
        if self.search.generation()!=0 { return false; }
        self.store_bytes_if::<true>(key,val,None)
    }
'''+s[j:]
p.write_text(s)
p=Path('src/byte_memory/usage.rs')
s=p.read_text();i=s.index('    pub(super) fn store_prepared')
j=s.index('        // Metadata and',i)
s=s[:i]+'''    pub(super) fn store_bytes_if<const NATIVE:bool>(
        &self,key:&[u8],val:&[u8],at:Option<std::time::Instant>,
    ) -> bool {
        let (h,id)=self.write_route(key);
        let s=&self.shards[id];
        let mut pending=s.table.prepare();
        let observed=pending.needs_write_observation();
        if NATIVE {
            #[cfg(feature="search")]
            {
                if self.search.generation()!=0 {return false;}
                if observed {
                    self.put_observed((h,pending),key,val);
                    return true;
                }
            }
            #[cfg(not(feature="search"))]
            if self.opaque_search_catalog() {return false;}
            if crate::native::has_subexpiry(val) {self.note_subexpiry(key)}
        }
'''+s[j:].replace('if !pending.needs_write_observation()', 'if !observed').replace('return;', 'return true;').replace('        drop(retired);\n    }','        drop(retired);\n        true\n    }')
p.write_text(s)
