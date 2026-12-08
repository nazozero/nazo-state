from pathlib import Path
from shutil import copyfile
import sys
root=Path(sys.argv[1]);up=Path(sys.argv[2]).resolve()
f=root/'Cargo.toml';s=f.read_text()
deps={'compio-driver':',default-features=false,features=["polling","io-uring"]','compio-buf':'','compio-fs':'','compio-io':'','compio-runtime':''}
support=root/'replay-study-support'
support.mkdir()
(support/'Cargo.toml').write_text('[package]\nname="nazo-replay-study"\nversion="0.0.0"\nedition="2024"\npublish=false\n[lib]\npath="lib.rs"\n[dependencies]\n'+''.join(f'{k}={{path="{(up/k).as_posix()}"{v}}}\n' for k,v in deps.items()))
f.write_text(s.replace('[dependencies]\n','[dependencies]\nnazo-replay-study={path="replay-study-support"}\n'))
f=root/'src/journal.rs';s=f.read_text();old='    let mut reader = BufReader::new(&mut *file);'
assert s.count(old)==1
s=s.replace('const MAGIC:', 'use nazo_replay_study as replay_io;\nconst MAGIC:').replace(old,'''    if let Some(reader)=replay_io::Reader::open(file)?{
        return scan_source(reader,length,frame);
    }
    scan_source(BufReader::new(file),length,frame)
}
fn scan_source(
    mut reader: impl Read, length:u64,
    frame: &mut impl FnMut(&mut dyn Read,usize,u32,u64)->io::Result<()>,
)->io::Result<Option<u64>>{''')
f.write_text(s)
copyfile(Path(__file__).with_name('reader.rs'),support/'lib.rs')
