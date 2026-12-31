//! Checkpoint-only generations. state.wal is either NZSTLOG1 or a checksummed
//! root. A nonzero previous identifies a durable switch intent. File numbers
//! never encode a process-local shard or RandomState hash.
use super::*;

const ROOT: &[u8; 8] = b"NZSTFIX1";
pub(crate) const HEADER: u64 = 8;
pub(crate) const DIR: &str = ".nazo-fixed";

#[derive(Clone, Copy, Debug)]
pub(crate) struct Root {
    pub snapshot: u64,
    pub length: u64,
    pub previous: u64,
    pub active: u64,
    // First retained byte in the oldest WAL. After a retry this can be > HEADER.
    pub start: u64,
}

pub(crate) fn graph_generation(name: &str) -> Option<u64> {
    let (generation, hash) = name
        .strip_suffix(".tmp")
        .unwrap_or(name)
        .strip_prefix("vector-graph-")?
        .strip_suffix(".nzgr")?
        .split_once('-')?;
    if hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    generation.parse().ok()
}

// Never remove a live generation, including either side of a switch intent.
pub(crate) fn cleanup(dir: &Path, root: Option<Root>) -> io::Result<()> {
    let area = dir.join(DIR);
    if !area.symlink_metadata().is_ok_and(|m| m.is_dir())
        || fs::read(area.join("owner")).as_deref().ok() != Some(ROOT.as_slice())
    {
        return Ok(());
    }
    // Plan::prepare writes the replacement in the parent directory. It is
    // never a recovery input, even while the root still names both WALs.
    let pending = dir.join(TEMP_NAME);
    if pending.symlink_metadata().is_ok_and(|m| m.is_file()) {
        fs::remove_file(pending)?;
    }
    let keep = root.map(|r| {
        [
            wal(dir, r.active),
            wal(dir, r.previous),
            snapshot(dir, r.snapshot),
        ]
    });
    for item in fs::read_dir(&area)? {
        let entry = item?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let path = entry.path();
        if keep.as_ref().is_some_and(|live| live.contains(&path)) {
            continue;
        }
        // Only reclaim names owned by the vector snapshot writer. Keep the
        // graph for the published snapshot across a WAL switch intent.
        if let Some(id) = graph_generation(&name)
            && (name.ends_with(".tmp") || root.is_none_or(|r| r.snapshot != id))
        {
            fs::remove_file(path)?;
            continue;
        }
        if matches!(name.as_ref(), TEMP_NAME | "recover.tmp" | "root.tmp")
            || ["wal-", "snapshot-"].iter().any(|prefix| {
                name.strip_prefix(prefix)
                    .is_some_and(|n| n.parse::<u64>().is_ok())
            })
        {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

pub(crate) fn prepare(dir: &Path) -> io::Result<()> {
    let area = dir.join(DIR);
    match fs::create_dir(&area) {
        Ok(()) => {
            let mut owner = File::create_new(area.join("owner"))?;
            owner.write_all(ROOT)?;
            owner.sync_all()?;
        }
        Err(e)
            if e.kind() == io::ErrorKind::AlreadyExists
                && area.symlink_metadata()?.is_dir()
                && fs::read(area.join("owner"))? == ROOT =>
        {
            cleanup(dir, None)?
        }
        Err(e) => return Err(e),
    }
    #[cfg(not(target_os = "android"))]
    fs::hard_link(dir.join(WAL_NAME), wal(dir, 1))?;
    Ok(())
}

impl Root {
    pub(crate) fn read(dir: &Path) -> io::Result<Option<Self>> {
        let mut f = match File::open(dir.join(WAL_NAME)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                // A broken generation link is not an empty store.
                return match dir.join(DIR).symlink_metadata() {
                    Ok(_) => Err(invalid("missing fixed WAL root")),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                    Err(e) => Err(e),
                };
            }
            other => other?,
        };
        let len = f.metadata()?.len();
        if len < HEADER {
            return Err(invalid("incomplete journal header"));
        }
        let mut magic = [0; 8];
        f.read_exact(&mut magic)?;
        if &magic == MAGIC {
            return Ok(None);
        }
        if &magic != ROOT {
            return Err(invalid("unknown state root"));
        }
        if len != 52 {
            return Err(invalid("wrong fixed WAL root length"));
        }
        let mut bytes = [0; 40];
        f.read_exact(&mut bytes)?;
        let mut crc = [0; 4];
        f.read_exact(&mut crc)?;
        if crc32fast::hash(&bytes) != u32::from_le_bytes(crc) {
            return Err(invalid("corrupt fixed WAL root"));
        }
        let [snapshot, length, previous, active, start] = std::array::from_fn(|i| {
            u64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap())
        });
        if active == 0
            || previous >= active
            || snapshot
                != match previous {
                    0 => active,
                    1 => 0,
                    _ => previous,
                }
            || start < HEADER
            || (snapshot == 0 && (length != 0 || previous == 0))
            || (snapshot != 0 && length < HEADER)
        {
            return Err(invalid("invalid fixed WAL chain"));
        }
        Ok(Some(Self {
            snapshot,
            length,
            previous,
            active,
            start,
        }))
    }
    pub(crate) fn publish(self, dir: &Path) -> io::Result<()> {
        let tmp = dir.join(DIR).join("root.tmp");
        let mut f = File::create(&tmp)?;
        let bytes = [
            self.snapshot,
            self.length,
            self.previous,
            self.active,
            self.start,
        ]
        .map(u64::to_le_bytes);
        f.write_all(ROOT)?;
        f.write_all(bytes.as_flattened())?;
        f.write_all(&crc32fast::hash(bytes.as_flattened()).to_le_bytes())?;
        f.sync_all()?;
        // Android can deny hard links. On the first switch, atomically put
        // the intent at state.wal and the still-open log at wal-1 instead.
        #[cfg(target_os = "android")]
        if self.previous == 1 {
            use rustix::fs::{CWD, RenameFlags, renameat_with};
            let previous = wal(dir, 1);
            fs::rename(tmp, &previous)?;
            renameat_with(
                CWD,
                previous,
                CWD,
                dir.join(WAL_NAME),
                RenameFlags::EXCHANGE,
            )?;
            open_directory(&dir.join(DIR))?.sync_all()?;
            return open_directory(dir)?.sync_all();
        }
        install(dir, &tmp, self.previous == 0)
    }
}

pub(crate) fn wal(dir: &Path, id: u64) -> PathBuf {
    dir.join(DIR).join(format!("wal-{id}"))
}
pub(crate) fn snapshot(dir: &Path, id: u64) -> PathBuf {
    dir.join(DIR).join(format!("snapshot-{id}"))
}
fn install(dir: &Path, tmp: &Path, _final_root: bool) -> io::Result<()> {
    fs::rename(tmp, dir.join(WAL_NAME))?;
    #[cfg(test)]
    if _final_root {
        tests::at("renamed")?;
    }
    open_directory(dir)?.sync_all()
}

// Validate skipped bytes as real, checksum-valid frames. Only an active tail
// may be torn. Never concatenate a partial frame with a different file.
fn append(
    dst: &mut File,
    path: &Path,
    start: u64,
    exact: Option<u64>,
    tail: bool,
) -> io::Result<Option<u64>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    if exact.is_some_and(|n| len != n) || start > len {
        return Err(invalid("fixed WAL length mismatch"));
    }
    let mut boundary = start == HEADER;
    let torn = scan(&mut file, len, &mut |r, n, crc, end| {
        let mut h = crc32fast::Hasher::new();
        let mut left = n;
        while left > 0 {
            use std::io::BufRead;
            let bytes = r.fill_buf()?;
            let used = bytes.len().min(left);
            if used == 0 {
                return Err(invalid("short fixed WAL frame"));
            }
            h.update(&bytes[..used]);
            r.consume(used);
            left -= used;
        }
        if h.finalize() != crc {
            return Err(invalid("fixed WAL checksum mismatch"));
        }
        boundary |= end == start;
        Ok(())
    })?;
    if !boundary || (!tail && torn.is_some()) {
        return Err(invalid("incomplete sealed WAL or invalid start offset"));
    }
    let size = torn.unwrap_or(len) - start;
    file.seek(SeekFrom::Start(start))?;
    if io::copy(&mut file.take(size), dst)? != size {
        return Err(invalid("short fixed WAL copy"));
    }
    Ok(torn)
}

pub(super) fn recover(
    dir: &Path,
    root: Root,
    replay: impl FnOnce(&mut File) -> io::Result<Option<u64>>,
) -> io::Result<File> {
    let tmp = dir.join(DIR).join("recover.tmp");
    // Never follow a foreign directory or truncate an aliased scratch file.
    if !dir.join(DIR).symlink_metadata()?.is_dir() || fs::read(dir.join(DIR).join("owner"))? != ROOT
    {
        return Err(invalid("invalid generation directory"));
    }
    match fs::remove_file(&tmp) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut rebuilt = Journal::new_generation(&tmp)?;
    if root.snapshot != 0 {
        append(
            &mut rebuilt,
            &snapshot(dir, root.snapshot),
            HEADER,
            Some(root.length),
            false,
        )?;
    }
    let active = wal(dir, root.active);
    let (start, predecessor_tail) = if root.previous != 0 {
        // An empty successor also covers a crash before the descriptor swap.
        let tail = append(
            &mut rebuilt,
            &wal(dir, root.previous),
            root.start,
            None,
            active.metadata()?.len() == HEADER,
        )?;
        (HEADER, tail)
    } else {
        (root.start, None)
    };
    let torn = append(&mut rebuilt, &active, start, None, true)?;
    rebuilt.rewind()?;
    if replay(&mut rebuilt)?.is_some() {
        return Err(invalid("incomplete reconstructed WAL"));
    }
    // The scratch file is only a two-pass replay cursor. Keep the published
    // root and append to its existing active generation, even after a crash.
    #[cfg(not(target_family = "wasm"))]
    drop(rebuilt);
    // Repair the interrupted cut before new writes make the predecessor sealed.
    if let Some(end) = predecessor_tail {
        let previous = OpenOptions::new()
            .write(true)
            .open(wal(dir, root.previous))?;
        previous.set_len(end)?;
        previous.sync_data()?;
    }
    fs::remove_file(tmp)?;
    let file = OpenOptions::new().read(true).write(true).open(active)?;
    if let Some(end) = torn {
        file.set_len(end)?;
    }
    Ok(file)
}

#[cfg(test)]
#[path = "../../tests/unit/journal_fixed.rs"]
pub(crate) mod tests;
