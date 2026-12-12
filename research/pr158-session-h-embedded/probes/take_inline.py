from pathlib import Path
p=Path('src/byte_memory/table/compact.rs')
s=p.read_text()
i=s.index('            let mut row=',s.index('    pub(super) fn take_live_at'))
j=s.index('        })',i)
s=s[:i]+'''            let entry=bank.rows.get_bucket_entry(i).unwrap_or_else(|_| unreachable!("occupied bucket"));
            let body=&entry.get().body;
            // Copy an inline value directly from its slot before erasing it.
            // A backing allocation can instead leave with the owner.
            let inline=(body.allocated_bytes()==0).then(|| body.value().to_vec());
            bank.allocated -= body.footprint();
            let mut row = entry.remove().0;
            row.assign(&mut self.time,None);
            inline.unwrap_or_else(|| row.body.into_value())
'''+s[j:]
p.write_text(s)
