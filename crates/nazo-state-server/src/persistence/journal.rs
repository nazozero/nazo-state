use super::*;
use crate::{
    database::Database,
    resp::Frame,
    session::{Delivery, Session},
};

pub(super) struct Journal {
    pub(super) base: PathBuf,
    pub(super) incr: PathBuf,
    manifest: PathBuf,
    writer: File,
    pub(super) size: u64,
    pub(super) offset: i64,
}
impl Journal {
    pub(super) fn create(options: &Options) -> io::Result<Self> {
        static GENERATION: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros() as u64;
        let previous = GENERATION.fetch_max(now, Ordering::Relaxed);
        let generation = if previous < now {
            now
        } else {
            GENERATION.fetch_add(1, Ordering::Relaxed) + 1
        };
        let directory = options.directory.join(&options.appenddirname);
        fs::create_dir_all(&directory)?;
        let incr = directory.join(format!("{}.{generation}.incr.aof", options.appendfilename));
        let writer = OpenOptions::new()
            .create_new(true)
            .append(true)
            .open(&incr)?;
        sync_directory(&directory)?;
        Ok(Self {
            base: directory.join(format!("{}.{generation}.base.rdb", options.appendfilename)),
            incr,
            manifest: directory.join(format!("{}.manifest", options.appendfilename)),
            writer,
            size: 0,
            offset: 0,
        })
    }
    pub(super) fn open(options: &Options) -> io::Result<Option<Self>> {
        let directory = options.directory.join(&options.appenddirname);
        let manifest = directory.join(format!("{}.manifest", options.appendfilename));
        let Some((base, increments)) = read_manifest(&manifest)? else {
            return Ok(None);
        };
        let Some(incr) = increments.last() else {
            return Ok(None);
        };
        let writer = OpenOptions::new().append(true).open(incr)?;
        let size = writer.metadata()?.len()
            + base
                .as_ref()
                .map_or(Ok(0), |p| fs::metadata(p).map(|m| m.len()))?;
        Ok(Some(Self {
            base: base.unwrap_or_else(|| {
                directory.join(format!("{}.0.base.rdb", options.appendfilename))
            }),
            incr: incr.clone(),
            manifest,
            writer,
            size,
            offset: 0,
        }))
    }
    pub(super) fn append(&mut self, bytes: &[u8], offset: i64) -> io::Result<()> {
        self.writer.write_all(bytes)?;
        self.size = self.size.saturating_add(bytes.len() as u64);
        self.offset = offset;
        Ok(())
    }
    pub(super) fn sync(&mut self) -> io::Result<()> {
        self.writer.sync_all()
    }
    pub(super) fn sync_handle(&self) -> io::Result<File> {
        self.writer.try_clone()
    }
    pub(super) fn install(&mut self, snapshot: &[u8]) -> io::Result<Vec<PathBuf>> {
        atomic_write(&self.base, snapshot)?;
        self.size = self.size.saturating_add(snapshot.len() as u64);
        self.publish()
    }
    /// The caller keeps appends excluded only for the durable manifest switch.
    /// The potentially large base file is written before entering this boundary.
    pub(super) fn publish(&self) -> io::Result<Vec<PathBuf>> {
        let obsolete = read_manifest(&self.manifest)?
            .map(|(base, increments)| base.into_iter().chain(increments).collect::<Vec<_>>())
            .unwrap_or_default();
        self.writer.sync_all()?;
        atomic_write(&self.manifest, manifest(&self.base, &self.incr).as_bytes())?;
        Ok(obsolete
            .into_iter()
            .filter(|path| path != &self.base && path != &self.incr)
            .collect())
    }
}
pub(super) fn cleanup(paths: Vec<PathBuf>) {
    let mut parents = std::collections::BTreeSet::new();
    for path in paths {
        match fs::remove_file(&path) {
            Ok(()) => {
                if let Some(parent) = path.parent() {
                    parents.insert(parent.to_path_buf());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => eprintln!("AOF history cleanup {}: {error}", path.display()),
        }
    }
    for parent in parents {
        if let Err(error) = sync_directory(&parent) {
            eprintln!("AOF history cleanup sync: {error}");
        }
    }
}
pub(super) fn manifest(base: &Path, incr: &Path) -> String {
    format!(
        "file {} seq 1 type b\nfile {} seq 1 type i\n",
        quote(base.file_name().unwrap().as_encoded_bytes()),
        quote(incr.file_name().unwrap().as_encoded_bytes())
    )
}
fn quote(bytes: &[u8]) -> String {
    if bytes
        .iter()
        .all(|&b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\'' | b'\\'))
    {
        return String::from_utf8(bytes.to_vec()).unwrap();
    }
    let mut text = String::from("\"");
    for &byte in bytes {
        match byte {
            b'"' => text.push_str("\\\""),
            b'\\' => text.push_str("\\\\"),
            b'\n' => text.push_str("\\n"),
            b'\r' => text.push_str("\\r"),
            b'\t' => text.push_str("\\t"),
            0x20..=0x7e => text.push(char::from(byte)),
            _ => {
                use std::fmt::Write;
                write!(text, "\\x{byte:02x}").unwrap();
            }
        }
    }
    text.push('"');
    text
}
/// Redis manifests use sdssplitargs quoting, including byte escapes; JSON
/// escaping would misread non-ASCII names and several control characters.
fn fields(line: &[u8]) -> io::Result<Vec<Vec<u8>>> {
    let invalid = || io::Error::other("invalid AOF manifest quoting");
    let mut fields = Vec::new();
    let mut index = 0;
    while index < line.len() {
        while line.get(index).is_some_and(u8::is_ascii_whitespace) {
            index += 1;
        }
        if index == line.len() {
            break;
        }
        let mut word = Vec::new();
        let mut quote = None;
        while let Some(&byte) = line.get(index) {
            index += 1;
            match quote {
                None if byte.is_ascii_whitespace() => break,
                None if matches!(byte, b'"' | b'\'') => quote = Some(byte),
                Some(q) if byte == q => {
                    if line.get(index).is_some_and(|b| !b.is_ascii_whitespace()) {
                        return Err(invalid());
                    }
                    quote = None;
                    break;
                }
                Some(b'"') if byte == b'\\' => {
                    let &escaped = line.get(index).ok_or_else(invalid)?;
                    index += 1;
                    let hex = |b: u8| char::from(b).to_digit(16).map(|v| v as u8);
                    if escaped == b'x'
                        && let Some(pair) = line.get(index..index + 2)
                        && let (Some(a), Some(b)) = (hex(pair[0]), hex(pair[1]))
                    {
                        word.push(a * 16 + b);
                        index += 2;
                    } else {
                        word.push(match escaped {
                            b'n' => b'\n',
                            b'r' => b'\r',
                            b't' => b'\t',
                            b'b' => 8,
                            b'a' => 7,
                            b => b,
                        });
                    }
                }
                Some(b'\'') if byte == b'\\' && line.get(index) == Some(&b'\'') => {
                    word.push(b'\'');
                    index += 1;
                }
                _ => word.push(byte),
            }
        }
        if quote.is_some() {
            return Err(invalid());
        }
        fields.push(word);
    }
    Ok(fields)
}
fn read_manifest(path: &Path) -> io::Result<Option<(Option<PathBuf>, Vec<PathBuf>)>> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut base = None;
    let mut increments = Vec::new();
    let mut last_seq = 0;
    for line in text
        .lines()
        .filter(|s| !s.trim().is_empty() && !s.starts_with('#'))
    {
        let fields = fields(line.as_bytes())?;
        if fields.len() < 6 || fields.len() % 2 != 0 {
            return Err(io::Error::other("invalid AOF manifest"));
        }
        let get = |name: &[u8]| {
            fields
                .chunks_exact(2)
                .rev()
                .find(|pair| pair[0].eq_ignore_ascii_case(name))
                .map(|pair| pair[1].as_slice())
                .ok_or_else(|| io::Error::other("incomplete AOF manifest record"))
        };
        let name = filename(get(b"file")?).map_err(io::Error::other)?;
        let sequence = std::str::from_utf8(get(b"seq")?)
            .map_err(io::Error::other)?
            .parse::<u64>()
            .map_err(io::Error::other)?;
        if sequence == 0 {
            return Err(io::Error::other("invalid AOF sequence"));
        }
        let file = path.parent().unwrap().join(name);
        match get(b"type")? {
            b"b" if base.is_none() => base = Some(file),
            b"i" if increments.is_empty() || sequence > last_seq => {
                increments.push(file);
                last_seq = sequence;
            }
            b"h" => {}
            _ => return Err(io::Error::other("invalid AOF file order")),
        }
    }
    Ok(Some((base, increments)))
}

pub(super) fn recover(db: &impl Engine, shared: &Waiters, options: &Options) -> io::Result<()> {
    let _replay = crate::replication::Replay::enter();
    if options.appendonly {
        let directory = options.directory.join(&options.appenddirname);
        let path = directory.join(format!("{}.manifest", options.appendfilename));
        if let Some((base, increments)) = read_manifest(&path)? {
            if let Some(base) = base {
                let bytes = fs::read(&base)?;
                if !bytes.starts_with(b"REDIS") {
                    db.flush(None)?;
                }
                replay_file(
                    db,
                    shared,
                    &base,
                    &bytes,
                    options.load_truncated && increments.is_empty(),
                )?;
            } else {
                db.flush(None)?;
            }
            for (index, path) in increments.iter().enumerate() {
                replay_file(
                    db,
                    shared,
                    path,
                    &fs::read(path)?,
                    options.load_truncated && index + 1 == increments.len(),
                )?;
            }
            // Consolidate a foreign manifest containing several increments so
            // future appends and rewrites retain its complete accepted prefix.
            if Journal::open(options)?.is_none() {
                cleanup(Journal::create(options)?.install(&snapshot(db)?)?);
            }
        } else {
            let legacy = options.directory.join(&options.appendfilename);
            if legacy.is_file() {
                db.flush(None)?;
                replay_file(
                    db,
                    shared,
                    &legacy,
                    &fs::read(&legacy)?,
                    options.load_truncated,
                )?;
            }
            cleanup(Journal::create(options)?.install(&snapshot(db)?)?);
        }
        db.barrier()?;
    } else if !db.native_durable() {
        let path = options.directory.join(&options.filename);
        if path.is_file() {
            crate::replication::rdb::install(db, &fs::read(path)?, shared.databases, || {
                shared.scripts.reload_functions()
            })?;
        }
    }
    Ok(())
}

fn replay_file(
    db: &impl Engine,
    shared: &Waiters,
    path: &Path,
    bytes: &[u8],
    allow_truncated: bool,
) -> io::Result<()> {
    let preamble = if bytes.starts_with(b"REDIS") {
        crate::replication::rdb::install_prefix(db, bytes, shared.databases, || {
            shared.scripts.reload_functions()
        })?
    } else {
        0
    };
    let accepted = preamble + replay(db, shared, &bytes[preamble..], allow_truncated)?;
    if accepted != bytes.len() {
        let file = OpenOptions::new().write(true).open(path)?;
        file.set_len(accepted as u64)?;
        file.sync_all()?;
    }
    Ok(())
}

fn replay(
    db: &impl Engine,
    shared: &Waiters,
    bytes: &[u8],
    allow_truncated: bool,
) -> io::Result<usize> {
    let mut session = Session::default();
    let broker = nazo_state::pubsub::PubSub::default();
    let mut delivery = Delivery::new(&broker, shared);
    let mut decoder = resp::Decoder::default();
    let mut offset = 0;
    let mut transaction = None;
    while offset < bytes.len() {
        let input = &bytes[offset..];
        if input[0] == b'#' {
            offset += input
                .iter()
                .position(|&b| b == b'\n')
                .map_or(input.len(), |n| n + 1);
            continue;
        }
        if input[0] != b'*' {
            return Err(io::Error::other("invalid AOF frame"));
        }
        let Some(frame) = decoder.parse(input).map_err(io::Error::other)? else {
            return if allow_truncated {
                Ok(transaction.unwrap_or(offset))
            } else {
                Err(io::Error::other("truncated AOF command"))
            };
        };
        let Frame::Command(end) = frame else {
            return Err(io::Error::other("invalid AOF frame"));
        };
        let args = decoder.command(input);
        let _clock = crate::command_clock::CommandClock::enter();
        let mut out = Vec::new();
        if let Some(done) = session.transaction(db, args, &mut out, &mut delivery, 0) {
            done?;
        } else if args.at(0).eq_ignore_ascii_case(b"SELECT")
            || args.at(0).eq_ignore_ascii_case(b"PING")
        {
            if !session.control(db, args, &mut out, &mut delivery, 0)? {
                crate::engine::execute_version(
                    &Database::new(db, session.db),
                    args,
                    &mut out,
                    RespVersion::Resp2,
                )?;
            }
        } else {
            session.replay_command(db, args, &mut out, &mut delivery)?;
        }
        if args.at(0).eq_ignore_ascii_case(b"MULTI") {
            transaction = Some(offset);
        } else if args.at(0).eq_ignore_ascii_case(b"EXEC")
            || args.at(0).eq_ignore_ascii_case(b"DISCARD")
        {
            transaction = None;
        }
        if !valid_reply(&out) {
            return Err(io::Error::other(format!(
                "AOF replay failed: {}",
                String::from_utf8_lossy(&out)
            )));
        }
        offset += end;
        decoder.consumed(0);
    }
    if let Some(start) = transaction {
        return if allow_truncated {
            Ok(start)
        } else {
            Err(io::Error::other("truncated AOF transaction"))
        };
    }
    Ok(offset)
}
fn valid_reply(bytes: &[u8]) -> bool {
    fn valid(frame: &crate::resp_codec::Frame<'_>, nested: bool) -> bool {
        match frame {
            crate::resp_codec::Frame::Error(error) => {
                nested
                    && !error.starts_with(b"ERR unknown command")
                    && !error.starts_with(b"ERR unsupported")
                    && !error.starts_with(b"ERR wrong number")
                    && !error.starts_with(b"EXECABORT")
            }
            crate::resp_codec::Frame::Array(rows) => rows.iter().all(|row| valid(row, true)),
            _ => true,
        }
    }
    crate::resp_codec::decode(bytes, RespVersion::Resp2, Default::default())
        .ok()
        .flatten()
        .is_some_and(|(frame, n)| n == bytes.len() && valid(&frame, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_uses_redis_byte_quoting() {
        for name in [
            b"appendonly.aof".as_slice(),
            b"space and\tline\n\"quote",
            "备份.aof".as_bytes(),
        ] {
            assert_eq!(fields(quote(name).as_bytes()).unwrap(), [name]);
        }
        assert_eq!(
            fields(br#"file 'has space' seq 1 type b"#).unwrap()[1],
            b"has space"
        );
        for malformed in [
            b"\"unterminated".as_slice(),
            b"\"closed\"suffix",
            b"'unterminated",
        ] {
            assert!(fields(malformed).is_err());
        }
    }

    #[test]
    fn manifest_switch_reclaims_only_the_old_generation() -> io::Result<()> {
        let directory =
            std::env::temp_dir().join(format!("nazo-aof-{}", crate::replication::primary::id()));
        fs::create_dir_all(&directory)?;
        let options = Options {
            directory: directory.clone(),
            appendfilename: "有 空格.aof".into(),
            ..Default::default()
        };
        let mut previous = Journal::create(&options)?;
        assert!(previous.install(b"first base")?.is_empty());
        previous.append(b"first increment", 1)?;
        previous.sync()?;
        let old = vec![previous.base.clone(), previous.incr.clone()];
        let mut next = Journal::create(&options)?;
        next.append(b"accepted suffix", 2)?;
        let obsolete = next.install(b"second base")?;
        assert_eq!(obsolete, old);
        assert!(old.iter().all(|p| p.is_file()));
        drop(previous);
        cleanup(obsolete);
        assert!(old.iter().all(|p| !p.exists()));
        let (base, increments) = read_manifest(&next.manifest)?.unwrap();
        assert_eq!(base.as_ref(), Some(&next.base));
        assert_eq!(increments, [next.incr.clone()]);
        assert_eq!(fs::read(next.incr.clone())?, b"accepted suffix");
        drop(next);
        fs::remove_dir_all(directory)?;
        Ok(())
    }
}
