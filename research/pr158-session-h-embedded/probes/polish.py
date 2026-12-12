from pathlib import Path
p=Path("src/native/mod.rs")
s=p.read_text()
s=s.replace("fn native_take_string(&self,key:&[u8])->io::Result<Option<Vec<u8>>> {", "fn native_take_string(&self, key: &[u8]) -> io::Result<Option<Vec<u8>>> {")
p.write_text(s)
