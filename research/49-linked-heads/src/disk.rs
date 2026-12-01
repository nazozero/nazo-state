//! Fixed canonical names, complete immutable bucket afterimages and local generations.
use crate::format::{Bucket, decode, encode};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

type Inode = (u64, u64);
type Opened = (Disk, Vec<Bucket>);

fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, msg)
}

fn geometry(count: u32, schema: u64) -> io::Result<Vec<u8>> {
    if count == 0 {
        return Err(io::Error::new(ErrorKind::InvalidInput, "zero buckets"));
    }
    let mut bytes = b"NZDIR\0\0\x01".to_vec();
    bytes.extend(count.to_le_bytes());
    bytes.extend(schema.to_le_bytes());
    bytes.extend(crc32fast::hash(&bytes).to_le_bytes());
    Ok(bytes)
}

fn unlink_optional(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn sync_parent(path: &Path) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    File::open(parent)?.sync_all()
}

pub(crate) struct Disk {
    path: PathBuf,
    directory: File,
    count: u32,
    schema: u64,
    poisoned: AtomicBool,
}

impl Disk {
    fn lock(path: &Path, count: u32, schema: u64) -> io::Result<Self> {
        let directory = File::open(path)?;
        directory.try_lock()?;
        Ok(Self {
            path: path.to_owned(),
            directory,
            count,
            schema,
            poisoned: false.into(),
        })
    }
    fn head(&self, bucket: u32) -> PathBuf {
        self.path.join(format!("h-{bucket}"))
    }
    fn work(&self, bucket: u32) -> PathBuf {
        self.path.join(format!("work-{bucket}"))
    }

    pub(crate) fn create(path: &Path, count: u32, schema: u64) -> io::Result<Opened> {
        Self::create_with(path, count, schema, |_| Ok(()))
    }

    pub(crate) fn create_with(
        path: &Path,
        count: u32,
        schema: u64,
        mut hook: impl FnMut(&str) -> io::Result<()>,
    ) -> io::Result<Opened> {
        let config = geometry(count, schema)?;
        fs::create_dir(path)?;
        // Format can only exist after the parent name has been sealed.
        sync_parent(path)?;
        let disk = Self::lock(path, count, schema)?;
        let mut buckets = Vec::new();
        for id in 0..count {
            let empty = Bucket {
                id,
                generation: 0,
                entries: BTreeMap::new(),
            };
            let mut file = File::create_new(disk.head(id))?;
            file.write_all(&encode(schema, std::slice::from_ref(&empty))?)?;
            file.sync_all()?;
            buckets.push(empty);
        }
        // Reuse a bounded staging name. A surviving FORMAT must imply that its
        // contents were synchronized even when the creator died before returning.
        let staging = disk.work(0);
        let mut manifest = File::create_new(&staging)?;
        manifest.write_all(&config)?;
        hook("config-write")?;
        manifest.sync_all()?;
        hook("config-data")?;
        fs::rename(staging, path.join("FORMAT"))?;
        hook("config-name")?;
        disk.directory.sync_all()?;
        Ok((disk, buckets))
    }

    pub(crate) fn open(path: &Path, count: u32, schema: u64) -> io::Result<Opened> {
        Self::open_with(path, count, schema, |_, _| Ok(()))
    }

    pub(crate) fn open_with(
        path: &Path,
        count: u32,
        schema: u64,
        mut hook: impl FnMut(&str, u32) -> io::Result<()>,
    ) -> io::Result<Opened> {
        let config = geometry(count, schema)?;
        let disk = Self::lock(path, count, schema)?;
        if fs::read(path.join("FORMAT"))? != config {
            return Err(invalid("store geometry or schema mismatch"));
        }
        let mut objects: HashMap<Inode, Vec<Bucket>> = HashMap::new();
        let mut heads = Vec::new();
        let mut winners = HashMap::<u32, (u64, Inode)>::new();
        let mut identities = HashMap::new();
        for id in 0..count {
            let mut file = File::open(disk.head(id))?;
            let stat = file.metadata()?;
            if !stat.is_file() {
                return Err(invalid("expected regular head"));
            }
            let inode = (stat.dev(), stat.ino());
            if let std::collections::hash_map::Entry::Vacant(e) = objects.entry(inode) {
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes)?;
                let frames = decode(schema, &bytes)?;
                for b in &frames {
                    if b.id >= count {
                        return Err(invalid("bucket outside geometry"));
                    }
                    if identities.insert((b.id, b.generation), inode).is_some() {
                        return Err(invalid("generation has two physical owners"));
                    }
                    let winner = winners.entry(b.id).or_insert((b.generation, inode));
                    if b.generation > winner.0 {
                        *winner = (b.generation, inode);
                    }
                }
                e.insert(frames);
            }
            if objects[&inode].binary_search_by_key(&id, |b| b.id).is_err() {
                return Err(invalid("canonical head missing its own member"));
            }
            heads.push(inode);
        }

        // In a reachable partial publication at least one member name stays put.
        // Never use a source name that this repair may itself replace.
        let mut pins = HashMap::new();
        for (id, &inode) in (0..count).zip(&heads) {
            if winners[&id].1 == inode {
                pins.insert(inode, id);
            }
        }
        if winners.values().any(|(_, ino)| !pins.contains_key(ino)) {
            return Err(invalid("winning object lacks stationary member name"));
        }
        for id in 0..count {
            let staging = disk.work(id);
            unlink_optional(&staging)?;
            let winner = winners[&id].1;
            if heads[id as usize] != winner {
                fs::hard_link(disk.head(pins[&winner]), &staging)?;
                hook("repair-link", id)?;
                fs::rename(&staging, disk.head(id))?;
                hook("repair-rename", id)?;
            }
        }
        // SIGKILL may leave unfenced cached names even when all heads look normal.
        disk.directory.sync_all()?;
        hook("repair-seal", 0)?;
        let mut current: Vec<_> = objects
            .into_iter()
            .flat_map(|(inode, frames)| {
                frames
                    .into_iter()
                    .filter(|b| winners[&b.id].1 == inode)
                    .collect::<Vec<_>>()
            })
            .collect();
        current.sort_unstable_by_key(|b| b.id);
        Ok((disk, current))
    }

    pub(crate) fn healthy(&self) -> io::Result<()> {
        if self.poisoned.load(Ordering::Acquire) {
            Err(io::Error::other("publication uncertain; reopen required"))
        } else {
            Ok(())
        }
    }

    // The typed layer holds sorted exclusive guards for the read/write set and
    // increments each changed bucket once. No caller may race the same bucket.
    pub(crate) fn publish(&self, after: &[Bucket]) -> io::Result<()> {
        self.publish_with(after, |_, _| Ok(()))
    }

    pub(crate) fn publish_with(
        &self,
        after: &[Bucket],
        mut hook: impl FnMut(&str, u32) -> io::Result<()>,
    ) -> io::Result<()> {
        self.healthy()?;
        let bytes = encode(self.schema, after)?;
        if after
            .iter()
            .any(|b| b.id >= self.count || b.generation == 0)
        {
            return Err(invalid("invalid next state"));
        }
        let first = after[0].id;
        let start = self.work(first);
        let result = (|| {
            let mut file = File::create_new(&start)?;
            hook("create", first)?;
            file.write_all(&bytes)?;
            hook("write", first)?;
            file.sync_all()?;
            hook("data", first)?;
            for b in &after[1..] {
                fs::hard_link(&start, self.work(b.id))?;
                hook("link", b.id)?;
            }
            for b in after {
                fs::rename(self.work(b.id), self.head(b.id))?;
                hook("rename", b.id)?;
            }
            self.directory.sync_all()?;
            hook("seal", first)?;
            Ok(())
        })();
        if result.is_err() {
            self.poisoned.store(true, Ordering::Release);
        }
        result
    }
}

impl Disk {
    pub(crate) fn owner_file(&self, id: u32) -> io::Result<File> {
        self.healthy()?;
        if id >= self.count {
            return Err(invalid("bucket outside geometry"));
        }
        File::open(self.head(id))
    }
    pub(crate) fn schema(&self) -> u64 {
        self.schema
    }
    pub(crate) fn directory_id(&self) -> io::Result<(u64, u64)> {
        let m = self.directory.metadata()?;
        Ok((m.dev(), m.ino()))
    }
}
impl Drop for Disk {
    fn drop(&mut self) {
        // A concurrent fork before exec may briefly inherit this open file description.
        // Release the cooperative lock at the end of this owning handle's lifetime.
        let _ = self.directory.unlock();
    }
}
