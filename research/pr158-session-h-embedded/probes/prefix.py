from pathlib import Path
p=Path('src/native/mod.rs')
s=p.read_text()
i=s.index('        let Some(result)=self.take_unindexed')
j=s.index('        Ok(bytes)',i)
s=s[:i]+'''        // Remember the prefix while validating the borrowed bytes. Do not
        // inspect freshly copied inline storage again to rediscover it.
        let mut escaped=false;
        let Some(result)=self.take_unindexed(key, |v| {
            escaped=decode_string(v)?.len()!=v.len();
            Ok::<_, io::Error>(())
        }) else {
            return string::indexed_getdel(self,key);
        };
        let mut bytes=result?;
        if escaped && let Some(v)=&mut bytes {
            v.remove(0);
        }
'''+s[j:]
p.write_text(s)
