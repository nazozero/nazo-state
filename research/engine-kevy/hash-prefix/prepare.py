"""Add a standard-random-key control inside the same full public-API benchmark ELF."""
from pathlib import Path
import shutil
import sys
production,output=map(Path,sys.argv[1:])
output.mkdir()
bench=output/"bench"
shutil.copytree(production/"bench",bench,ignore=shutil.ignore_patterns("target"))
manifest=bench/"Cargo.toml"
s=manifest.read_text().replace('nazo-state = { path = "..",',f'nazo-state = {{ path = "{production.resolve()}",')
manifest.write_text(s)
e=bench/"closed/engines.rs"
s=e.read_text()
a,b=s.index("pub struct Nazo {"),s.index("pub struct Durable {")
alt=s[a:b].replace("Nazo","NazoPrefix").replace("Store<Key, Vec<u8>>","Store<Key, Vec<u8>, PrefixBuilder>").replace("Store<Key, i64>","Store<Key, i64, PrefixBuilder>")
alt=alt.replace("Store::with_shards(c.keys, c.shards)","Store::with_hasher_and_shards(c.keys, c.shards, PrefixBuilder::from_seed(std::collections::hash_map::RandomState::new()))")
e.write_text("use crate::prefix::PrefixBuilder;\n"+s[:b]+alt+s[b:])
shutil.copyfile(Path(__file__).with_name("prefix.rs"),bench/"closed/prefix.rs")
p=bench/"closed/main.rs"
s=p.read_text().replace("mod engines;","mod engines;\nmod prefix;")
k="            let b = engines::Nazo::new(c, d);"
assert s.count(k)==1
p.write_text(s.replace(k,'            if std::env::var("SHARD_LOCK").as_deref() == Ok("std") {\n'
'                let b = engines::NazoPrefix::new(c, d);\n                return Ok(execute(&b,d,c,ticks)?.0);\n            }\n'+k)
 .replace('    match c.engine.as_str() {\n        "nazo" if c.mode == "memory" => {', '    prefix::verify();\n    match c.engine.as_str() {\n        "nazo" if c.mode == "memory" => {'))
