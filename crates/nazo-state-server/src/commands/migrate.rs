//! Redis key transfer. Source deletion follows each successful target reply.
use super::{
    Adapter, Args, Change, Duration, Engine, EntryRef, Instant, NativeBackend, invalid, io, resp,
};
use crate::Transport as TcpStream;
use nazo_state::{Codec, DecimalI64};
use std::{
    io::{BufRead, BufReader, BufWriter, Read, Write},
    net::ToSocketAddrs,
    sync::Mutex,
};

struct Cached {
    host: Vec<u8>,
    port: Vec<u8>,
    socket: TcpStream,
    database: Option<i64>,
    used: Instant,
}
#[derive(Default)]
pub(crate) struct Cache(Mutex<Vec<Cached>>);
impl Cache {
    fn take(&self, host: &[u8], port: &[u8]) -> Option<Cached> {
        let mut rows = self.0.lock().unwrap();
        rows.retain(|row| row.used.elapsed() < Duration::from_secs(10));
        rows.iter()
            .position(|row| row.host == host && row.port == port)
            .map(|index| rows.swap_remove(index))
    }
    fn put(&self, row: Cached) {
        let mut rows = self.0.lock().unwrap();
        rows.retain(|old| {
            (old.host != row.host || old.port != row.port)
                && old.used.elapsed() < Duration::from_secs(10)
        });
        if rows.len() == 64 {
            let index = rows
                .iter()
                .enumerate()
                .min_by_key(|(_, old)| old.used)
                .unwrap()
                .0;
            rows.swap_remove(index);
        }
        rows.push(row);
    }
}

enum MigrationOption<'a> {
    Copy,
    Replace,
    Auth(&'a [u8]),
    Auth2(&'a [u8], &'a [u8]),
    Keys,
    Invalid,
}

fn next_option<'a>(a: Args<'a>, index: &mut usize) -> Option<MigrationOption<'a>> {
    let word = a.get(*index)?;
    *index += 1;
    Some(if word.eq_ignore_ascii_case(b"COPY") {
        MigrationOption::Copy
    } else if word.eq_ignore_ascii_case(b"REPLACE") {
        MigrationOption::Replace
    } else if word.eq_ignore_ascii_case(b"AUTH") {
        let password = a.get(*index);
        *index += 1;
        password.map_or(MigrationOption::Invalid, MigrationOption::Auth)
    } else if word.eq_ignore_ascii_case(b"AUTH2") {
        let credentials = a.get(*index).zip(a.get(*index + 1));
        *index += 2;
        credentials.map_or(MigrationOption::Invalid, |(u, p)| {
            MigrationOption::Auth2(u, p)
        })
    } else if word.eq_ignore_ascii_case(b"KEYS") {
        MigrationOption::Keys
    } else {
        MigrationOption::Invalid
    })
}

pub(super) fn keys(a: Args<'_>, base: usize) -> Vec<&[u8]> {
    let mut index = base + 6;
    while let Some(option) = next_option(a, &mut index) {
        if matches!(option, MigrationOption::Keys) {
            return if a.at(base + 3).is_empty() {
                a.tail(index).collect()
            } else {
                Vec::new()
            };
        }
    }
    vec![a.at(base + 3)]
}

fn configure_timeouts(socket: &TcpStream, timeout: Duration) -> io::Result<()> {
    socket.set_read_timeout(Some(timeout))?;
    socket.set_write_timeout(Some(timeout))
}

fn connect(host: &[u8], port: &[u8], timeout: Duration) -> io::Result<TcpStream> {
    let host = std::str::from_utf8(host).map_err(io::Error::other)?;
    let port = std::str::from_utf8(port)
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|p| *p != 0)
        .ok_or_else(|| io::Error::other("invalid migration port"))?;
    let mut last = io::Error::other("unresolved migration host");
    for address in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, timeout) {
            Ok(socket) => {
                configure_timeouts(&socket, timeout)?;
                socket.set_nodelay(true)?;
                return Ok(socket);
            }
            Err(error) => last = error,
        }
    }
    Err(last)
}

pub(super) fn run(engine: &impl Engine, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    if a.len() < 6 {
        resp::wrong_arity(out, b"migrate");
        return Ok(());
    }
    let (mut copy, mut replace, mut username, mut password) = (false, false, None, None);
    let mut requested = a.range(3..4);
    let mut index = 6;
    while let Some(option) = next_option(a, &mut index) {
        match option {
            MigrationOption::Copy => copy = true,
            MigrationOption::Replace => replace = true,
            MigrationOption::Auth(p) => password = Some(p),
            MigrationOption::Auth2(u, p) => {
                username = Some(u);
                password = Some(p);
            }
            MigrationOption::Keys => {
                if !a.at(3).is_empty() {
                    resp::error(
                        out,
                        "-ERR When using MIGRATE KEYS option, the key argument must be set to the empty string",
                    );
                    return Ok(());
                }
                requested = a.skip(index);
                break;
            }
            MigrationOption::Invalid => {
                resp::error(out, "-ERR syntax error");
                return Ok(());
            }
        }
    }
    let (Ok(timeout), Ok(database)) = (DecimalI64::decode(a.at(5)), DecimalI64::decode(a.at(4)))
    else {
        resp::error(out, "-ERR value is not an integer or out of range");
        return Ok(());
    };
    let timeout = Duration::from_millis(if timeout <= 0 { 1000 } else { timeout as u64 });
    let mut locked: Vec<_> = requested.tail(0).collect();
    locked.sort_unstable();
    locked.dedup();
    let now = engine.command_time();
    let mut apply = |rows: &[Option<EntryRef<'_, [u8]>>]| -> io::Result<(Vec<nazo_state::TransactionEdit>, ())> {
        let mut edits = (0..rows.len())
            .map(|_| Change::Keep.into())
            .collect::<Vec<_>>();
        let present = requested
            .tail(0)
            .filter_map(|key| {
                let index = locked.binary_search(&key).unwrap();
                let entry = rows[index]?;
                if entry.expires_at.is_some_and(|at| at < now) {
                    return None;
                }
                Some(Transfer { key, index, entry })
            })
            .collect::<Vec<_>>();
        if present.is_empty() {
            out.extend_from_slice(b"+NOKEY\r\n");
            return Ok((edits, ()));
        }
        let target = Target {
            host: a.at(1),
            port: a.at(2),
            timeout,
            database,
            auth: password.map(|p| (username, p)),
            replace,
            cluster: engine.cluster_mode(),
        };
        let outcome = target.transfer(engine.migration_cache(), &present, now, |position| {
            if !copy {
                edits[present[position].index] = Change::Delete.into();
            }
        })?;
        outcome.write(out);
        Ok((edits, ()))
    };
    if locked.len() <= nazo_state::MAX_WRITE_KEYS {
        engine.indexed_commit(&locked, apply)
    } else {
        engine.indexed_scope(Adapter(engine).native_time_millis(), &locked, |read| {
            // Finish every source read before sending the first RESTORE.
            let rows = locked
                .iter()
                .map(|key| read.try_entry(key))
                .collect::<io::Result<Vec<_>>>()?;
            let (edits, result) = apply(&rows)?;
            Ok((
                locked
                    .iter()
                    .zip(edits)
                    .map(|(key, edit)| (key.to_vec(), edit))
                    .collect(),
                result,
            ))
        })
    }
}

enum Outcome {
    Ok,
    Rejected(Vec<u8>),
    Io(&'static str),
}

impl Outcome {
    fn write(self, out: &mut Vec<u8>) {
        match self {
            Self::Ok => out.extend_from_slice(resp::OK),
            Self::Io(message) => resp::error(out, message),
            Self::Rejected(error) => {
                out.extend_from_slice(b"-ERR Target instance replied with error: ");
                out.extend_from_slice(&error);
                out.extend_from_slice(b"\r\n");
            }
        }
    }
}

struct Target<'a> {
    host: &'a [u8],
    port: &'a [u8],
    timeout: Duration,
    database: i64,
    auth: Option<(Option<&'a [u8]>, &'a [u8])>,
    replace: bool,
    cluster: bool,
}

impl Target<'_> {
    fn transfer(
        &self,
        cache: Option<&Cache>,
        present: &[Transfer<'_>],
        now: Instant,
        mut acknowledged: impl FnMut(usize),
    ) -> io::Result<Outcome> {
        for attempt in 0..2 {
            let cached = cache.and_then(|cache| cache.take(self.host, self.port));
            let (mut socket, previous_database) = match cached {
                Some(cached) => {
                    configure_timeouts(&cached.socket, self.timeout)?;
                    (cached.socket, cached.database)
                }
                None => match connect(self.host, self.port, self.timeout) {
                    Ok(socket) => (socket, None),
                    Err(_) => {
                        return Ok(Outcome::Io(
                            "-IOERR error or timeout connecting to the client",
                        ));
                    }
                },
            };
            let select = previous_database != Some(self.database);
            let retryable = |error: &io::Error| {
                attempt == 0
                    && !matches!(
                        error.kind(),
                        io::ErrorKind::TimedOut
                            | io::ErrorKind::WouldBlock
                            | io::ErrorKind::InvalidData
                    )
            };
            // Serialize under the same source write boundary as the later deletes.
            // A concurrent SET cannot be acknowledged and then lost by the move.
            let send = send_commands(
                &mut socket,
                self.auth,
                select.then_some(self.database),
                present,
                now,
                self.replace,
                self.cluster,
            );
            if let Err(error) = send {
                if retryable(&error) {
                    continue;
                }
                return Ok(Outcome::Io(
                    "-IOERR error or timeout writing to target instance",
                ));
            }
            let mut reader = BufReader::new(socket);
            let Received {
                replies,
                rejected,
                read_failed,
            } = receive(
                &mut reader,
                self.auth.is_some(),
                select,
                present.len(),
                &mut acknowledged,
            );
            if replies == 0 && rejected.is_none() && read_failed.as_ref().is_some_and(retryable) {
                continue;
            }
            if read_failed.is_none()
                && let Some(cache) = cache
            {
                cache.put(Cached {
                    host: self.host.to_vec(),
                    port: self.port.to_vec(),
                    socket: reader.into_inner(),
                    database: rejected.is_none().then_some(self.database),
                    used: Instant::now(),
                });
            }
            return Ok(if let Some(error) = rejected {
                Outcome::Rejected(error)
            } else if read_failed.is_some() {
                Outcome::Io("-IOERR error or timeout reading to target instance")
            } else {
                Outcome::Ok
            });
        }
        unreachable!("the second transport failure returns an error reply")
    }
}

struct Transfer<'a> {
    key: &'a [u8],
    index: usize,
    entry: EntryRef<'a, [u8]>,
}

fn send_commands(
    socket: &mut TcpStream,
    auth: Option<(Option<&[u8]>, &[u8])>,
    database: Option<i64>,
    present: &[Transfer<'_>],
    now: Instant,
    replace: bool,
    cluster: bool,
) -> io::Result<()> {
    let mut writer = BufWriter::with_capacity(64 * 1024, socket);
    if let Some((username, password)) = auth {
        if let Some(username) = username {
            command(&mut writer, &[b"AUTH", username, password])?;
        } else {
            command(&mut writer, &[b"AUTH", password])?;
        }
    }
    if let Some(database) = database {
        command(&mut writer, &[b"SELECT", database.to_string().as_bytes()])?;
    }
    let verb: &[u8] = if cluster {
        b"RESTORE-ASKING"
    } else {
        b"RESTORE"
    };
    for &Transfer { key, entry, .. } in present {
        let ttl = entry
            .expires_at
            .map_or(0, |at| at.saturating_duration_since(now).as_millis().max(1))
            .to_string();
        let dump = crate::rdb::dump_at(entry.value, key, false)?;
        let args = [verb, key, ttl.as_bytes(), dump.as_slice(), b"REPLACE"];
        command(&mut writer, &args[..if replace { 5 } else { 4 }])?;
    }
    writer.flush()
}

struct Received {
    replies: usize,
    rejected: Option<Vec<u8>>,
    read_failed: Option<io::Error>,
}

fn receive(
    reader: &mut impl BufRead,
    auth: bool,
    select: bool,
    count: usize,
    mut acknowledged: impl FnMut(usize),
) -> Received {
    let mut progress = Received {
        replies: 0,
        rejected: None,
        read_failed: None,
    };
    for _ in 0..usize::from(auth) + usize::from(select) {
        match reply(reader) {
            Ok(Some(error)) if progress.rejected.is_none() => progress.rejected = Some(error),
            Ok(_) => {}
            Err(error) => {
                progress.read_failed = Some(error);
                return progress;
            }
        }
    }
    let setup_ok = progress.rejected.is_none();
    for position in 0..count {
        match reply(reader) {
            Ok(None) if setup_ok => acknowledged(position),
            Ok(Some(error)) if progress.rejected.is_none() => progress.rejected = Some(error),
            Ok(_) => {}
            Err(error) => {
                progress.read_failed = Some(error);
                break;
            }
        }
        progress.replies += 1;
    }
    progress
}

fn command(writer: &mut impl Write, arguments: &[&[u8]]) -> io::Result<()> {
    write!(writer, "*{}\r\n", arguments.len())?;
    for argument in arguments {
        write!(writer, "${}\r\n", argument.len())?;
        writer.write_all(argument)?;
        writer.write_all(b"\r\n")?;
    }
    Ok(())
}

pub(super) fn trim(engine: &impl Engine, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    if a.len() < 5 {
        resp::wrong_arity(out, b"trimslots");
        return Ok(());
    }
    if !engine.cluster_mode() {
        return engine.trim_slots(&[]);
    }
    if !a.at(1).eq_ignore_ascii_case(b"RANGES") {
        return Err(invalid("ERR missing ranges argument"));
    }
    let count = DecimalI64::decode(a.at(2))
        .map_err(|_| invalid("ERR value is not an integer or out of range"))?;
    if !(1..=16384).contains(&count) || a.len() != 3 + count as usize * 2 {
        return Err(invalid("ERR invalid number of ranges"));
    }
    if count == 16384 {
        return Err(invalid("ERR invalid number of slot ranges: 16384"));
    }
    let mut ranges = Vec::with_capacity(count as usize);
    let mut used = [false; 16384];
    for index in (3..a.len()).step_by(2) {
        let slot = |raw: &[u8]| {
            DecimalI64::decode(raw)
                .ok()
                .filter(|v| (0..16384).contains(v))
                .map(|v| v as u16)
                .ok_or_else(|| invalid("ERR Invalid or out of range slot"))
        };
        let (first, last) = (slot(a.at(index))?, slot(a.at(index + 1))?);
        if first > last {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("ERR start slot number {first} is greater than end slot number {last}"),
            ));
        }
        for slot in first..=last {
            if std::mem::replace(&mut used[usize::from(slot)], true) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("ERR Slot {slot} specified multiple times"),
                ));
            }
        }
        ranges.push((first, last));
    }
    ranges.sort_unstable();
    engine.trim_slots(&ranges)?;
    #[cfg(feature = "replication")]
    crate::replication::effects::force(&a.tail(0).collect::<Vec<_>>());
    out.extend_from_slice(resp::OK);
    Ok(())
}
fn reply(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    if Read::take(reader, 1024).read_until(b'\n', &mut line)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    if line == b"+OK\r\n" {
        return Ok(None);
    }
    if let Some(error) = line
        .strip_prefix(b"-")
        .and_then(|s| s.strip_suffix(b"\r\n"))
    {
        return Ok(Some(error.to_vec()));
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid migration reply",
    ))
}

#[cfg(test)]
#[path = "../../tests/unit/migrate.rs"]
mod tests;
