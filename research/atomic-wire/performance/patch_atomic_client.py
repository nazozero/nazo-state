#!/usr/bin/env python3
"""Add bounded changing-write and one-use deletion groups to the copied wire client."""
from pathlib import Path

def change(name, edits):
    p=Path("acceptance/closed")/name
    s=p.read_text()
    for before,after in edits:
        assert s.count(before)==1,(name,before,s.count(before))
        s=s.replace(before,after)
    p.write_text(s)

change("config.rs",[
    ("    pub wire_mget: usize,\n", "    pub wire_mget: usize,\n    pub wire_mset: usize,\n    pub wire_del: usize,\n"),
    ("            wire_mget: 0,\n","            wire_mget: 0,\n            wire_mset: 0,\n            wire_del: 0,\n"),
    ('                "--wire-mget" =>','                "--wire-mset" => num!(wire_mset),\n                "--wire-del" => num!(wire_del),\n                "--wire-mget" =>'),
    ('        Ok(c)\n    }\n}', '''        if c.wire_mset + c.wire_del != 0 {
            if c.pipeline != 1 || c.wire_arity != 0 || c.wire_mget != 0 || !c.wire_extra.is_empty()
                || c.mode != "memory" || !matches!(c.engine.as_str(),"nazo-wire"|"redis"|"valkey")
                || (c.wire_mset != 0 && c.wire_del != 0)
                || (c.wire_mset != 0 && (c.wire_mset != 2 || c.workload != Work::ChangingWrite))
                || (c.wire_del != 0 && (!matches!(c.wire_del,1|2) || c.workload != Work::Write
                    || c.fixed_batches == 0 || c.fixed_warmup_batches == 0 || c.warmup == 0.0
                    || c.keys != (c.fixed_batches + c.fixed_warmup_batches) * c.threads)) {
                return Err("invalid exact group-write/delete plan".into());
            }
        }
        Ok(c)
    }

    pub fn group_width(&self) -> usize { self.wire_mset.max(self.wire_del).max(1) }
}'''),
    ('''        let mut d = Self {
            keys: (0..c.keys).map(key).collect(),
            absent: (c.keys..2 * c.keys).map(key).collect(),
            values: vec![0; c.keys * 2 * c.payload],
            size: c.payload,
            fingerprints: Vec::with_capacity(c.keys),
        };
        for i in 0..c.keys {''','''        let count = c.keys * c.group_width();
        let mut d = Self {
            keys: (0..count).map(key).collect(),
            absent: (count..2 * count).map(key).collect(),
            values: vec![0; count * 2 * c.payload],
            size: c.payload,
            fingerprints: Vec::with_capacity(count),
        };
        for i in 0..count {'''),
])
change("main.rs",[
    ("            wire_mget: 0,\n","            wire_mget: 0,\n            wire_mset: 0,\n            wire_del: 0,\n"),
    ("                    let i = if c.workload == Work::ChangingWrite {",'''                    let i = if c.wire_del != 0 {
                        let before = if timed { c.fixed_warmup_batches } else { 0 };
                        index + (before + iterations as usize) * c.threads
                    } else if c.workload == Work::ChangingWrite {'''),
    ('''    for (i, v) in actual.iter().enumerate() {
        if c.workload == Work::Tx2 {''','''    for (i, v) in actual.iter().enumerate() {
        let group = i / c.group_width();
        if c.wire_del != 0 {
            if delta[group] != 1 || !v.is_empty() {
                return Err(format!("delete oracle: key {i} was not removed"));
            }
        } else if c.workload == Work::Tx2 {'''),
    ('''                    (delta[i] & 1) as usize
                } else {
                    usize::from(delta[i] != 0)
''','''                    (delta[group] & 1) as usize
                } else {
                    usize::from(delta[group] != 0)
'''),
])
change("engines.rs",[
    ('        if c.wire_mget != 0 {\n            return verify_mget', '''        if c.wire_mset != 0 {
            let a = i * c.wire_mset;
            let b = a + 1;
            let reply = self.client.execute(&[b"MSET", &d.keys[a], d.value(a, version),
                &d.keys[b], d.value(b, version)]).map_err(err)?;
            ok(reply, b"OK")?;
            return Ok(0);
        }
        if c.wire_del != 0 {
            let a = i * c.wire_del;
            let b = if c.wire_del == 2 { a + 1 } else { a };
            let args: [&[u8]; 3] = [b"DEL", &d.keys[a], &d.keys[b]];
            let reply = self.client.execute(&args[..=c.wire_del]).map_err(err)?;
            if reply != resp::Reply::Integer(c.wire_del as i64) {
                return Err(format!("DEL group {i}: expected {} successful deletions, got {reply:?}",c.wire_del));
            }
            return Ok(c.wire_del as u64);
        }
        if c.wire_mget != 0 {
            return verify_mget'''),
    ('''                    resp::Reply::Bulk(b) => b.to_vec(),
                    _ => return Err("missing final server key".into()),''','''                    resp::Reply::Bulk(b) if c.wire_del == 0 => b.to_vec(),
                    resp::Reply::Nil if c.wire_del != 0 => Vec::new(),
                    _ if c.wire_del != 0 => return Err("DEL final read must be nil".into()),
                    _ => return Err("missing final server key".into()),'''),
])



