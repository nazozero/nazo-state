from pathlib import Path
p=Path('src/byte_memory/mod.rs')
s=p.read_text()
i=s.index('    pub fn try_take')
j=s.index('    pub fn set(',i)
s=s[:i]+s[i:j].replace('''        let h = self.hash.hash_bytes(key);
        let guard = self.shards[self.shard_id(h)].table.prepare();''','''        let (h,guard)=self.prepare_write(key);''').replace('''        let h=self.hash.hash_bytes(key);
        let guard=self.shards[self.shard_id(h)].table.prepare();''','''        let (h,guard)=self.prepare_write(key);''')+s[j:]
s=s.replace('    #[cfg(feature="search")]\n    #[inline(never)]\n    fn put_observed','''    // Keep observed mutation and callback state out of the unobserved frame.
    // Paused expiration can resume when the predecessor is observed expired.
    #[cfg(feature="search")]
    #[inline(never)]
    fn put_observed''')
p.write_text(s)
p=Path('src/byte_memory/usage.rs')
s=p.read_text().replace('    #[inline]\n    pub(super) fn store_bytes_if', '''    // Native admission is specialized at compile time. Recheck Search under
    // the original source guard before any observation or expiry scheduling.
    #[inline]
    pub(super) fn store_bytes_if''')
p.write_text(s)
