"""Generate a research-only service from the exact baseline; never edit production."""
from pathlib import Path
import shutil
root=Path(__file__).resolve().parents[2]
dest=Path(__file__).resolve().parent/'service'
dest.mkdir(exist_ok=True)
shutil.copytree(root/'crates/nazo-state-server/src',dest/'src',dirs_exist_ok=True)
engine=dest/'src/engine.rs'
s=engine.read_text()
assert s.count('pub type Memory = Store<Vec<u8>, Vec<u8>>;')==1
s=s.replace('pub type Memory = Store<Vec<u8>, Vec<u8>>;','pub type Memory<S = std::collections::hash_map::RandomState> = Store<Vec<u8>, Vec<u8>, S>;')
s=s.replace('impl Engine for Memory {','impl<S: std::hash::BuildHasher> Engine for Memory<S> {')
engine.write_text(s)
main=dest/'src/main.rs';s=main.read_text()
old='None => reactor::serve(socket, Memory::with_shards(0, 64), clients)?, '
old=old.rstrip()
assert s.count(old)==1
s=s.replace(old,'''None => {
            if std::env::var("HASH_RESEARCH").as_deref() == Ok("fold") {
                reactor::serve(socket, Memory::with_hasher_and_shards(0, 64, foldhash::fast::RandomState::default()), clients)?;
            } else {
                reactor::serve(socket, Memory::with_shards(0, 64), clients)?;
            }
        },''')
main.write_text(s)
(dest/'Cargo.toml').write_text('''[package]
name = "hash-research-server"
version = "0.0.0"
edition = "2024"
rust-version = "1.100"
publish = false
[dependencies]
libc = "=0.2.191"
foldhash = "=0.2.0"
nazo-state = { path = "../../..", features = ["fixed-clock"] }
[profile.release]
debug = 2
lto = "thin"
codegen-units = 1
[workspace]
''')
print('Generated only research/foldhash-adoption/service; two selected monomorphs in one ELF')
