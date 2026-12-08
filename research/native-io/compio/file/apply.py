"""Apply the experiment only to a disposable Nazo-State checkout."""
import pathlib,sys,shutil
root=pathlib.Path(sys.argv[1]).resolve()
compio=pathlib.Path(sys.argv[2]).resolve()
f=root/'Cargo.toml'
deps={'compio-driver':',default-features=false,features=["polling","io-uring"]','compio-buf':'','compio-fs':'','compio-io':'','compio-runtime':''}
s=f.read_text().replace('[dependencies]\n','[dependencies]\n'+''.join(f'{name} = {{path="{(compio/name).as_posix()}"{extra}}}\n' for name,extra in deps.items()));f.write_text(s)
f=root/'src/journal.rs';s=f.read_text()
def sub(old,new):
 global s
 assert s.count(old)==1,old
 s=s.replace(old,new)
sub('const MAGIC:', '#[path = "compio_wal_study.rs"]\nmod study;\n\nconst MAGIC:')
sub('pub(crate) struct Journal {','pub(crate) struct Journal {\n    study: Option<study::Sink>,')
sub('        Ok(Self {\n            file,','        let study = study::Sink::open(&wal_path)?;\n        Ok(Self {\n            study,\n            file,')
sub('        self.append_with_sync::<SYNC>(|file| {\n            for payload in payloads {','''        if self.study.is_some() {
            self.check_healthy()?; self.poisoned = true;
            self.study.as_mut().unwrap().append(payloads, SYNC)?;
            self.poisoned = false;
            return Ok(());
        }
        self.append_with_sync::<SYNC>(|file| {
            for payload in payloads {''')
sub('        self.append_with_sync::<SYNC>(|file| {\n            for (frames, ordered) in segments {','''        if self.study.is_some() {
            self.check_healthy()?; self.poisoned = true;
            self.study.as_mut().unwrap().append(segments.flat_map(|(frames,_)|frames.iter()), SYNC)?;
            self.poisoned = false;
            return Ok(());
        }
        self.append_with_sync::<SYNC>(|file| {
            for (frames, ordered) in segments {''')
sub('        let old = std::mem::replace(&mut self.file, replacement);','        self.study = study::Sink::open(&self.path.join(WAL_NAME))?;\n        let old = std::mem::replace(&mut self.file, replacement);')
f.write_text(s)
shutil.copyfile(pathlib.Path(__file__).with_name('sink.rs'),root/'src/compio_wal_study.rs')
