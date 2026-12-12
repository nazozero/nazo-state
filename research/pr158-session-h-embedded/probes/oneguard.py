from pathlib import Path
p=Path("src/byte_memory/mod.rs")
s=p.read_text()
i=s.index('    fn store_bytes(')
j=s.index('    /// Replay a validated',i)
z='''    #[inline]
    fn prepare_write(&self,key:&[u8])->(u64,usage::Prepared<'_>){
        let (h,id)=self.write_route(key);
        (h,self.shards[id].table.prepare())
    }

    fn store_bytes(&self, key: &[u8], val: &[u8], at: Option<Instant>) {
        self.store_prepared(self.prepare_write(key),key,val,at);
    }

    /// Recheck search admission while holding the source guard. A subscriber
    /// needs the observed update, not a second routing and lock acquisition.
    pub(crate) fn try_native_put(&self, key: &[u8], val: &[u8]) -> bool {
        #[cfg(feature = "search")]
        if self.search.generation() != 0 {
            return false;
        }
        let pending = self.prepare_write(key);
        #[cfg(feature = "search")]
        if self.search.generation() != 0 {
            return false;
        }
        #[cfg(not(feature = "search"))]
        if self.opaque_search_catalog() {
            return false;
        }
        let note = || {
            if crate::native::has_subexpiry(val) {
                self.note_subexpiry(key)
            }
        };
        #[cfg(feature="search")]
        if pending.1.needs_write_observation() {
            self.update_prepared(pending,key,|_,expired|{
                if expired {let _=self.lazy_expiry_enabled();}
                note();
                (Change::set(val),())
            },table::Heap::replace_value,Table::put);
            return true;
        }
        note();
        self.store_prepared(pending,key,val,None);
        true
    }
'''
s=s[:i]+z+s[j:]
s=s.replace('self.update_observed_using(key, f, table::Heap::replace_value, Table::put)','Ok(self.update_prepared(self.prepare_write(key), key, f, table::Heap::replace_value, Table::put))')
s=s.replace('self.update_observed_using(key, |entry, _| f(entry), replace_heap, put)','Ok(self.update_prepared(self.prepare_write(key),key, |entry, _| f(entry),replace_heap,put))')
i=s.index('        self.update_observed_using(')
j=s.index('    fn update_using',i)
s=s[:i]+s[i:j].replace('self.update_observed_using(', 'Ok(self.update_prepared(self.prepare_write(key),').replace('        )\n    }','        ))\n    }')+s[j:]
i=s.index('    fn update_observed_using')
j=s.index('    pub(crate) fn edit_field',i)
part=s[i:j].replace('fn update_observed_using','fn update_prepared').replace('        &self,\n','        &self,\n        (h,guard):(u64,usage::Prepared<\'_>),\n')
part=part.replace(') -> io::Result<R> {\n        let h = self.hash.hash_bytes(key);',') -> R {').replace('        let guard = s.table.prepare();\n','').replace('Ok(out)','out')
s=s[:i]+part+s[j:]
assert 'update_observed_using' not in s
p.write_text(s)
p=Path("src/byte_memory/usage.rs");s=p.read_text()
i=s.index('    pub(super) fn store_if')
j=s.index('        // Metadata and',i)
s=s[:i]+'''    pub(super) fn store_prepared(
        &self,
        (h,mut pending):(u64,Prepared<'_>),
        key: &[u8],
        val: &[u8],
        at: Option<std::time::Instant>,
    ) {
        let s = &self.shards[self.shard_id(h)];
'''+s[j:]
i=s.index('    pub(super) fn store_prepared')
s=s[:i]+s[i:].replace('return true;', 'return;').replace('        true\n    }','    }')
p.write_text(s)
