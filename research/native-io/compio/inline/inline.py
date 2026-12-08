"""Optional Unix-only single caller, no queue, and no encoded-payload copy."""
from pathlib import Path
import sys, shutil
root=Path(sys.argv[1]); here=Path(__file__).resolve().parent
f=root/'Cargo.toml';s=f.read_text();assert 'features=["polling","io-uring"]' in s
f.write_text(s.replace('features=["polling","io-uring"]','features=["polling","io-uring","sync"]'))
f=root/'src/compio_wal_study.rs';s=f.read_text();s=s.replace('fn complete<T:', 'pub(super) fn complete<T:').replace('Ok(s) if s=="native"','Ok(s) if s=="native" || (cfg!(unix) && s.starts_with("inline-"))');f.write_text(s)
f=root/'src/journal.rs';s=f.read_text()
def sub(old,new):
 global s
 assert s.count(old)==1,old
 s=s.replace(old,new)
sub('mod study;','mod study;\n#[cfg(unix)]\n#[path = "inline_wal_study.rs"]\nmod inline;')
sub('    study: Option<study::Sink>,','    study: Option<study::Sink>,\n    #[cfg(unix)] inline: Option<inline::Inline>,')
sub('        let study = study::Sink::open(&wal_path)?;', '        #[cfg(unix)] let inline=inline::Inline::open(&wal_path)?;\n        let study = study::Sink::open(&wal_path)?;')
sub('            study,\n            file,','            study,\n            #[cfg(unix)] inline,\n            file,')
sub('        self.study = study::Sink::open(&self.path.join(WAL_NAME))?;','        self.study = study::Sink::open(&self.path.join(WAL_NAME))?;\n        #[cfg(unix)] { self.inline=inline::Inline::open(&self.path.join(WAL_NAME))?; }')
sub('impl Journal {','''impl Journal {
    #[cfg(unix)] pub(crate) fn inline_wal(&self)->bool{self.inline.is_some()}
    #[cfg(unix)] pub(crate) fn inline_frames<const SYNC:bool>(&mut self,frames:impl IntoIterator<Item=Vec<u8>>)->io::Result<()>{
        self.check_healthy()?;self.poisoned=true;
        let inline=self.inline.as_mut().unwrap();
        for frame in frames{inline.frame(frame)?;}
        if SYNC{inline.sync()?;}
        self.poisoned=false;Ok(())
    }
''')
sub('        if self.study.is_some() {\n            self.check_healthy()?; self.poisoned = true;\n            self.study.as_mut().unwrap().append(payloads, SYNC)?;', '''        #[cfg(unix)] if self.inline.is_some() {
            return self.inline_frames::<SYNC>(payloads.into_iter().map(|p|p.as_ref().to_owned()));
        }
        if self.study.is_some() {
            self.check_healthy()?; self.poisoned = true;
            self.study.as_mut().unwrap().append(payloads, SYNC)?;''')
sub('        if self.study.is_some() {\n            self.check_healthy()?; self.poisoned = true;\n            self.study.as_mut().unwrap().append(segments.flat_map', '''        #[cfg(unix)] if self.inline.is_some() {
            return self.inline_frames::<SYNC>(segments.flat_map(|(frames,_)|frames.iter().cloned()));
        }
        if self.study.is_some() {
            self.check_healthy()?; self.poisoned = true;
            self.study.as_mut().unwrap().append(segments.flat_map''')
f.write_text(s)
shutil.copyfile(here/'inline.rs',root/'src/inline_wal_study.rs')
f=root/'src/commit.rs';s=f.read_text()
sub('        // A fresh caller may acquire the mutex before a waiting follower.', '''        #[cfg(unix)]
        if state.pending.is_empty() && state.journal.as_ref().is_some_and(|j|j.inline_wal()){
            let journal=state.journal.take().unwrap();state.next_ticket=ticket;drop(state);
            return self.write(journal,ticket,|j|j.inline_frames::<SYNC>([payload]));
        }
        // A fresh caller may acquire the mutex before a waiting follower.''')
f.write_text(s)
