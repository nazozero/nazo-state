#!/usr/bin/env python3
from pathlib import Path
p=Path("acceptance/closed/main.rs")
s=p.read_text()
s="mod typed_bytes;\n"+s
old='''        "nazo" if c.mode == "memory" => {
            let b = engines::Nazo::new(c, d);
            Ok(execute(&b, d, c, ticks)?.0)
        }'''
new='''        "nazo" if c.mode == "memory" => {
            match std::env::var("LAYOUT_VALUE").as_deref() {
                Ok("inline") => typed_bytes::run::<[u8; 64]>(c, d, ticks),
                Ok("boxed") => typed_bytes::run::<Box<[u8]>>(c, d, ticks),
                _ => {
                    let b = engines::Nazo::new(c, d);
                    Ok(execute(&b, d, c, ticks)?.0)
                }
            }
        }'''
assert s.count(old)==1
p.write_text(s.replace(old,new))
