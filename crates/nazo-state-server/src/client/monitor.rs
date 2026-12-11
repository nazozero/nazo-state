//! Instance-local MONITOR subscribers. Frames share their bytes and use the
//! same bounded client output queue and wakeup path as cache invalidations.
use super::Record;
use crate::resp::Args;
use std::{
    cell::Cell,
    collections::BTreeMap,
    fmt::Write,
    marker::PhantomData,
    rc::Rc,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
pub(crate) struct Hub {
    active: AtomicBool,
    subscribers: Mutex<BTreeMap<i64, Weak<Record>>>,
}
impl Hub {
    pub(crate) fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub(crate) fn enable(&self, record: &Arc<Record>) -> bool {
        let mut subscribers = self.subscribers.lock().unwrap();
        if record.monitor.swap(true, Ordering::AcqRel) {
            return false;
        }
        subscribers.insert(record.id, Arc::downgrade(record));
        self.active.store(true, Ordering::Release);
        true
    }
    pub(crate) fn disable(&self, record: &Record) {
        record.monitor.store(false, Ordering::Release);
        let mut subscribers = self.subscribers.lock().unwrap();
        subscribers.remove(&record.id);
        self.active
            .store(!subscribers.is_empty(), Ordering::Release);
    }
    pub(crate) fn feed(
        &self,
        record: &Record,
        args: Args<'_>,
        database: Option<u64>,
        #[cfg(feature = "lua")] script: bool,
        early: bool,
    ) {
        if !self.active() {
            return;
        }
        let Some((name, metadata)) = crate::commands::acl_metadata(args) else {
            return;
        };
        let arity = metadata[1].as_i64().expect("command arity");
        if args.len() < arity.unsigned_abs() as usize || arity > 0 && args.len() != arity as usize {
            return;
        }
        if !name.contains('|') && !(name == "command" && args.len() == 1) {
            let prefix = format!("{name}|");
            if crate::commands::acl_commands()
                .range(prefix.clone()..)
                .next()
                .is_some_and(|(child, _)| child.starts_with(&prefix))
            {
                return;
            }
        }
        let flags = metadata[2].as_array().expect("command flags");
        #[cfg(feature = "lua")]
        let runner = [
            b"EVAL".as_slice(),
            b"EVALSHA",
            b"EVAL_RO",
            b"EVALSHA_RO",
            b"FCALL",
            b"FCALL_RO",
        ]
        .iter()
        .any(|verb| args.at(0).eq_ignore_ascii_case(verb));
        #[cfg(not(feature = "lua"))]
        let runner = false;
        if early != runner
            || flags.iter().any(|flag| {
                flag == "admin" || flag == "internal" || !early && flag == "skip_monitor"
            })
        {
            return;
        }
        let mut subscribers = self.subscribers.lock().unwrap();
        subscribers.retain(|_, subscriber| {
            subscriber.upgrade().is_some_and(|subscriber| {
                subscriber.monitor.load(Ordering::Acquire)
                    && !subscriber.closed.load(Ordering::Acquire)
            })
        });
        if subscribers.is_empty() {
            self.active.store(false, Ordering::Release);
            return;
        }
        let frame: Arc<[u8]> = render(
            record,
            args,
            database,
            #[cfg(feature = "lua")]
            script,
        )
        .into();
        for subscriber in subscribers.values().filter_map(Weak::upgrade) {
            subscriber.push(frame.clone());
        }
    }
}

fn render(
    record: &Record,
    args: Args<'_>,
    database: Option<u64>,
    #[cfg(feature = "lua")] script: bool,
) -> Vec<u8> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let fields = record.fields.lock().unwrap();
    let database = database.unwrap_or(fields.db);
    let mut prefix = format!("+{}.{:06} [{database} ", now.as_secs(), now.subsec_micros());
    if {
        #[cfg(feature = "lua")]
        {
            script
        }
        #[cfg(not(feature = "lua"))]
        {
            false
        }
    } {
        prefix.push_str("lua] ");
    } else if let Some(address) = fields.remote {
        write!(&mut prefix, "{address}] ").unwrap();
    } else {
        prefix.push_str("?:0] ");
    }
    drop(fields);
    let mut out = prefix.into_bytes();
    for (index, arg) in args.tail(0).enumerate() {
        if index != 0 {
            out.push(b' ');
        }
        quoted(
            &mut out,
            if crate::diagnostics::redacted(args, index) {
                b"(redacted)"
            } else {
                arg
            },
        );
    }
    out.extend_from_slice(b"\r\n");
    out
}
fn quoted(out: &mut Vec<u8>, bytes: &[u8]) {
    const HEX: &[u8] = b"0123456789abcdef";
    out.push(b'"');
    for &byte in bytes {
        match byte {
            b'"' | b'\\' => out.extend_from_slice(&[b'\\', byte]),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\t' => out.extend_from_slice(b"\\t"),
            7 => out.extend_from_slice(b"\\a"),
            8 => out.extend_from_slice(b"\\b"),
            32..=126 => out.push(byte),
            _ => out.extend_from_slice(&[
                b'\\',
                b'x',
                HEX[(byte >> 4) as usize],
                HEX[(byte & 15) as usize],
            ]),
        }
    }
    out.push(b'"');
}

type Key = (usize, usize);
thread_local! { static OWNER: Cell<Option<Key>> = const { Cell::new(None) }; }
fn key(args: Args<'_>) -> Key {
    (args.at(0).as_ptr() as usize, args.len())
}
pub(crate) fn owned(args: Args<'_>) -> bool {
    OWNER.get() == Some(key(args))
}
/// EXEC control commands do not all pass through the data-command dispatcher.
/// This guard gives every executed child one observation, including early exits.
pub(crate) struct Command<'a> {
    args: Args<'a>,
    database: Cell<u64>,
    previous: Option<Key>,
    enabled: bool,
    thread: PhantomData<Rc<()>>,
}
impl<'a> Command<'a> {
    pub(crate) fn enter(args: Args<'a>, database: u64) -> Self {
        let enabled = crate::diagnostics::monitored();
        let previous = if enabled {
            OWNER.replace(Some(key(args)))
        } else {
            None
        };
        if enabled {
            crate::diagnostics::monitor_event(
                args,
                Some(database),
                #[cfg(feature = "lua")]
                false,
                true,
            );
        }
        Self {
            args,
            database: Cell::new(database),
            previous,
            enabled,
            thread: PhantomData,
        }
    }
    pub(crate) fn database(&self, database: u64) {
        self.database.set(database);
    }
}
impl Drop for Command<'_> {
    fn drop(&mut self) {
        if self.enabled {
            crate::diagnostics::monitor_event(
                self.args,
                Some(self.database.get()),
                #[cfg(feature = "lua")]
                false,
                false,
            );
            OWNER.set(self.previous);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{EmbeddedCommands, EmbeddedConnection, resp_codec::RespVersion};
    use nazo_state::ByteStore;

    fn frames(connection: &mut EmbeddedConnection<'_, '_>) -> Vec<(u64, String, String)> {
        let mut bytes = Vec::new();
        loop {
            let batch = connection.drain_pushes().unwrap();
            if batch.is_empty() {
                break;
            }
            bytes.extend(batch);
        }
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|line| {
                let (_, rest) = line.split_once(" [").unwrap();
                let (header, args) = rest.split_once("] ").unwrap();
                let (database, source) = header.split_once(' ').unwrap();
                (
                    database.parse().unwrap(),
                    source.to_owned(),
                    args.to_owned(),
                )
            })
            .collect()
    }
    #[test]
    fn monitor_observes_nested_commands_and_leaves_on_reset() {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let store = ByteStore::new(4);
            let runtime = EmbeddedCommands::memory(&store);
            let mut c = runtime.connect(version);
            let mut m = runtime.connect(version);
            assert_eq!(m.command(&[b"MONITOR"]).unwrap(), b"+OK\r\n");
            c.command(&[b"SET", b"line\0\"\\\n", b"value\t\r\n\x01\xff"])
                .unwrap();
            c.command(&[b"GET", b"line\0\"\\\n"]).unwrap();
            c.command(&[b"SET"]).unwrap();
            c.command(&[b"unknown-command"]).unwrap();
            c.command(&[b"CONFIG", b"GET", b"maxmemory"]).unwrap();
            c.command(&[b"AUTH", b"top-secret"]).unwrap();
            let observed = frames(&mut m);
            assert_eq!(
                observed
                    .iter()
                    .map(|row| row.2.as_str())
                    .collect::<Vec<_>>(),
                vec![
                    r#""SET" "line\x00\"\\\n" "value\t\r\n\x01\xff""#,
                    r#""GET" "line\x00\"\\\n""#,
                    r#""AUTH" "(redacted)""#
                ]
            );
            c.command(&[b"SELECT", b"2"]).unwrap();
            c.command(&[b"SET", b"selected", b"v"]).unwrap();
            c.command(&[b"SELECT", b"0"]).unwrap();
            assert_eq!(
                frames(&mut m).iter().map(|row| row.0).collect::<Vec<_>>(),
                vec![2, 2, 0]
            );
            c.command(&[b"MULTI"]).unwrap();
            c.command(&[b"SET", b"queued", b"v"]).unwrap();
            c.command(&[b"GET", b"queued"]).unwrap();
            assert_eq!(
                frames(&mut m)
                    .iter()
                    .map(|row| row.2.as_str())
                    .collect::<Vec<_>>(),
                vec![r#""MULTI""#]
            );
            c.command(&[b"EXEC"]).unwrap();
            assert_eq!(
                frames(&mut m)
                    .iter()
                    .map(|row| row.2.as_str())
                    .collect::<Vec<_>>(),
                vec![r#""SET" "queued" "v""#, r#""GET" "queued""#, r#""EXEC""#]
            );
            let script = b"redis.call('SET','lua-key','v');return redis.call('GET','lua-key')";
            c.command(&[b"EVAL", script, b"0"]).unwrap();
            let observed = frames(&mut m);
            assert_eq!(observed.len(), 3);
            assert!(observed[0].2.starts_with("\"EVAL\" "));
            assert_eq!(observed[0].1, "?:0");
            assert_eq!(
                (&observed[1].1, observed[1].2.as_str()),
                (&"lua".to_owned(), r#""SET" "lua-key" "v""#)
            );
            assert_eq!(observed[2].1, "lua");
            assert_eq!(observed[2].2, r#""GET" "lua-key""#);
            c.command(&[b"MULTI"]).unwrap();
            c.command(&[b"MONITOR"]).unwrap();
            assert_eq!(
                c.command(&[b"EXEC"]).unwrap(),
                b"*1\r\n-ERR MONITOR isn't allowed for DENY BLOCKING client\r\n"
            );
            frames(&mut m);
            assert!(m.command(&[b"MONITOR"]).unwrap().is_empty());
            assert_eq!(m.command(&[b"RESET"]).unwrap(), b"+RESET\r\n");
            c.command(&[b"SET", b"unobserved", b"v"]).unwrap();
            assert!(m.drain_pushes().unwrap().is_empty());
        }
    }
    #[test]
    fn monitor_command_order_agrees_with_concurrent_read_results() {
        let (done, receive) = std::sync::mpsc::sync_channel(1);
        let worker = std::thread::spawn(move || {
            const COUNT: usize = 1500;
            let store = ByteStore::new(16);
            let runtime = EmbeddedCommands::memory(&store);
            let mut m = runtime.connect(RespVersion::Resp2);
            runtime
                .connect(RespVersion::Resp2)
                .command(&[b"SET", b"ordered", b"0"])
                .unwrap();
            m.command(&[b"MONITOR"]).unwrap();
            let actual = std::thread::scope(|scope| {
                let writer = scope.spawn(|| {
                    let mut c = runtime.connect(RespVersion::Resp2);
                    for i in 1..=COUNT {
                        c.command(&[b"SET", b"ordered", i.to_string().as_bytes()])
                            .unwrap();
                    }
                });
                let reader = scope.spawn(|| {
                    let mut c = runtime.connect(RespVersion::Resp2);
                    (0..COUNT)
                        .map(|_| {
                            let raw = c.command(&[b"GET", b"ordered"]).unwrap();
                            String::from_utf8(raw)
                                .unwrap()
                                .lines()
                                .nth(1)
                                .unwrap()
                                .parse::<usize>()
                                .unwrap()
                        })
                        .collect::<Vec<_>>()
                });
                writer.join().unwrap();
                reader.join().unwrap()
            });
            let mut last = 0;
            let mut replay = Vec::new();
            for (_, _, args) in frames(&mut m) {
                if let Some(value) = args.strip_prefix("\"SET\" \"ordered\" \"") {
                    last = value.trim_end_matches('"').parse().unwrap();
                } else if args == "\"GET\" \"ordered\"" {
                    replay.push(last);
                }
            }
            let differences = actual.iter().zip(&replay).filter(|(a, b)| a != b).count();
            eprintln!(
                "MONITOR concurrent ordering: {} reads, {} causal inversions",
                actual.len(),
                differences
            );
            assert_eq!(actual.len(), replay.len());
            assert_eq!(differences, 0);
            done.send(()).unwrap();
        });
        receive
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("MONITOR lost a contended admission wake");
        worker.join().unwrap();
    }
    #[test]
    fn monitor_admission_releases_blocking_commands_and_admits_script_kill() {
        let (done, receive) = std::sync::mpsc::sync_channel(1);
        let worker = std::thread::spawn(move || {
            let store = ByteStore::new(4);
            let runtime = EmbeddedCommands::memory(&store);
            let mut monitor = runtime.connect(RespVersion::Resp2);
            let mut control = runtime.connect(RespVersion::Resp2);
            assert_eq!(monitor.command(&[b"MONITOR"]).unwrap(), b"+OK\r\n");
            std::thread::scope(|scope| {
                let blocked = scope.spawn(|| {
                    runtime
                        .connect(RespVersion::Resp2)
                        .command(&[b"BLPOP", b"pending", b"2"])
                        .unwrap()
                });
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
                loop {
                    if frames(&mut monitor)
                        .iter()
                        .any(|event| event.2.starts_with("\"BLPOP\""))
                    {
                        break;
                    }
                    assert!(
                        std::time::Instant::now() < deadline,
                        "BLPOP never entered MONITOR"
                    );
                    std::thread::yield_now();
                }
                assert_eq!(
                    control.command(&[b"RPUSH", b"pending", b"value"]).unwrap(),
                    b":1\r\n"
                );
                assert_eq!(
                    blocked.join().unwrap(),
                    b"*2\r\n$7\r\npending\r\n$5\r\nvalue\r\n"
                );
            });
            #[cfg(feature = "lua")]
            {
                assert_eq!(
                    control
                        .command(&[b"CONFIG", b"SET", b"busy-reply-threshold", b"1"])
                        .unwrap(),
                    b"+OK\r\n"
                );
                frames(&mut monitor);
                std::thread::scope(|scope| {
                    let running = scope.spawn(|| {
                        runtime
                            .connect(RespVersion::Resp2)
                            .command(&[b"EVAL", b"while true do end", b"0"])
                            .unwrap()
                    });
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
                    loop {
                        if frames(&mut monitor)
                            .iter()
                            .any(|event| event.2.starts_with("\"EVAL\""))
                        {
                            break;
                        }
                        assert!(
                            std::time::Instant::now() < deadline,
                            "EVAL never entered MONITOR"
                        );
                        std::thread::yield_now();
                    }
                    assert_eq!(control.command(&[b"SCRIPT", b"KILL"]).unwrap(), b"+OK\r\n");
                    let reply = running.join().unwrap();
                    assert!(
                        String::from_utf8(reply)
                            .unwrap()
                            .contains("Script killed by user")
                    );
                });
            }
            done.send(()).unwrap();
        });
        receive
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("monitor admission blocked a command's wake or SCRIPT KILL");
        worker.join().unwrap();
    }
}
