from pathlib import Path
p=Path('src/byte_memory/table.rs')
s=p.read_text()
a=s.index('        let short =\n',s.index('// Insert into the destination'))
b=s.index('        match (short, b)',a)
s=s[:a]+'''        // A new, out-of-line value with an expiry can keep its timestamp in
        // the existing heap row instead of allocating an indirect deadline.
        let direct_expiry = at.is_some() && b.is_none() && k.len() + v.len() > 50;
        let short = !direct_expiry
            && !matches!(b, Some(Bucket::Heap(_)))
            && self.short.admit(hash, k, v, b.is_none());
'''+s[b:]
p.write_text(s)
