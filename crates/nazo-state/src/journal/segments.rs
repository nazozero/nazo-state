//! Experimental Linux everysec generation. Each segment carries a predecessor
//! length and its complement, followed by unmodified complete WAL frames.
use super::{Journal, TEMP_NAME, WAL_NAME, invalid};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::{FileExt, MetadataExt},
    path::{Path, PathBuf},
};
const PARTS: &str = ".nazo-parts";
const HEADER: u64 = 16;
pub(crate) struct Segment {
    pub(crate) through: u64,
    pub(crate) index: u64,
    pub(crate) offset: u64,
    pub(crate) left: usize,
}
fn part(root: &Path, index: u64) -> PathBuf {
    root.join(PARTS).join(format!("{index:016x}"))
}

pub(crate) fn anchored(root: &Path) -> io::Result<bool> {
    let base = fs::metadata(root.join(WAL_NAME))?;
    let link = fs::metadata(root.join(PARTS).join("base"))?;
    Ok((base.dev(), base.ino()) == (link.dev(), link.ino()))
}

// Under the directory lock. A stale hard link pins its inode, preventing ABA.
// Remove the anchor last. Never traverse or delete unrelated directory entries.
pub(crate) fn retire(root: &Path) -> io::Result<()> {
    let dir = root.join(PARTS);
    if !dir.try_exists()? || !dir.join("base").try_exists()? || anchored(root)? {
        return Ok(());
    }
    File::open(root)?.sync_all()?;
    clean(&dir)
}
fn clean(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let item = entry?;
        let name = item.file_name();
        if name.len() == 16 && name.as_encoded_bytes().iter().all(u8::is_ascii_hexdigit) {
            fs::remove_file(item.path())?;
        }
    }
    let directory = File::open(dir)?;
    directory.sync_all()?;
    fs::remove_file(dir.join("base"))?;
    directory.sync_all()
}

const TRASH: &str = ".nazo-retired";
#[derive(Default)]
pub(crate) struct Retire(Option<std::thread::JoinHandle<io::Result<()>>>);
impl Retire {
    fn finish(&mut self) -> io::Result<()> {
        if let Some(t) = self.0.take() {
            t.join()
                .map_err(|_| io::Error::other("segment cleanup panicked"))??;
        }
        Ok(())
    }
    pub(crate) fn detach(&mut self, root: &Path) -> io::Result<()> {
        self.finish()?;
        let dir = root.join(PARTS);
        if !dir.join("base").try_exists()? || anchored(root)? {
            return Ok(());
        }
        let trash = root.join(TRASH);
        // Publication and its directory sync precede detach under sync_gate.
        fs::rename(dir, &trash)?;
        File::open(root)?.sync_all()?;
        self.0 = Some(
            std::thread::Builder::new()
                .name("nazo-retire".into())
                .spawn(move || {
                    clean(&trash)?;
                    fs::remove_dir(trash)
                })?,
        );
        Ok(())
    }
}
impl Drop for Retire {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

pub(crate) fn prepare(root: &Path, index: u64) -> io::Result<File> {
    let dir = root.join(PARTS);
    if index == 1 {
        retire(root)?;
        if !dir.try_exists()? {
            fs::create_dir(&dir)?;
        } else if fs::read_dir(&dir)?.next().transpose()?.is_some() {
            // Never attach orphaned segments to a new root on first rotation.
            return Err(invalid("unowned WAL segment directory"));
        }
        fs::hard_link(root.join(WAL_NAME), dir.join("base"))?;
        File::open(root)?.sync_all()?;
        File::open(&dir)?.sync_all()?;
    }
    let mut file = File::options()
        .create_new(true)
        .read(true)
        .write(true)
        .open(part(root, index))?;
    file.seek(SeekFrom::Start(HEADER))?;
    File::open(dir)?.sync_all()?;
    Ok(file)
}
fn seal(next: &File, len: u64) -> io::Result<()> {
    let mut h = [0; 16];
    h[..8].copy_from_slice(&len.to_le_bytes());
    h[8..].copy_from_slice(&(!len).to_le_bytes());
    next.write_all_at(&h, 0)
}

impl Journal {
    pub(crate) fn location(&self) -> (&Path, u64, u64) {
        let (index, through) = self
            .segment
            .as_ref()
            .map_or((0, 0), |s| (s.index, s.through));
        (&self.path, index, through)
    }
    pub(crate) fn switch(&mut self, next: File, seg: Box<Segment>) -> io::Result<File> {
        let len = self.file.stream_position()?;
        let mut seg = seg;
        seg.offset = self.end()? - HEADER;
        seal(&next, len)?;
        self.segment = Some(seg);
        Ok(std::mem::replace(&mut self.file, next))
    }
    pub(super) fn active(&self) -> PathBuf {
        self.segment
            .as_ref()
            .filter(|s| s.index != 0)
            .map_or_else(|| self.path.join(WAL_NAME), |s| part(&self.path, s.index))
    }
}

// Rebuild a legacy WAL in a temporary inode. Replay validates the complete
// byte stream before replacing the root. Only the final frame may be torn.
pub(super) fn recover(root: &Path, base: &mut File) -> io::Result<Option<File>> {
    let trash = root.join(TRASH);
    if trash.try_exists()? {
        if trash.join("base").try_exists()? {
            let m = fs::metadata(trash.join("base"))?;
            if m.ino() == base.metadata()?.ino() {
                return Err(invalid("retired WAL is still active"));
            }
            File::open(root)?.sync_all()?;
            clean(&trash)?;
        }
        fs::remove_dir(trash)?;
    }
    let dir = root.join(PARTS);
    if !dir.join("base").try_exists()? {
        return Ok(None);
    }
    if !anchored(root)? {
        retire(root)?;
        return Ok(None);
    }
    let mut ids = Vec::new();
    for e in fs::read_dir(dir)? {
        let name = e?.file_name();
        if name.len() == 16
            && let Some(n) = name.to_str().and_then(|v| u64::from_str_radix(v, 16).ok())
        {
            ids.push(n);
        }
    }
    ids.sort_unstable();
    let mut dst = File::options()
        .create(true)
        .truncate(true)
        .read(true)
        .write(true)
        .open(root.join(TEMP_NAME))?;
    let mut prev = io::copy(base, &mut dst)?;
    if prev != base.metadata()?.len() {
        return Err(invalid("short WAL root"));
    }
    for (i, &id) in ids.iter().enumerate() {
        if id != 1 + i as u64 {
            return Err(invalid("missing WAL segment"));
        }
        let mut f = File::open(part(root, id))?;
        let len = f.metadata()?.len();
        if len < HEADER && i + 1 == ids.len() {
            break;
        }
        let mut h = [0; 16];
        f.read_exact(&mut h)?;
        if h[..8] != prev.to_le_bytes() || h[8..] != (!prev).to_le_bytes() {
            return Err(invalid("invalid WAL predecessor boundary"));
        }
        if io::copy(&mut f, &mut dst)? != len - HEADER {
            return Err(invalid("short segment"));
        }
        prev = len;
    }
    dst.rewind()?;
    Ok(Some(dst))
}

// Positions exclude the predecessor headers. Both readers are bounded by
// complete WAL positions sampled under the append lease. An EOF below
// that bound must have a sealed successor in this same generation.
pub(crate) struct Cursor {
    file: File,
    root: Box<Path>,
    index: u64,
    offset: u64,
}
impl Cursor {
    pub(super) fn new(j: &Journal) -> io::Result<Self> {
        Ok(Self {
            file: File::open(j.active())?,
            root: j.path.clone(),
            index: j.location().1,
            offset: j.segment.as_ref().map_or(0, |s| s.offset),
        })
    }
    pub(crate) fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            file: self.file.try_clone()?,
            root: self.root.clone(),
            index: self.index,
            offset: self.offset,
        })
    }
    fn advance(&mut self, len: u64) -> io::Result<()> {
        let mut file = File::open(part(&self.root, self.index + 1))?;
        let mut h = [0; 16];
        file.read_exact(&mut h)?;
        if h[..8] != len.to_le_bytes() || h[8..] != (!len).to_le_bytes() {
            return Err(invalid("invalid checkpoint segment boundary"));
        }
        self.offset += len - HEADER;
        self.index += 1;
        self.file = file;
        Ok(())
    }
}
impl Read for Cursor {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        loop {
            let n = self.file.read(b)?;
            if n != 0 || b.is_empty() {
                return Ok(n);
            }
            self.advance(self.file.metadata()?.len())?;
        }
    }
}
impl Seek for Cursor {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let SeekFrom::Start(pos) = to else {
            return Err(io::ErrorKind::Unsupported.into());
        };
        loop {
            let len = self.file.metadata()?.len();
            let at = pos
                .checked_sub(self.offset)
                .ok_or(io::ErrorKind::InvalidInput)?;
            if at <= len {
                self.file.seek(SeekFrom::Start(at))?;
                return Ok(pos);
            }
            self.advance(len)?;
        }
    }
}

pub(crate) const LIMIT: usize = 512 * 1024 * 1024;
impl Segment {
    pub(crate) fn base() -> Box<Self> {
        Box::new(Self {
            index: 0,
            through: 0,
            offset: 0,
            left: LIMIT,
        })
    }
}
