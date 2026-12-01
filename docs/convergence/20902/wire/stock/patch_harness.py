
from pathlib import Path
def change(name, edits):
    p=Path(name)
    text=p.read_text()
    for old,new in edits:
        assert text.count(old) >= 1,(name,old)
        text=text.replace(old,new,1)
    p.write_text(text)
change('acceptance/closed/config.rs',[
('    pub server: Option<PathBuf>,','    pub wire_arity: usize,\n    pub server: Option<PathBuf>,'),
('            server: None,','            wire_arity: 0,\n            server: None,'),
('                "--server" =>','                "--wire-arity" => num!(wire_arity),\n                "--server" =>'),
('["nazo", "kevy", "redis", "valkey", "generator"]','["nazo", "kevy", "redis", "valkey", "nazo-wire", "generator"]'),
('matches!(c.engine.as_str(), "redis" | "valkey")','matches!(c.engine.as_str(), "redis" | "valkey" | "nazo-wire")'),
('        Ok(c)','''        if c.wire_arity > 0 && (c.wire_arity > 8 || c.workload != Work::Read || c.pipeline != 1
            || !matches!(c.engine.as_str(), "redis" | "valkey" | "nazo-wire"))
        {
            return Err("wire-arity is EXISTS with 1..8 arguments on the network in single-request mode".into());
        }
        if c.engine == "nazo-wire" && (c.mode != "memory" || c.workload == Work::Tx2) {
            return Err("no common transaction command or durable tier in the Memory-only adapter".into());
        }
        Ok(c)''')])
change('acceptance/closed/main.rs',[
('        "redis" | "valkey" => {','        "redis" | "valkey" | "nazo-wire" => {'),
('            server: None,','            wire_arity: 0,\n            server: None,'),
('"latency_kind":if c.pipeline>1{"closed_loop_batch_completion"}else{"closed_loop_adapter_api_wall"}','"latency_kind":if c.pipeline>1{"closed_loop_batch_completion"}else if c.server.is_some(){"closed_loop_client_RESP_TCP_request"}else{"closed_loop_adapter_api_wall"}')
])
change('acceptance/closed/engines.rs',[
('        let child = Command::new(program)\n            .args([','''        let local = c.engine == "nazo-wire";
        let mut command = Command::new(program);
        if local {
            command.args([format!("127.0.0.1:{port}"), "128".into()]);
        } else {
            command.args(['''),
('            .arg(path)\n            .stdin(Stdio::null())','''            .arg(path);
        }
        let child = command.stdin(Stdio::null())'''),
('        let mut config = serde_json::Map::new();','''        if local {
            let child_exe = std::fs::read_link(format!("/proc/{}/exe", s.child.id())).map_err(err)?;
            if child_exe != program.canonicalize().map_err(err)? {
                return Err("unexpected Nazo child executable".into());
            }
            s.configuration = json!({
                "mode":"Memory", "connections":128, "io_threads":1,
                "bind":"127.0.0.1", "shards":64, "child_pid":s.child.id(),
                "exe":child_exe, "config_source":"pinned source and exact launch argv"
            });
        } else {
        let mut config = serde_json::Map::new();'''),
('        if initialize {\n            let ttl = c.ttl_ms.to_string();','''        }
        if initialize {
            let ttl = c.ttl_ms.to_string();'''),
('        match c.workload {\n            Work::Read | Work::TtlRead => bytes(','''        if c.wire_arity != 0 {
            let mut args: [&[u8]; 9] = [b"EXISTS"; 9];
            for (position, arg) in args[1..=c.wire_arity].iter_mut().enumerate() {
                let j = (i + position) % d.keys.len();
                *arg = if position % 2 == 0 { &d.keys[j] } else { &d.absent[j] };
            }
            let expected = c.wire_arity.div_ceil(2) as i64;
            let reply = self.client.execute(&args[..=c.wire_arity]).map_err(err)?;
            if reply != resp::Reply::Integer(expected) {
                return Err(format!("EXISTS count at index {i}: {reply:?}, expected {expected}"));
            }
            return Ok(expected as u64);
        }
        match c.workload {
            Work::Read | Work::TtlRead => bytes(''')
])


change('acceptance/closed/config.rs',[
('    pub wire_arity: usize,','    pub wire_arity: usize,\n    pub wire_extra: String,'),
('            wire_arity: 0,','            wire_arity: 0,\n            wire_extra: String::new(),'),
('                "--wire-arity" => num!(wire_arity),','                "--wire-arity" => num!(wire_arity),\n                "--wire-extra" => c.wire_extra = v,'),
('        if c.engine == "nazo-wire" && (c.mode != "memory" || c.workload == Work::Tx2) {','''        if !c.wire_extra.is_empty() && (c.pipeline != 1 || c.wire_arity != 0 || c.mode != "memory"
            || !matches!(c.engine.as_str(), "redis" | "valkey" | "nazo-wire")
            || !matches!((&*c.wire_extra, c.workload), ("renew", Work::TtlRead) | ("incr", Work::Tx2)))
        {
            return Err("invalid Memory-only wire supplement".into());
        }
        if c.engine == "nazo-wire" && (c.mode != "memory" || c.workload == Work::Tx2 && c.wire_extra != "incr") {''')
])
change('acceptance/closed/main.rs',[
('            wire_arity: 0,','            wire_arity: 0,\n            wire_extra: String::new(),'),
('                            Work::Read | Work::Miss | Work::TtlRead => false,','''                            Work::Read | Work::Miss => false,
                            Work::TtlRead => c.wire_extra == "renew",'''),
('                            result.delta[(i + 1) % c.keys] -= 1;','''                            if c.wire_extra != "incr" {
                                result.delta[(i + 1) % c.keys] -= 1;
                            }'''),
('                        _ => result.read_operations += c.pipeline as u64,','''                        Work::TtlRead if c.wire_extra == "renew" => result.write_operations += 1,
                        _ => result.read_operations += c.pipeline as u64,''')
])
change('acceptance/closed/engines.rs',[
('        s.script = match client.execute(&[b"SCRIPT", b"LOAD", PAIR]).map_err(err)? {','''        if c.workload == Work::Tx2 && c.wire_extra != "incr" {
        s.script = match client.execute(&[b"SCRIPT", b"LOAD", PAIR]).map_err(err)? {'''),
('            _ => return Err("SCRIPT LOAD".into()),\n        };\n        }','            _ => return Err("SCRIPT LOAD".into()),\n        };\n        }\n        }'),
('        if c.wire_arity != 0 {','''        if c.wire_extra == "incr" {
            return match self.client.execute(&[b"INCR", &d.keys[i]]).map_err(err)? {
                resp::Reply::Integer(value) if value > 0 => Ok(value as u64),
                reply => Err(format!("INCR at index {i}: {reply:?}")),
            };
        }
        if c.wire_extra == "renew" {
            let reply = self.client.execute(&[b"PEXPIRE", &d.keys[i], &self.ttl]).map_err(err)?;
            if reply != resp::Reply::Integer(1) {
                return Err(format!("PEXPIRE at index {i}: {reply:?}"));
            }
            return Ok(0);
        }
        if c.wire_arity != 0 {'''),
('        Ok(values)\n    }\n    fn pid(&self)', '''        if c.wire_extra == "renew" {
            for (i, key) in d.keys.iter().enumerate() {
                match client.execute(&[b"PTTL", key]).map_err(err)? {
                    resp::Reply::Integer(remaining) if remaining > 0 && remaining as u64 <= c.ttl_ms => (),
                    reply => return Err(format!("PTTL at index {i}: {reply:?}")),
                }
            }
        }
        Ok(values)
    }
    fn pid(&self)''')
])

