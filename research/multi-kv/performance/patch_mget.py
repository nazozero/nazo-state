#!/usr/bin/env python3
"""Extend the copied, fixed-work Stage83 wire driver for a small common MGET comparison."""
from pathlib import Path

def change(name, edits):
    p=Path("acceptance/closed")/name
    s=p.read_text()
    for before,after in edits:
        assert s.count(before)==1,(name,before,s.count(before))
        s=s.replace(before,after)
    p.write_text(s)

change("config.rs",[
    ("    pub wire_arity: usize,\n","    pub wire_mget: usize,\n    pub wire_arity: usize,\n"),
    ("            wire_arity: 0,\n","            wire_mget: 0,\n            wire_arity: 0,\n"),
    ('                "--wire-arity" =>','                "--wire-mget" => num!(wire_mget),\n                "--wire-arity" =>'),
    ('        if c.wire_arity > 0','''        if c.wire_mget != 0 && (!matches!(c.wire_mget, 2 | 8) || c.wire_arity != 0
            || !c.wire_extra.is_empty() || c.pipeline != 1 || c.mode != "memory"
            || c.workload != Work::Read || !matches!(c.engine.as_str(), "nazo-wire" | "redis" | "valkey")) {
            return Err("MGET wire panel accepts only 2 or 8 keys in Memory mode".into());
        }
        if c.wire_arity > 0'''),
])
change("main.rs",[
    ("            wire_arity: 0,\n","            wire_mget: 0,\n            wire_arity: 0,\n"),
])
change("resp.rs",[
    ('    pub fn execute(&mut self, args: &[&[u8]])', '''    pub fn mget_equals(&mut self, args: &[&[u8]], expected: &[Option<&[u8]>]) -> io::Result<()> {
        self.request.clear();
        encode(&mut self.request, args)?;
        self.stream.get_mut().write_all(&self.request)?;
        self.line.clear();
        self.stream.read_until(b'\\n', &mut self.line)?;
        let line = &self.line;
        if line.len() < 4 || line[0] != b'*' || !line.ends_with(b"\\r\\n")
            || parse_integer(&line[1..line.len()-2])? != expected.len() as i64
        {
            return Err(io::Error::other("MGET returned a wrong array header"));
        }
        for (position, payload) in expected.iter().enumerate() {
            match (self.read_reply()?, payload) {
                (Reply::Bulk(got), Some(wanted)) if got == *wanted => (),
                (Reply::Nil, None) => (),
                _ => return Err(io::Error::other(format!("MGET returned the wrong payload at position {position}"))),
            }
        }
        Ok(())
    }

    pub fn execute(&mut self, args: &[&[u8]])'''),
])
change("engines.rs",[
    ('pub struct ServerWorker {','''// The first key is always present. For each remaining position, 1/8 of the
// index patterns are misses and 1/8 duplicate the first key; the rest hit a
// distinct key. Test all eight patterns during setup, and every position on the wire.
fn verify_mget(client: &mut resp::Client, d: &Data, i: usize, width: usize) -> Result<u64> {
    let mut args: [&[u8]; 9] = [b"MGET"; 9];
    let mut expected: [Option<&[u8]>; 8] = [None; 8];
    for j in 0..width {
        let slot = (i + j) % d.keys.len();
        let selected = if j == 0 {
            Some(i)
        } else {
            match (i + 2*j) % 8 {
                0 => None,
                1 => Some(i),
                _ => Some(slot),
            }
        };
        args[j+1] = match selected {
            Some(k) => {
                expected[j] = Some(d.value(k, 0));
                &d.keys[k]
            }
            None => &d.absent[slot],
        };
    }
    client.mget_equals(&args[..=width], &expected[..width]).map_err(err)?;
    Ok(width as u64)
}

pub struct ServerWorker {'''),
    ('        Ok(s)\n    }\n    pub fn clean_stop(','''        if c.wire_mget != 0 {
            for i in 0..8 {
                verify_mget(&mut client, d, i, c.wire_mget)?;
            }
        }
        Ok(s)
    }
    pub fn clean_stop('''),
    ('        if c.wire_extra == "incr" {','''        if c.wire_mget != 0 {
            return verify_mget(&mut self.client, d, i, c.wire_mget);
        }
        if c.wire_extra == "incr" {'''),
])

