#!/usr/bin/env python3
"""Adapt the frozen observer using the existing workload, validation and clocks."""
from pathlib import Path
import sys

root = Path(sys.argv[1])
store = root / "src/store.rs"
s = store.read_text()
anchor = "        read(entry.filter(|e| e.live()).map(|e| &e.value))\n    }\n}"
assert s.count(anchor) == 1
store.write_text(s.replace(anchor, anchor[:-1] + """
    #[doc(hidden)]
    #[inline]
    pub fn read_full_hash<R>(&self, read: impl FnOnce(Option<&V>) -> R) -> R {
        let table = self.shard.read();
        let entry = table.entries.find(self.hash, |e| {
            e.hash == self.hash && e.key.borrow() == self.query
        });
        read(entry.filter(|e| e.live()).map(|e| &e.value))
    }

    #[doc(hidden)]
    pub fn read_predicate_probe(&self) -> (usize, usize, bool) {
        let table = self.shard.read();
        let (mut candidates, mut hash_matches) = (0, 0);
        let found = table.entries.find(self.hash, |e| {
            candidates += 1;
            hash_matches += usize::from(e.hash == self.hash);
            e.key.borrow() == self.query
        }).is_some();
        (candidates, hash_matches, found)
    }
}"""))

original = (root / "acceptance/observer/main.rs").read_text()
s = original.replace("Data, Rng, checked_value", "Data, Rng, Work, fingerprint")
s = s.replace("4_194_304", "2_097_152")
s = s.replace("rep < 4 && cpus.len() == 4", "rep < 6 && (cpus.len() == 1 || cpus.len() == 4)")
a = s.index("    let mut phases = Vec::new();")
b = s.index("    let barrier =", a)
s = s[:a] + """
    let domain: usize = std::env::var("READ_DOMAIN").ok().map(|n| n.parse().unwrap()).unwrap_or(c.keys);
    assert!(domain > 0 && domain <= c.keys);
    let hit = c.workload == Work::Read;
    let keys = if hit { &d.keys } else { &d.absent };
    let watch = std::env::var("READ_WATCH").ok();
    if watch.as_deref() == Some("probe") {
        let (candidates, matching_hashes, finds) = keys[..domain].iter().fold((0, 0, 0), |a, k| {
            let (b, h, found) = nazo.prepare_read(k).read_predicate_probe();
            (a.0 + b, a.1 + h, a.2 + usize::from(found))
        });
        assert_eq!(finds, if hit { domain } else { 0 });
        println!("{}", serde_json::json!({"candidates":candidates,"matching_hashes":matching_hashes,
            "keys":c.keys,"domain":domain,"finds":finds,"block":rep, "hit":hit}));
        return;
    }
    if watch.as_deref() == Some("asm") {
        let key = black_box(&keys[0]);
        assert_eq!(native_read_base(&nazo, key), native_read_filter(&nazo, key));
        println!("{}", native_read_kevy(&kevy, key));
        return;
    }
    let perm = [[0,1,2], [1,2,0], [2,0,1], [2,1,0], [1,0,2], [0,2,1]][rep];
    let mut phases = Vec::new();
    for mode in if rep % 2 == 0 { [0, 2] } else { [2, 0] } {
        for engine in perm {
            phases.push((engine, mode));
        }
    }
""" + s[b:]
a = s.index("                let mut rng =")
b = s.index("                let mut h = hist();", a)
s = s[:a] + """                let mut rng = Rng::new(seed);
                let expected = if hit {
                    (0..OPS).fold(0u64, |a, _| {
                        a.wrapping_add(d.fingerprints[rng.next() as usize % domain][0])
                    })
                } else { 0 };
""" + s[b:]
a = s.index("                    let sum = if engine")
b = s.index("                    let worker_ns =", a)
s = s[:a] + """                    let sum = match engine {
                        0 => phase(mode, seed, domain, &mut h, &mut role, |i| {
                            nazo.read(&keys[i], |v| verify(v.map(Vec::as_slice), d, i, hit))
                        }),
                        1 => phase(mode, seed, domain, &mut h, &mut role, |i| {
                            nazo.prepare_read(&keys[i]).read_full_hash(|v| verify(v.map(Vec::as_slice), d, i, hit))
                        }),
                        2 => phase(mode, seed, domain, &mut h, &mut role, |i| {
                            kevy.get_with(&keys[i], |v| verify(v, d, i, hit)).unwrap()
                        }),
                        _ => unreachable!(),
                    };
""" + s[b:]
s = s.replace('(["nazo","kevy"][engine])', '(["nazo","filter","kevy"][engine])')
s = s.replace('"ops":OPS*cpus.len(),', '"ops":OPS*cpus.len(),"workers":cpus.len(),"keys":c.keys,"domain":domain,"hit":hit,"payload":c.payload,')
s = "\n".join(line for line in s.split("\n") if '"recorded_buckets"' not in line)
s += """
#[inline]
fn verify(v: Option<&[u8]>, d: &Data, i: usize, hit: bool) -> u64 {
    if hit {
        let actual = fingerprint(v.expect("present key"));
        assert_eq!(actual, d.fingerprints[i][0]);
        actual
    } else {
        assert!(v.is_none());
        0
    }
}

#[unsafe(no_mangle)]
#[inline(never)]
pub fn native_read_base(store: &Store<[u8;16], Vec<u8>>, key: &[u8;16]) -> u64 {
    store.read(key, |v| v.map_or(0, |v| fingerprint(v)))
}

#[unsafe(no_mangle)]
#[inline(never)]
pub fn native_read_filter(store: &Store<[u8;16], Vec<u8>>, key: &[u8;16]) -> u64 {
    store.prepare_read(key).read_full_hash(|v| v.map_or(0, |v| fingerprint(v)))
}

#[unsafe(no_mangle)]
#[inline(never)]
pub fn native_read_kevy(store: &Kevy, key: &[u8;16]) -> u64 {
    store.get_with(key, |v| v.map_or(0, fingerprint)).unwrap()
}
"""
(root / "acceptance/observer/native_read.rs").write_text(s)
with (root / "acceptance/Cargo.toml").open("a") as f:
    f.write('\n[[bin]]\nname = "native-read"\npath = "observer/native_read.rs"\n')
