from pathlib import Path
import sys
p=Path(sys.argv[1])/'src/durable/delta.rs';s=p.read_text()
for x,y in [('use std::collections::{HashSet, hash_map::RandomState};','use std::collections::HashSet;'),('use std::hash::BuildHasher;\n',''),('    hash: RandomState,\n',''),('            hash: RandomState::new(),\n',''),('(self.hash.hash_one(key) as usize) & (self.dirty.len() - 1)','self.store.inner.hash_route(key).1')]:
 assert s.count(x)==1,(x,s.count(x));s=s.replace(x,y)
p.write_text(s)
