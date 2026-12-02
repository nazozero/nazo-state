#!/usr/bin/env python3
"""Adapt only the frozen acceptance harness for a one-vs-four WAL bound."""
from pathlib import Path
import sys

base = Path(sys.argv[1])
d = base / "acceptance/closed"
p = d / "engines.rs"
s = p.read_text()
start, end = s.index("pub struct Durable {"), s.index("pub struct Kevy {")
section = s[start:end]
section = section.replace("    store: DurableStore<Key, Vec<u8>>,", "    stores: Vec<DurableStore<Key, Vec<u8>>>,")
a, b = section.index("        let store = "), section.index("\n}\nimpl Worker")
section = section[:a] + '''        let count: usize = std::env::var("NAZO_BRIDGE_STORES")
            .map_err(err)?.parse().map_err(err)?;
        if (count != 1 && count != c.threads) || c.shards % count != 0 {
            return Err("expected one store or one store per worker".into());
        }
        let shards = c.shards / count;
        let stores = (0..count).map(|i| {
            DurableStore::open_with_shards(path.join(i.to_string()), shards).map_err(err)
        }).collect::<Result<Vec<_>>>()?;
        let result = Self { stores, shards };
        if initialize {
            for (i, k) in d.keys.iter().enumerate() {
                result.target(i).insert(*k, d.value(i, 0).to_vec()).map_err(err)?;
            }
        }
        Ok(result)
    }

    fn target(&self, key_index: usize) -> &DurableStore<Key, Vec<u8>> {
        &self.stores[key_index % self.stores.len()]
    }

    pub fn checkpoint(&self) -> Result<()> {
        for store in &self.stores {
            store.checkpoint().map_err(err)?;
        }
        Ok(())
    }

    pub fn wal_bytes(&self, path: &Path) -> Result<u64> {
        (0..self.stores.len()).map(|i| {
            std::fs::metadata(path.join(i.to_string()).join("state.wal"))
                .map(|m| m.len()).map_err(err)
        }).sum()
    }
''' + section[b:]
section = section.replace("            .store\n", "            .target(i)\n", 1)
section = section.replace("        self.store.sweep(self.shards).map_err(err)?;", """        for store in &self.stores {
            store.sweep(self.shards).map_err(err)?;
        }""")
section = section.replace("            .map(|k| {\n                self.store", "            .enumerate()\n            .map(|(i,k)| {\n                self.target(i)")
section = section.replace('"failure_contract":"Nazo native contract"', '"failure_contract":"Nazo native contract per store", "stores":self.stores.len(), "total_shards":self.shards*self.stores.len()')
p.write_text(s[:start] + section + s[end:])

p = d / "main.rs"
s = p.read_text()
i = s.index("                    // Batch clock checking")
j = s.index("                    let i =", i)
s = s[:i] + '''                    if iterations >= if timed { 1024 } else { 128 }
                        || stop.load(Ordering::Relaxed)
                    {
                        break;
                    }
''' + s[j:]
s = s.replace("let deadline = started + Duration::from_secs_f64(seconds);", "let _ = seconds;")
s = s.replace(
'''            let b = engines::Durable::open(c, d, path, false)?;
            result["clean_reopen_oracle"] = verify(&b, d, c, &delta)?;
            Ok(result)
''',
'''            let start = Instant::now();
            let cpu = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
            let b = engines::Durable::open(c, d, path, false)?;
            result["reopen_ns"] = json!(start.elapsed().as_nanos() as u64);
            result["reopen_cpu_ns"] = json!(cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID)-cpu);
            result["clean_reopen_oracle"] = verify(&b, d, c, &delta)?;
            result["wal_bytes"] = json!(b.wal_bytes(path)?);
            let start = Instant::now();
            let cpu = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
            b.checkpoint()?;
            result["checkpoint_ns"] = json!(start.elapsed().as_nanos() as u64);
            result["checkpoint_cpu_ns"] = json!(cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID)-cpu);
            result["checkpoint_bytes"] = json!(b.wal_bytes(path)?);
            drop(b);
            let b = engines::Durable::open(c, d, path, false)?;
            result["checkpoint_oracle"] = verify(&b, d, c, &delta)?;
            Ok(result)
''')
assert s.count('result["checkpoint_oracle"]') == 1
p.write_text(s)
