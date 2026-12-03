"""Select the already-public trusted-input hasher at instance construction."""
from pathlib import Path
import sys
p=Path(sys.argv[1]); code=p/"panel.rs"
s=code.read_text()
for old,new in [
    ("Memory(Store<Key, T>)","Memory(Store<Key, T, foldhash::fast::RandomState>)"),
    ("Store::with_shards(0, c.shards)","Store::with_hasher_and_shards(0, c.shards, foldhash::fast::RandomState::default())"),
]:
    assert s.count(old)==1
    s=s.replace(old,new)
code.write_text(s)
f=p/"Cargo.toml"
f.write_text(f.read_text().replace("[dependencies]","[dependencies]\nfoldhash = \"=0.2.0\""))
