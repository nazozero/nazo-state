//! Explicit debug maintenance uses the same atomic storage scope as scripts.
use crate::{
    engine::Engine,
    resp::{self, Args},
    session::Waiters,
};
use nazo_state::{Change, TransactionEdit, TransactionRead};
use sha1::{Digest, Sha1};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Default)]
pub(crate) enum Mode {
    #[default]
    No,
    Yes,
    Local,
}
pub(crate) static MODE: OnceLock<Mode> = OnceLock::new();
#[derive(Default)]
pub(crate) struct Debugger {
    snapshot: Mutex<Option<Snapshot>>,
}
struct Snapshot {
    file: Option<File>,
    path: PathBuf,
}
impl Drop for Snapshot {
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = std::fs::remove_file(&self.path);
    }
}
impl Snapshot {
    fn new() -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "nazo-debug-{}.snapshot",
            crate::replication::primary::id()
        ));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        Ok(Self {
            file: Some(file),
            path,
        })
    }
    fn save(&mut self, read: &dyn TransactionRead) -> io::Result<()> {
        let file = self.file.as_mut().unwrap();
        file.set_len(0)?;
        file.seek(SeekFrom::Start(0))?;
        let mut digest = Sha1::new();
        let mut write = |bytes: &[u8]| -> io::Result<()> {
            file.write_all(bytes)?;
            digest.update(bytes);
            Ok(())
        };
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let mono = Instant::now();
        write(b"NZDEBUG1")?;
        read.visit(&mut |key, entry| {
            let deadline = match entry.expires_at {
                Some(at) if at <= mono => return Ok(()),
                Some(at) => wall
                    .checked_add(at.duration_since(mono).as_nanos())
                    .ok_or_else(|| io::Error::other("snapshot deadline overflow"))?,
                None => u128::MAX,
            };
            write(&(key.len() as u64).to_le_bytes())?;
            write(&(entry.value.len() as u64).to_le_bytes())?;
            write(&deadline.to_le_bytes())?;
            write(key)?;
            write(entry.value)
        })?;
        write(&u64::MAX.to_le_bytes())?;
        file.write_all(&digest.finalize())?;
        file.sync_all()
    }
    fn load(&mut self) -> io::Result<BTreeMap<Vec<u8>, TransactionEdit>> {
        let file = self.file.as_mut().unwrap();
        file.seek(SeekFrom::Start(0))?;
        let mut decoder = Decoder {
            remaining: file.metadata()?.len(),
            file,
            digest: Sha1::new(),
        };
        if decoder.fixed::<8>()? != *b"NZDEBUG1" {
            return Err(invalid());
        }
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let mono = Instant::now();
        let mut entries = BTreeMap::new();
        loop {
            let key_len = u64::from_le_bytes(decoder.fixed()?);
            if key_len == u64::MAX {
                break;
            }
            let value_len = u64::from_le_bytes(decoder.fixed()?);
            let at = u128::from_le_bytes(decoder.fixed()?);
            let key = decoder.bytes(key_len)?;
            let value = decoder.bytes(value_len)?;
            let expires_at = if at == u128::MAX {
                None
            } else {
                if at <= wall {
                    continue;
                }
                let difference = at - wall;
                let seconds = u64::try_from(difference / 1_000_000_000).map_err(|_| invalid())?;
                let nanos = (difference % 1_000_000_000) as u32;
                Some(
                    mono.checked_add(Duration::new(seconds, nanos))
                        .ok_or_else(invalid)?,
                )
            };
            if entries
                .insert(key, Change::Put { value, expires_at }.into())
                .is_some()
            {
                return Err(invalid());
            }
        }
        if decoder.remaining != 20 {
            return Err(invalid());
        }
        let mut expected = [0; 20];
        decoder.file.read_exact(&mut expected)?;
        let actual: [u8; 20] = decoder.digest.finalize().into();
        if actual != expected {
            return Err(invalid());
        }
        Ok(entries)
    }
}
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid native debug snapshot")
}
struct Decoder<'a> {
    file: &'a mut File,
    digest: Sha1,
    remaining: u64,
}
impl Decoder<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<()> {
        self.remaining = self
            .remaining
            .checked_sub(bytes.len() as u64)
            .ok_or_else(invalid)?;
        self.file.read_exact(bytes)?;
        self.digest.update(bytes);
        Ok(())
    }
    fn fixed<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.read(&mut bytes)?;
        Ok(bytes)
    }
    fn bytes(&mut self, length: u64) -> io::Result<Vec<u8>> {
        if length > self.remaining {
            return Err(invalid());
        }
        let mut bytes = vec![0; usize::try_from(length).map_err(|_| invalid())?];
        self.read(&mut bytes)?;
        Ok(bytes)
    }
}

impl Debugger {
    fn reload(
        &self,
        db: &impl Engine,
        waiters: &Waiters,
        save: bool,
        flush: bool,
        merge: bool,
    ) -> io::Result<()> {
        let mut snapshot = self.snapshot.lock().unwrap();
        db.command_scope(|read| {
            if save {
                let mut replacement = Snapshot::new()?;
                replacement.save(read)?;
                *snapshot = Some(replacement);
            }
            let mut entries = snapshot.as_mut().ok_or(io::ErrorKind::NotFound)?.load()?;
            if flush {
                read.visit(&mut |key, _| {
                    entries.entry(key.to_vec()).or_insert(Change::Delete.into());
                    Ok(())
                })?;
            } else if !merge {
                for key in entries.keys() {
                    if read.entry(key).is_some() {
                        return Err(io::Error::other("duplicate snapshot key"));
                    }
                }
            }
            // Every Lua invocation obtains this same keyspace scope before its
            // VM. Reconstruct captured library state on the next invocation.
            #[cfg(feature = "lua")]
            waiters.scripts.reload_functions();
            Ok((entries.into_iter().collect(), ()))
        })?;
        waiters.search.invalidate();
        Ok(())
    }
}

pub(crate) fn command(
    db: &impl Engine,
    local: bool,
    args: Args<'_>,
    waiters: &Waiters,
    out: &mut Vec<u8>,
) -> bool {
    if !args.at(0).eq_ignore_ascii_case(b"DEBUG") {
        return false;
    }
    if args.len() < 2 {
        resp::wrong_arity(out, b"debug");
        return true;
    }
    if !matches!(MODE.get().copied().unwrap_or_default(), Mode::Yes)
        && !(matches!(MODE.get(), Some(Mode::Local)) && local)
    {
        resp::error(
            out,
            "-ERR DEBUG command not allowed. If the enable-debug-command option is set to \"local\", you can run it from a local connection, otherwise you need to set this option in the configuration file, and then restart the server.",
        );
        return true;
    }
    if args.at(1).eq_ignore_ascii_case(b"SET-ACTIVE-EXPIRE") && args.len() == 3 {
        // Redis uses atoi here, including a nonnumeric value becoming zero.
        let raw = args.at(2).trim_ascii_start();
        let raw = raw
            .strip_prefix(b"-")
            .or_else(|| raw.strip_prefix(b"+"))
            .unwrap_or(raw);
        db.set_active_expiry(
            raw.iter()
                .take_while(|b| b.is_ascii_digit())
                .any(|b| *b != b'0'),
        );
        out.extend_from_slice(resp::OK);
    } else if args.at(1).eq_ignore_ascii_case(b"RELOAD") {
        let (mut save, mut flush, mut merge) = (true, true, false);
        for option in args.tail(2) {
            if option.eq_ignore_ascii_case(b"NOSAVE") {
                save = false;
            } else if option.eq_ignore_ascii_case(b"NOFLUSH") {
                flush = false;
            } else if option.eq_ignore_ascii_case(b"MERGE") {
                merge = true;
            } else {
                resp::error(
                    out,
                    "-ERR DEBUG RELOAD only supports the MERGE, NOFLUSH and NOSAVE options.",
                );
                return true;
            }
        }
        match waiters.debugger.reload(db, waiters, save, flush, merge) {
            Ok(()) => out.extend_from_slice(resp::OK),
            Err(error) => {
                eprintln!("DEBUG RELOAD: {error}");
                resp::error(
                    out,
                    "-ERR Error trying to load the RDB dump, check server logs.",
                );
            }
        }
    } else {
        out.extend_from_slice(b"-ERR unknown subcommand or wrong number of arguments for '");
        out.extend_from_slice(args.at(1));
        out.extend_from_slice(b"'. Try DEBUG HELP.\r\n");
    }
    true
}
