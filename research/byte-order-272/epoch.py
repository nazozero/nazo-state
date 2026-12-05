from pathlib import Path
p=Path('source/src/scope272.rs');s=p.read_text().replace('static TOTAL:Cell<[u64;8]>=const{Cell::new([0;8])};','static CAT:Cell<usize>=const{Cell::new(0)};\n static TOTAL:Cell<[[u64;8];4]>=const{Cell::new([[0;8];4])};')
s=s.replace('pub fn active(b:bool){ACTIVE.set(b)}','pub fn active(b:bool,category:usize){ACTIVE.set(b);if b{CAT.set(category)}}').replace('a[i]+=n','a[CAT.get()][i]+=n').replace('eprintln!("PHASES {:?}",a)','eprintln!("EPOCH {:?}",a)')
p.write_text(s)
p=Path('test/driver/client/iface.rs');s=p.read_text().replace('::active(want);','::active(want,if delta[idx]==0 {0} else if j<4096 {1} else if j<8192 {2} else {3});').replace('::active(false);','::active(false,0);');p.write_text(s)
