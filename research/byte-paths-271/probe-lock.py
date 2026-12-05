from pathlib import Path
p=Path('source/src/byte_memory/table.rs');s=p.read_text()
a='        let value: Box<[u8]> = value.into();\n        let mut t = table.write();'
assert a in s
s=s.replace(a,'''        use std::cell::Cell;
        struct Counters { ops:Cell<u64>, samples:Cell<u64>, wait:Cell<u64>, hold:Cell<u64> }
        impl Drop for Counters {
            fn drop(&mut self) { eprintln!("LOCK {} {} {} {}",self.ops.get(),self.samples.get(),self.wait.get(),self.hold.get()); }
        }
        thread_local! { static ST: Counters = const { Counters{ops:Cell::new(0),samples:Cell::new(0),wait:Cell::new(0),hold:Cell::new(0)} }; }
        static OUT:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
        let outside=*OUT.get_or_init(||std::env::var_os("NAZO_DIAG_OUTSIDE").is_some());
        let sample=ST.with(|s|{let n=s.ops.get();s.ops.set(n+1);n % 32==0});
        let prepared: Option<Box<[u8]>>=outside.then(||value.into());
        let requested=sample.then(Instant::now);
        let mut t=table.write();
        let acquired=sample.then(Instant::now);
        let value=prepared.unwrap_or_else(||value.into());''')
a='            let old = row.body.exchange(value);\n            drop(t);'
assert a in s
s=s.replace(a,'''            let old = row.body.exchange(value);
            if let (Some(start), Some(got))=(requested,acquired){
                let hold=got.elapsed().as_nanos() as u64;
                ST.with(|s|{s.samples.set(s.samples.get()+1);s.wait.set(s.wait.get()+(got-start).as_nanos() as u64);s.hold.set(s.hold.get()+hold);});
            }
            drop(t);''')
p.write_text(s)
