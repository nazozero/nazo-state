from pathlib import Path
p=Path('src/byte_memory/mod.rs')
s=p.read_text()
i=s.index('        let note = || {',s.index('pub(crate) fn try_native_put'))
j=s.index('    /// Replay a validated',i)
s=s[:i]+'''        #[cfg(feature="search")]
        if pending.1.needs_write_observation() {
            self.put_observed(pending,key,val);
            return true;
        }
        if crate::native::has_subexpiry(val) {
            self.note_subexpiry(key)
        }
        self.store_prepared(pending,key,val,None);
        true
    }

    #[cfg(feature="search")]
    #[inline(never)]
    fn put_observed(&self,pending:(u64,usage::Prepared<'_>),key:&[u8],val:&[u8]){
        self.update_prepared(pending,key,|_,expired|{
            if expired {let _=self.lazy_expiry_enabled();}
            if crate::native::has_subexpiry(val) {self.note_subexpiry(key)}
            (Change::set(val),())
        },table::Heap::replace_value,Table::put);
    }
'''+s[j:]
p.write_text(s)
