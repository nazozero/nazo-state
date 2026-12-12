from pathlib import Path
p=Path('src/byte_memory/mod.rs')
s=p.read_text()
old='''        let mut table = self.shards[self.shard_id(h)].table.write();
        let Some((bucket, entry)) = table.locate(h, key, Instant::now) else {'''
i=s.index("    pub fn try_take")
j=s.index("    pub fn set(",i)
assert s[i:j].count(old)==1
s=s[:i]+s[i:j].replace(old,'''        let guard = self.shards[self.shard_id(h)].table.prepare();
        self.take_locked(h,key,guard,validate)
    }

    /// Defer to the indexed transaction before touching the key if Search
    /// was activated. Catalog admission is checked under the source guard.
    pub(crate) fn take_unindexed<E>(&self,key:&[u8],validate:impl FnOnce(&[u8])->Result<(),E>)->Option<Result<Option<Vec<u8>>, E>>{
        let h=self.hash.hash_bytes(key);
        let guard=self.shards[self.shard_id(h)].table.prepare();
        #[cfg(feature="search")]
        let indexed = self.search.generation() != 0;
        #[cfg(not(feature="search"))]
        let indexed = self.opaque_search_catalog();
        if indexed || Self::search_metadata_key(key) {return None;}
        Some(self.take_locked(h,key,guard,validate))
    }

    #[inline]
    fn take_locked<E>(&self,h:u64,key:&[u8],guard:usage::Prepared<'_>, validate:impl FnOnce(&[u8])->Result<(),E>) -> Result<Option<Vec<u8>>, E>{
        let Some((bucket,entry))=guard.locate_update(h,key) else {''').replace('            validate(entry.value)?;', '            validate(entry.value)?;\n            let mut table = guard.track();').replace('        table.touch(key);\n        let expired', '        let mut table=guard.track();\n        table.touch(key);\n        let expired')+s[j:]
p.write_text(s)
p=Path('src/native/string.rs')
s=p.read_text()
i=s.index('        self.edit(key, |old| match old {')
j=s.index('\n    }',i)
old=s[i:j]
s=s[:i]+'''        self.0.native_take_string(key)'''+s[j:]
i=s.index('impl<B: NativeBackend> Native<B>')
s=s[:i]+'''pub(super) fn indexed_getdel<B: NativeBackend+?Sized>(backend:&B,key:&[u8])->io::Result<Option<Vec<u8>>> {
'''+old.replace('self.edit(', 'Native::new(backend).edit(')+'''
}

'''+s[i:]
p.write_text(s)
p=Path('src/native/mod.rs')
s=p.read_text()
mark='    fn native_put(&self, key: &[u8], value: &[u8]) -> io::Result<()> {'
i=s.index(mark)
s=s[:i]+'''    /// Transfer the string when the physical owner can release its bytes.
    #[doc(hidden)]
    fn native_take_string(&self,key:&[u8])->io::Result<Option<Vec<u8>>> {
        string::indexed_getdel(self,key)
    }
'''+s[i:]
i=s.index(mark,s.index('macro_rules! forward_backend'))-8
s=s[:i]+'''            fn native_take_string(&self,key:&[u8])->io::Result<Option<Vec<u8>>> {
                (**self).native_take_string(key)
            }
'''+s[i:]
i=s.index(mark,s.index('impl NativeBackend for ByteStore'))
s=s[:i]+'''    fn native_take_string(&self,key:&[u8])->io::Result<Option<Vec<u8>>> {
        let Some(result)=self.take_unindexed(key, |v| decode_string(v).map(|_| ())) else {
            return string::indexed_getdel(self,key);
        };
        let mut bytes=result?;
        if let Some(v)=&mut bytes && v.first()==Some(&ESC) {
            // Validation under the original guard established the escaped prefix.
            v.remove(0);
        }
        Ok(bytes)
    }
'''+s[i:]
p.write_text(s)
