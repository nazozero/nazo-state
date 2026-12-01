
// Out-of-band placement receipt for the #33 research harness.
impl<K: Eq + Hash, V, S: BuildHasher> Store<K, V, S> {
    pub fn research_lock_address(&self, key: &K) -> (usize, usize) {
        let shard = self.shard_for(self.hash_builder.hash_one(key));
        (shard, (&raw const self.shards[shard].0) as usize)
    }
}
