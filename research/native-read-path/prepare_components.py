#!/usr/bin/env python3
"""Prepare a separate component ELF. These arms are not engine rankings."""
from pathlib import Path
import sys

root = Path(sys.argv[1])
store = root / "src/store.rs"
s = store.read_text()
anchor = "    pub fn new() -> Self {\n        Self::with_capacity(0)\n    }"
assert s.count(anchor) == 1
s = s.replace(anchor, anchor + """

    #[doc(hidden)]
    #[inline]
    pub fn prepare_read_explicit<'a, Q>(&'a self, key: &'a Q) -> PreparedRead<'a, K, V, Q>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        let mut hasher = self.hash_builder.build_hasher();
        key.hash(&mut hasher);
        let hash = std::hash::Hasher::finish(&hasher);
        PreparedRead {
            shard: &self.shards[self.shard_for(hash)].0,
            query: key,
            hash,
        }
    }
""")
anchor = "    pub fn read_predicate_probe(&self) -> (usize, usize, bool) {"
assert s.count(anchor) == 1
store.write_text(s.replace(anchor, "    pub fn study_hash(&self) -> u64 { self.hash }\n\n    " + anchor.lstrip()))

bench = root / "acceptance/observer/native_read.rs"
s = bench.read_text()
s = s.replace("use kevy_embedded::{Config as KevyConfig, Store as Kevy};\n", "")
a = s.index("    let kevy = Kevy::open(")
b = s.index("    for (i, k)", a)
s = s[:a] + s[b:]
s = s.replace("        kevy.set(k, d.value(i, 0)).unwrap();\n", "")
s = s.replace("        kevy.get_with(k, |v| assert_eq!(v.unwrap(), d.value(i, 0)))\n            .unwrap();\n",
"""        let normal = nazo.prepare_read(k);
        let explicit = nazo.prepare_read_explicit(k);
        assert_eq!(normal.study_hash(), explicit.study_hash());
        explicit.read(|v| assert_eq!(v.unwrap().as_slice(), d.value(i, 0)));
""")
s = s.replace('    let watch = std::env::var("READ_WATCH").ok();',
"""    assert!(hit);
    let prepared = keys[..domain].iter().map(|k| nazo.prepare_read(k)).collect::<Vec<_>>();
    let watch = std::env::var("READ_WATCH").ok();""")
s = s.replace("        assert_eq!(native_read_base(&nazo, key), native_read_filter(&nazo, key));\n        println!(\"{}\", native_read_kevy(&kevy, key));",
"""        let v = native_read_base(&nazo, key);
        assert_eq!(v, native_read_explicit(&nazo, key));
        assert_eq!(v, native_read_prepared(&prepared[0]));
        println!("{v}");""")
s = s.replace("            let kevy = &kevy;\n", "            let prepared = &prepared;\n")
s = s.replace("nazo.prepare_read(&keys[i]).read_full_hash(", "nazo.prepare_read_explicit(&keys[i]).read(")
s = s.replace("                            kevy.get_with(&keys[i], |v| verify(v, d, i, hit)).unwrap()",
              "                            prepared[i].read(|v| verify(v.map(Vec::as_slice), d, i, hit))")
s = s.replace('(["nazo","filter","kevy"][engine])', '(["stock","explicit","prepared"][engine])')
s = s[:s.index('#[unsafe(no_mangle)]\n#[inline(never)]\npub fn native_read_filter')] + """
#[unsafe(no_mangle)]
#[inline(never)]
pub fn native_read_explicit(store: &Store<[u8;16], Vec<u8>>, key: &[u8;16]) -> u64 {
    store.prepare_read_explicit(key).read(|v| v.map_or(0, |v| fingerprint(v)))
}

#[unsafe(no_mangle)]
#[inline(never)]
pub fn native_read_prepared(prepared: &nazo_state::PreparedRead<'_, [u8;16], Vec<u8>, [u8;16]>) -> u64 {
    prepared.read(|v| v.map_or(0, |v| fingerprint(v)))
}
"""
bench.write_text(s)
