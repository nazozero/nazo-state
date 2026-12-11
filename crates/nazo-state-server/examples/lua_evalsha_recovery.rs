//! Public, non-timed Write/Sync cached-script recovery gate for both protocols.
use nazo_state::PersistentStore;
use nazo_state_server::{
    EmbeddedCommands,
    resp_codec::{self, Frame, Limits, RespVersion},
};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    net::TcpStream,
    path::PathBuf,
    time::Duration,
};

fn invalid(message: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn unhex(text: &str) -> io::Result<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return Err(invalid("invalid frozen hex"));
    }
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            u8::from_str_radix(std::str::from_utf8(pair).map_err(invalid)?, 16).map_err(invalid)
        })
        .collect()
}
fn decode(reply: &[u8], version: RespVersion) -> io::Result<Frame<'_>> {
    let (value, used) = resp_codec::decode(reply, version, Limits::default())
        .map_err(invalid)?
        .ok_or_else(|| invalid("incomplete recovery reply"))?;
    if used != reply.len() {
        return Err(invalid("trailing recovery reply"));
    }
    Ok(value)
}
fn wire(args: &[&[u8]]) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    write!(out, "*{}\r\n", args.len())?;
    for value in args {
        write!(out, "${}\r\n", value.len())?;
        out.extend_from_slice(value);
        out.extend_from_slice(b"\r\n");
    }
    Ok(out)
}
// Every non-timed recovery observation reaches the evidence file immediately.
// A killed process may leave one partial final line; prior complete lines and
// TCP chunks remain available without waiting for the final stdout summary.
struct Journal {
    file: RefCell<File>,
    next: Cell<u64>,
}
impl Journal {
    fn open(path: &str) -> io::Result<Self> {
        Ok(Self {
            file: RefCell::new(OpenOptions::new().write(true).create_new(true).open(path)?),
            next: Cell::new(0),
        })
    }
    fn record(&self, event: Value) -> io::Result<()> {
        let sequence = self.next.get();
        let mut bytes =
            serde_json::to_vec(&json!({"sequence": sequence, "event": event})).map_err(invalid)?;
        bytes.push(b'\n');
        let mut file = self.file.borrow_mut();
        file.write_all(&bytes)?;
        file.flush()?;
        self.next.set(
            sequence
                .checked_add(1)
                .ok_or_else(|| invalid("journal sequence overflow"))?,
        );
        Ok(())
    }
}

fn request(
    send: &mut impl FnMut(&[&[u8]]) -> io::Result<Vec<u8>>,
    rows: &mut Vec<Value>,
    journal: &Journal,
    name: &str,
    args: &[&[u8]],
) -> io::Result<Vec<u8>> {
    rows.push(json!({"name":name,"arguments_hex":args.iter().map(|value|hex(value)).collect::<Vec<_>>(),"reply_hex":null}));
    journal.record(json!({"type": "request", "name": name, "arguments_hex": rows.last().unwrap()["arguments_hex"]}))?;
    let reply = match send(args) {
        Ok(reply) => reply,
        Err(error) => {
            rows.last_mut().unwrap()["error"] = json!(error.to_string());
            journal
                .record(json!({"type": "io-error", "name": name, "error": error.to_string()}))?;
            return Err(error);
        }
    };
    rows.last_mut().unwrap()["reply_hex"] = json!(hex(&reply));
    journal.record(json!({"type": "response", "name": name, "reply_hex": hex(&reply)}))?;
    Ok(reply)
}
fn eq(reply: &[u8], version: RespVersion, expected: Frame<'_>) -> io::Result<()> {
    let actual = decode(reply, version)?;
    if actual != expected {
        return Err(invalid(format!(
            "recovery reply differs: {actual:?} != {expected:?}"
        )));
    }
    Ok(())
}
fn error_contains(reply: &[u8], version: RespVersion, expected: &[u8]) -> io::Result<()> {
    if !matches!(decode(reply, version)?, Frame::Error(message)|Frame::BulkError(message)
        if message.windows(expected.len()).any(|part| part==expected))
    {
        return Err(invalid(
            "expected exact recovery error kind/message boundary",
        ));
    }
    Ok(())
}
fn phase(
    name: &str,
    version: RespVersion,
    protocol: &Value,
    send: &mut impl FnMut(&[&[u8]]) -> io::Result<Vec<u8>>,
    rows: &mut Vec<Value>,
    journal: &Journal,
) -> io::Result<()> {
    let recovery = &protocol["recovery"];
    let key = unhex(
        recovery["key_hex"]
            .as_str()
            .ok_or_else(|| invalid("missing key"))?,
    )?;
    let marker = unhex(
        recovery["marker_hex"]
            .as_str()
            .ok_or_else(|| invalid("missing marker"))?,
    )?;
    let spec = &protocol["sources"]["evalsha_write_128"];
    let source = spec["source_utf8"]
        .as_str()
        .ok_or_else(|| invalid("missing source"))?
        .as_bytes();
    let digest = spec["source_sha1"]
        .as_str()
        .ok_or_else(|| invalid("missing digest"))?
        .as_bytes();
    let error_source = recovery["error_source"]
        .as_str()
        .ok_or_else(|| invalid("missing error source"))?
        .as_bytes();
    let error_digest = recovery["error_source_sha1"]
        .as_str()
        .ok_or_else(|| invalid("missing error digest"))?
        .as_bytes();
    if format!("{:x}", Sha1::digest(source)).as_bytes() != digest
        || format!("{:x}", Sha1::digest(error_source)).as_bytes() != error_digest
    {
        return Err(invalid("frozen source digest differs"));
    }
    let checksum = spec["expected_checksum"]
        .as_i64()
        .ok_or_else(|| invalid("missing checksum"))?;
    let value = |counter| {
        Frame::Array(vec![
            Frame::Integer(checksum),
            Frame::Integer(counter),
            Frame::Bulk(&marker),
        ])
    };
    let call = &[b"EVALSHA".as_slice(), digest, b"1", &key, b"7", &marker];
    match name {
        "before" => {
            eq(
                &request(send, rows, journal, "initialize", &[b"SET", &key, b"0"])?,
                version,
                Frame::Simple(b"OK"),
            )?;
            eq(
                &request(send, rows, journal, "load", &[b"SCRIPT", b"LOAD", source])?,
                version,
                Frame::Bulk(digest),
            )?;
            eq(
                &request(
                    send,
                    rows,
                    journal,
                    "cache-hit",
                    &[b"SCRIPT", b"EXISTS", digest],
                )?,
                version,
                Frame::Array(vec![Frame::Integer(1)]),
            )?;
            for counter in 1..=32 {
                eq(
                    &request(send, rows, journal, &format!("ack-{counter:02}"), call)?,
                    version,
                    value(counter),
                )?;
            }
            eq(
                &request(
                    send,
                    rows,
                    journal,
                    "load-error",
                    &[b"SCRIPT", b"LOAD", error_source],
                )?,
                version,
                Frame::Bulk(error_digest),
            )?;
            error_contains(
                &request(
                    send,
                    rows,
                    journal,
                    "accepted-prefix-error",
                    &[b"EVALSHA", error_digest, b"1", &key],
                )?,
                version,
                b"pr158_evalsha_recovery_expected_error",
            )?;
            let readonly = request(
                send,
                rows,
                journal,
                "readonly-rejection",
                &[b"EVALSHA_RO", digest, b"1", &key, b"7", &marker],
            )?;
            if !matches!(
                decode(&readonly, version)?,
                Frame::Error(_) | Frame::BulkError(_)
            ) {
                return Err(invalid("write ran through EVALSHA_RO"));
            }
            eq(
                &request(send, rows, journal, "before-close-value", &[b"GET", &key])?,
                version,
                Frame::Bulk(b"33"),
            )?;
        }
        "after" => {
            eq(
                &request(send, rows, journal, "reopened-value", &[b"GET", &key])?,
                version,
                Frame::Bulk(b"33"),
            )?;
            eq(
                &request(
                    send,
                    rows,
                    journal,
                    "cache-lost",
                    &[b"SCRIPT", b"EXISTS", digest, error_digest],
                )?,
                version,
                Frame::Array(vec![Frame::Integer(0), Frame::Integer(0)]),
            )?;
            error_contains(
                &request(send, rows, journal, "noscript", call)?,
                version,
                b"NOSCRIPT",
            )?;
            eq(
                &request(send, rows, journal, "noscript-unchanged", &[b"GET", &key])?,
                version,
                Frame::Bulk(b"33"),
            )?;
            eq(
                &request(send, rows, journal, "reload", &[b"SCRIPT", b"LOAD", source])?,
                version,
                Frame::Bulk(digest),
            )?;
            eq(
                &request(send, rows, journal, "continued-ack", call)?,
                version,
                value(34),
            )?;
            eq(
                &request(send, rows, journal, "continued-value", &[b"GET", &key])?,
                version,
                Frame::Bulk(b"34"),
            )?;
        }
        "final" => {
            eq(
                &request(
                    send,
                    rows,
                    journal,
                    "second-reopened-value",
                    &[b"GET", &key],
                )?,
                version,
                Frame::Bulk(b"34"),
            )?;
        }
        _ => return Err(invalid("unknown recovery phase")),
    }
    Ok(())
}

struct Tcp {
    socket: TcpStream,
    version: RespVersion,
}
impl Tcp {
    fn send(&mut self, args: &[&[u8]], journal: &Journal) -> io::Result<Vec<u8>> {
        self.socket.write_all(&wire(args)?)?;
        let mut reply = Vec::new();
        loop {
            if let Some((_, used)) =
                resp_codec::decode(&reply, self.version, Limits::default()).map_err(invalid)?
            {
                if used != reply.len() {
                    return Err(invalid("additional TCP gate reply"));
                }
                return Ok(reply);
            }
            let mut bytes = [0; 4096];
            let n = match self.socket.read(&mut bytes) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    journal.record(json!({"type":"tcp-read-error", "received_bytes":reply.len(), "error":error.to_string()}))?;
                    return Err(error);
                }
                Ok(count) => count,
            };
            if n == 0 {
                journal.record(json!({"type":"tcp-eof", "received_bytes":reply.len()}))?;
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            reply.extend_from_slice(&bytes[..n]);
            journal.record(json!({"type":"tcp-chunk", "chunk_hex":hex(&bytes[..n]), "received_bytes":reply.len()}))?;
        }
    }
}
fn options() -> io::Result<BTreeMap<String, String>> {
    let mut parsed = BTreeMap::new();
    let mut args = std::env::args().skip(1);
    while let Some(key) = args.next() {
        if ![
            "--path",
            "--mode",
            "--protocol",
            "--protocol-file",
            "--data",
            "--addr",
            "--pid",
            "--phase",
            "--label",
            "--journal",
        ]
        .contains(&key.as_str())
        {
            return Err(invalid("unknown gate option"));
        }
        let value = args
            .next()
            .ok_or_else(|| invalid("missing gate option value"))?;
        if parsed.insert(key, value).is_some() {
            return Err(invalid("duplicate gate option"));
        }
    }
    Ok(parsed)
}
fn run(options: &BTreeMap<String, String>, report: &mut Value) -> io::Result<()> {
    let get = |key: &str| {
        options
            .get(key)
            .map(String::as_str)
            .ok_or_else(|| invalid(format!("missing {key}")))
    };
    let path = get("--path")?;
    let mode = get("--mode")?;
    let protocol_name = get("--protocol")?;
    let version = match protocol_name {
        "RESP2" => RespVersion::Resp2,
        "RESP3" => RespVersion::Resp3,
        _ => return Err(invalid("unknown protocol")),
    };
    if !["embedded", "tcp"].contains(&path) || !["write", "sync"].contains(&mode) {
        return Err(invalid("wrong durable public gate path/mode"));
    }
    let protocol: Value =
        serde_json::from_slice(&std::fs::read(get("--protocol-file")?)?).map_err(invalid)?;
    if protocol["schema"] != "pr158.lua-evalsha-identity-study.v1" {
        return Err(invalid("wrong frozen protocol"));
    }
    *report = json!({"schema":"pr158.lua-evalsha-recovery.v1","status":"running","path":path,"mode":mode,"protocol":protocol_name,
        "label":get("--label")?,"driver_pid":std::process::id(),"phases":[],"transport":[],
        "scope":"public acknowledged writes and two normal reopen boundaries; no timed performance, crash or power-loss inference"});
    let journal_path = get("--journal")?;
    let journal = Journal::open(journal_path)?;
    journal.record(json!({"type":"start", "path":path, "mode":mode, "protocol":protocol_name, "label":get("--label")?}))?;
    report["journal_path"] = json!(journal_path);
    if path == "embedded" {
        let data = PathBuf::from(get("--data")?);
        if data.exists() {
            return Err(invalid("embedded gate data directory already exists"));
        }
        for name in ["before", "after", "final"] {
            journal.record(json!({"type":"phase-start", "name":name}))?;
            let mut rows = Vec::new();
            let result = if mode == "write" {
                let store = PersistentStore::<false>::open_with_shards(&data, 4)?;
                let runtime = EmbeddedCommands::write(&store);
                let mut connection = runtime.connect(version);
                phase(
                    name,
                    version,
                    &protocol,
                    &mut |args| connection.command(args),
                    &mut rows,
                    &journal,
                )
            } else {
                let store = PersistentStore::<true>::open_with_shards(&data, 4)?;
                let runtime = EmbeddedCommands::sync(&store);
                let mut connection = runtime.connect(version);
                phase(
                    name,
                    version,
                    &protocol,
                    &mut |args| connection.command(args),
                    &mut rows,
                    &journal,
                )
            };
            report["phases"]
                .as_array_mut()
                .unwrap()
                .push(json!({"name":name,"passed":result.is_ok(),"rows":rows}));
            journal.record(json!({"type":"phase-result", "name":name, "passed":result.is_ok()}))?;
            result?;
        }
        report["normal_reopens_verified"] = json!(2);
    } else {
        let socket = TcpStream::connect(get("--addr")?)?;
        if !socket.peer_addr()?.ip().is_loopback() {
            return Err(invalid("TCP gate must use owned loopback server"));
        }
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(Duration::from_secs(30)))?;
        socket.set_write_timeout(Some(Duration::from_secs(30)))?;
        let mut tcp = Tcp { socket, version };
        let transport = report["transport"].as_array_mut().unwrap();
        if version == RespVersion::Resp3 {
            let hello = request(
                &mut |args| tcp.send(args, &journal),
                transport,
                &journal,
                "hello3",
                &[b"HELLO", b"3"],
            )?;
            if !matches!(decode(&hello,version)?,Frame::Map(fields) if fields.iter().any(|(key,value)|key==&Frame::Bulk(b"proto")&&value==&Frame::Integer(3)))
            {
                return Err(invalid("HELLO did not establish RESP3"));
            }
        }
        let info = request(
            &mut |args| tcp.send(args, &journal),
            transport,
            &journal,
            "server-identity",
            &[b"INFO", b"SERVER"],
        )?;
        let body = match decode(&info, version)? {
            Frame::Bulk(body) | Frame::Verbatim { data: body, .. } => body,
            _ => return Err(invalid("INFO reply kind differs")),
        };
        let pid = get("--pid")?.parse::<u32>().map_err(invalid)?;
        let text = std::str::from_utf8(body).map_err(invalid)?;
        let observed = text
            .lines()
            .filter_map(|line| line.strip_prefix("process_id:"))
            .collect::<Vec<_>>();
        if observed.len() != 1 || observed[0].parse::<u32>().map_err(invalid)? != pid {
            return Err(invalid("INFO PID differs from owned server"));
        }
        report["target_pid"] = json!(pid);
        report["tcp_pid_verified_by_info"] = json!(true);
        let name = get("--phase")?;
        journal.record(json!({"type":"phase-start", "name":name}))?;
        let mut rows = Vec::new();
        let result = phase(
            name,
            version,
            &protocol,
            &mut |args| tcp.send(args, &journal),
            &mut rows,
            &journal,
        );
        report["phases"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":name,"passed":result.is_ok(),"rows":rows}));
        journal.record(json!({"type":"phase-result", "name":name, "passed":result.is_ok()}))?;
        result?;
    }
    journal.record(json!({"type":"complete"}))?;
    report["journal_events"] = json!(journal.next.get());
    Ok(())
}
fn main() {
    let mut report = json!({"schema":"pr158.lua-evalsha-recovery.v1","status":"failed"});
    let result = options().and_then(|options| run(&options, &mut report));
    report["status"] = json!(if result.is_ok() { "ok" } else { "failed" });
    if let Err(error) = &result {
        report["error"] = json!(error.to_string());
    }
    println!("{report}");
    if result.is_err() {
        std::process::exit(1);
    }
}
