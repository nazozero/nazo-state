from pathlib import Path
p=Path('src/byte_memory/table/compact.rs')
s=p.read_text()
a=s.index('        let old = row.expiry(time);',s.index('    fn expire_if<F'))
b=s.index('        Ok(true)',a)
s=s[:a]+'''        let mut id = row.deadline.id(&row.body);
        let old = time.get(id, k);
        if old.is_some_and(|d| Instant::now() >= d) || !accept(old) {
            return Ok(false);
        }
        let prior = id;
        time.assign(&mut id, k, at);
        if prior != id {
            row.deadline.set(&mut row.body, id);
        }
'''+s[b:]
p.write_text(s)
