#!/usr/bin/env python3
"""Add an observation-only method to a disposable source tree."""
from pathlib import Path
src=Path('src/store.rs')
s=src.read_text()
anchor='    pub fn shard_count(&self) -> usize {'
assert s.count(anchor)==1
insert='''    #[cfg(del_lifecycle_probe)]
    pub fn del_lifecycle_shape(&self) -> ([[usize; 3]; 64], usize, usize) {
        assert_eq!(self.shards.len(), 64);
        let rows = std::array::from_fn(|i| {
            let shard = self.shards[i].0.read();
            [shard.entries.len(), shard.entries.capacity(), shard.entries.allocation_size()]
        });
        (rows, std::mem::size_of::<Record<K,V>>(), std::mem::size_of_val(&*self.shards))
    }

'''
src.write_text(s.replace(anchor,insert+anchor))

