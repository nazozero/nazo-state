from pathlib import Path
p=Path('src/byte_memory/mod.rs')
s=p.read_text()
i=s.index('        let (h,guard)=self.prepare_write(key);',s.index('    pub(crate) fn take_unindexed'))
j=s.index('        Some(self.take_locked',i)
s=s[:i]+'''        let indexed=||{
            #[cfg(feature="search")]
            { self.search.generation()!=0 }
            #[cfg(not(feature="search"))]
            { self.opaque_search_catalog() }
        };
        if indexed() || Self::search_metadata_key(key) {return None;}
        let (h,guard)=self.prepare_write(key);
        if indexed() {return None;}
'''+s[j:]
p.write_text(s)
