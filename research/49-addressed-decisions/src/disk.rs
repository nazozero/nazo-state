use super::*;
use std::cell::Cell;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub struct Disk {
    path: PathBuf,
    directory: File,
    leaves: u32,
    id: [u8; 16],
    poisoned: Cell<bool>,
}

fn geometry(leaves: u32) -> io::Result<()> {
    if !leaves.is_power_of_two() || leaves > 1 << 30 {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "invalid leaf count",
        ));
    }
    Ok(())
}

fn format(id: &[u8; 16], leaves: u32, schema: u64) -> Vec<u8> {
    let mut out = b"NZHOME\0\x02".to_vec();
    out.extend(id);
    out.extend(leaves.to_le_bytes());
    out.extend(schema.to_le_bytes());
    seal(&mut out, 0);
    out
}

impl Disk {
    pub fn create(path: &Path, leaves: u32, schema: u64) -> io::Result<Self> {
        geometry(leaves)?;
        let mut id = [0; 16];
        File::open("/dev/urandom")?.read_exact(&mut id)?;
        fs::create_dir(path)?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        File::open(parent)?.sync_all()?;
        let directory = File::open(path)?;
        directory.try_lock()?;
        let disk = Self {
            path: path.to_owned(),
            directory,
            leaves,
            id,
            poisoned: Cell::new(false),
        };
        for home in 1..2 * leaves {
            let mut file = File::create_new(disk.home(home))?;
            file.write_all(&encode(&id, home, &Rows::new())?)?;
            file.sync_all()?;
        }
        let mut config = File::create_new(path.join("FORMAT"))?;
        config.write_all(&format(&id, leaves, schema))?;
        config.sync_all()?;
        disk.directory.sync_all()?;
        Ok(disk)
    }

    pub fn open(path: &Path, leaves: u32, schema: u64) -> io::Result<Self> {
        Self::open_checked(path, leaves, schema, |_, _| Ok(()))
    }

    pub(crate) fn open_checked(
        path: &Path,
        leaves: u32,
        schema: u64,
        mut validate: impl FnMut(&[u8], &Record) -> io::Result<()>,
    ) -> io::Result<Self> {
        geometry(leaves)?;
        let directory = File::open(path)?;
        directory.try_lock()?;
        let raw = fs::read(path.join("FORMAT"))?;
        let mut input = checked(&raw, 0)?;
        if take(&mut input, 8)? != b"NZHOME\0\x02" {
            return Err(invalid("unknown format"));
        }
        let id = word(&mut input)?;
        if raw != format(&id, leaves, schema) {
            return Err(invalid("schema or geometry mismatch"));
        }
        let disk = Self {
            path: path.to_owned(),
            directory,
            leaves,
            id,
            poisoned: Cell::new(false),
        };
        let mut seen = BTreeSet::new();
        for home in 1..2 * leaves {
            for (key, row) in disk.load(home)? {
                validate(&key, &row)?;
                if !seen.insert((key, row.revision)) {
                    return Err(invalid("duplicate key revision"));
                }
            }
        }
        // A process death can leave a visible rename whose directory was never fenced.
        disk.directory.sync_all()?;
        Ok(disk)
    }

    fn home(&self, home: u32) -> PathBuf {
        self.path.join(format!("h-{home}"))
    }

    fn healthy(&self) -> io::Result<()> {
        if self.poisoned.get() {
            return Err(io::Error::other("uncertain update, reopen required"));
        }
        Ok(())
    }

    fn load(&self, home: u32) -> io::Result<Rows> {
        fs::read(self.home(home))
            .and_then(|raw| decode(&raw, &self.id, home, self.leaves))
            .inspect_err(|_| self.poisoned.set(true))
    }

    fn load_for_keys<'a>(
        &self,
        keys: impl Iterator<Item = &'a Vec<u8>>,
    ) -> io::Result<BTreeMap<u32, Rows>> {
        let homes: BTreeSet<u32> = keys.flat_map(|key| path_for(key, self.leaves)).collect();
        homes
            .into_iter()
            .map(|home| Ok((home, self.load(home)?)))
            .collect()
    }

    fn latest<'a>(
        &self,
        key: &[u8],
        images: &'a BTreeMap<u32, Rows>,
    ) -> io::Result<Option<&'a Record>> {
        let mut winner: Option<&Record> = None;
        let mut versions = BTreeSet::new();
        for home in path_for(key, self.leaves) {
            if let Some(row) = images[&home].get(key) {
                if !versions.insert(row.revision) {
                    self.poisoned.set(true);
                    return Err(invalid("duplicate key revision"));
                }
                if winner.is_none_or(|r| r.revision < row.revision) {
                    winner = Some(row);
                }
            }
        }
        Ok(winner)
    }

    pub fn get(&self, key: &[u8]) -> io::Result<Option<Record>> {
        self.healthy()?;
        // Keep the winner alone as each path member is consumed.
        let mut winner: Option<Record> = None;
        let mut versions = BTreeSet::new();
        for home in path_for(key, self.leaves) {
            if let Some(row) = self.load(home)?.remove(key) {
                if !versions.insert(row.revision) {
                    self.poisoned.set(true);
                    return Err(invalid("duplicate key revision"));
                }
                if winner.as_ref().is_none_or(|r| r.revision < row.revision) {
                    winner = Some(row);
                }
            }
        }
        Ok(winner)
    }

    pub fn commit(&mut self, changes: Changes) -> io::Result<()> {
        self.commit_inner(changes, false, |_| Ok(()))
    }

    /// Fault injection for the executable study.
    #[doc(hidden)]
    pub fn commit_with(
        &mut self,
        changes: Changes,
        hook: impl FnMut(&str) -> io::Result<()>,
    ) -> io::Result<()> {
        self.commit_inner(changes, true, hook)
    }

    fn commit_inner(
        &mut self,
        changes: Changes,
        split: bool,
        hook: impl FnMut(&str) -> io::Result<()>,
    ) -> io::Result<()> {
        self.healthy()?;
        let Some(home) = changes
            .keys()
            .map(|k| leaf_for(k, self.leaves))
            .reduce(common)
        else {
            return Ok(());
        };
        let mut images = self.load_for_keys(changes.keys())?;
        let mut updates = Rows::new();
        for (key, (value, expiry)) in changes {
            let previous = self.latest(&key, &images)?.map_or(0, |r| r.revision);
            let revision = previous
                .checked_add(1)
                .ok_or_else(|| invalid("revision exhausted"))?;
            updates.insert(
                key,
                Record {
                    revision,
                    value,
                    expiry,
                },
            );
        }
        let mut selected = images.remove(&home).expect("common home was loaded");
        selected.append(&mut updates);
        self.replace(home, &selected, split, hook)
    }

    pub fn vacuum(&mut self, home: u32) -> io::Result<usize> {
        self.vacuum_inner(home, false, |_| Ok(()))
    }

    #[doc(hidden)]
    pub fn vacuum_with(
        &mut self,
        home: u32,
        hook: impl FnMut(&str) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.vacuum_inner(home, true, hook)
    }

    fn vacuum_inner(
        &mut self,
        home: u32,
        split: bool,
        hook: impl FnMut(&str) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.healthy()?;
        if !(1..2 * self.leaves).contains(&home) {
            return Err(invalid("home outside geometry"));
        }
        let rows = self.load(home)?;
        let mut paths = BTreeMap::new();
        for h in rows.keys().flat_map(|k| path_for(k, self.leaves)) {
            if h != home && !paths.contains_key(&h) {
                paths.insert(h, self.load(h)?);
            }
        }
        paths.insert(home, rows);
        let mut stale = Vec::new();
        for (key, here) in &paths[&home] {
            if self
                .latest(key, &paths)?
                .is_some_and(|r| r.revision > here.revision)
            {
                stale.push(key.clone());
            }
        }
        let mut rows = paths.remove(&home).expect("selected home was loaded");
        let removed = stale.len();
        for key in stale {
            rows.remove(&key);
        }
        if removed > 0 {
            self.replace(home, &rows, split, hook)?;
        }
        Ok(removed)
    }

    fn replace(
        &mut self,
        home: u32,
        rows: &Rows,
        split: bool,
        mut hook: impl FnMut(&str) -> io::Result<()>,
    ) -> io::Result<()> {
        let raw = encode(&self.id, home, rows)?;
        let stage = self.path.join(format!("stage-{home}"));
        // Set before calls that can fail or unwind; only a completed publication reopens admission.
        self.poisoned.set(true);
        let result = (|| {
            let mut file = match File::create_new(&stage) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    // Exclusive ownership: this can only be an unselected leftover.
                    fs::remove_file(&stage)?;
                    File::create_new(&stage)?
                }
                other => other?,
            };
            hook("create")?;
            if split {
                let mid = raw.len() / 2;
                file.write_all(&raw[..mid])?;
                hook("partial")?;
                file.write_all(&raw[mid..])?;
            } else {
                file.write_all(&raw)?;
            }
            hook("written")?;
            file.sync_all()?;
            hook("data")?;
            fs::rename(&stage, self.home(home))?;
            hook("renamed")?;
            self.directory.sync_all()?;
            hook("sealed")
        })();
        self.poisoned.set(result.is_err());
        result
    }
}
