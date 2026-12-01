// Research probe for #49. Linux ordinary files, one process at a time.
mod format;
use format::{Changes, bad};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

const LANES: usize = 3;
const STRIPES: usize = 16;
#[derive(Default, Clone, Copy, Debug)]
pub struct Cost {
    pub read: u64,
    pub write: u64,
    pub file_sync: u64,
    pub dir_sync: u64,
}
impl Cost {
    pub fn add(&mut self, o: Self) {
        self.read += o.read;
        self.write += o.write;
        self.file_sync += o.file_sync;
        self.dir_sync += o.dir_sync;
    }
}
#[derive(Default, Debug)]
pub struct FoldStats {
    pub rewritten: usize,
    pub trimmed: usize,
    pub retained_deletes: usize,
    pub peak_logical: u64,
    pub peak_allocated: u64,
}
struct Row {
    rank: u64,
    lane: usize,
    value: Option<Vec<u8>>,
}
type Table = HashMap<Vec<u8>, Row>;
struct Data {
    file: Arc<File>,
    written: u64,
    sealed: u64,
    cost: Cost,
}
struct Lane {
    data: Mutex<Data>,
    sync: Mutex<()>,
}
pub struct Store {
    dir: File,
    path: PathBuf,
    lanes: Vec<Lane>,
    tables: [Mutex<Table>; STRIPES],
    hash: RandomState,
    failed: AtomicBool,
    maintenance: Mutex<Cost>,
}
type Guards<'a> = Vec<(usize, MutexGuard<'a, Table>)>;
fn lane_name(i: usize) -> String {
    format!("lane-{i}")
}
fn stage_name(i: usize) -> String {
    format!(".fold-{i}")
}
fn open_file(path: &Path, create: bool) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .append(true)
        .create_new(create)
        .open(path)
}
fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
fn unlink_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        v => v,
    }
}
struct Count<'a> {
    file: &'a File,
    bytes: u64,
}
impl Read for Count<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(b)?;
        self.bytes += n as u64;
        Ok(n)
    }
}
fn scan(
    file: &File,
    cost: &mut Cost,
    mut visit: impl FnMut(u64, Changes, u64) -> io::Result<()>,
) -> io::Result<(u64, u64)> {
    let len = file.metadata()?.len();
    (&*file).seek(SeekFrom::Start(0))?;
    let mut r = BufReader::new(Count { file, bytes: 0 });
    let mut end = 0;
    while let Some((rank, keys, n)) = format::next(&mut r, len - end)? {
        visit(rank, keys, end + n)?;
        end += n;
    }
    cost.read += r.get_ref().bytes;
    Ok((end, len))
}
impl Store {
    pub fn open(path: &Path, create: bool) -> io::Result<Self> {
        if create {
            match fs::create_dir(path) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                r => r?,
            }
        }
        let dir = File::open(path)?;
        dir.try_lock().map_err(io::Error::from)?;
        let hash = RandomState::new();
        let mut tables: [Table; STRIPES] = std::array::from_fn(|_| Table::new());
        let mut files = Vec::new();
        let mut seen = HashSet::new();
        let mut ambiguous = HashSet::new();
        let mut cost = Cost::default();
        // Reject a preexisting lane before starting a create. Partial bootstrap fails closed.
        if create && (0..LANES).any(|i| path.join(lane_name(i)).exists()) {
            return Err(bad("already initialized"));
        }
        for i in 0..LANES {
            let f = open_file(&path.join(lane_name(i)), create)?;
            let m = f.metadata()?;
            if !m.is_file() || !seen.insert((m.dev(), m.ino())) {
                return Err(bad("lane identity"));
            }
            let (end, len) = scan(&f, &mut cost, |rank, members, _| {
                for (k, v) in members {
                    let t = &mut tables[hash.hash_one(k.as_slice()) as usize % STRIPES];
                    if let Some(old) = t.get(&k) {
                        if old.rank == rank {
                            ambiguous.insert(k);
                            continue;
                        }
                        if old.rank > rank {
                            continue;
                        }
                    }
                    ambiguous.remove(&k);
                    t.insert(
                        k,
                        Row {
                            rank,
                            lane: i,
                            value: v,
                        },
                    );
                }
                Ok(())
            })?;
            files.push((f, end, len));
        }
        if !ambiguous.is_empty() {
            return Err(bad("ambiguous maximal rank"));
        }
        let mut lanes = Vec::new();
        for (i, (f, end, len)) in files.into_iter().enumerate() {
            if end < len {
                f.set_len(end)?;
            }
            f.sync_data()?;
            cost.file_sync += 1;
            unlink_if_present(&path.join(stage_name(i)))?;
            lanes.push(Lane {
                data: Mutex::new(Data {
                    file: Arc::new(f),
                    written: 0,
                    sealed: 0,
                    cost: Cost::default(),
                }),
                sync: Mutex::new(()),
            });
        }
        dir.sync_all()?;
        File::open(parent(path))?.sync_all()?;
        cost.dir_sync += 2;
        Ok(Self {
            dir,
            path: path.into(),
            lanes,
            tables: tables.map(Mutex::new),
            hash,
            failed: false.into(),
            maintenance: Mutex::new(cost),
        })
    }
    fn stripe(&self, k: &[u8]) -> usize {
        self.hash.hash_one(k) as usize % STRIPES
    }
    fn ready(&self) -> io::Result<()> {
        if self.failed.load(Ordering::SeqCst) {
            Err(io::Error::other("I/O failed: reopen required"))
        } else {
            Ok(())
        }
    }
    fn checked<T>(&self, r: io::Result<T>) -> io::Result<T> {
        r.inspect_err(|_| self.failed.store(true, Ordering::SeqCst))
    }
    fn lock_keys(&self, keys: &Changes) -> Guards<'_> {
        let mut s: Vec<_> = keys.iter().map(|(k, _)| self.stripe(k)).collect();
        s.sort_unstable();
        s.dedup();
        s.into_iter()
            .map(|i| (i, self.tables[i].lock().unwrap()))
            .collect()
    }
    fn pos(&self, guards: &Guards<'_>, k: &[u8]) -> usize {
        guards
            .binary_search_by_key(&self.stripe(k), |(i, _)| *i)
            .unwrap()
    }
    pub fn get(&self, k: &[u8]) -> io::Result<Option<Vec<u8>>> {
        let g = self.tables[self.stripe(k)].lock().unwrap();
        self.ready()?;
        Ok(g.get(k).and_then(|row| row.value.clone()))
    }
    pub fn commit(&self, i: usize, mut changes: Changes) -> io::Result<()> {
        let lane = self.lanes.get(i).ok_or_else(|| bad("unknown lane"))?;
        changes.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        if changes.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err(bad("duplicate member"));
        }
        let mut guards = self.lock_keys(&changes);
        self.ready()?;
        let rank = changes
            .iter()
            .filter_map(|(k, _)| guards[self.pos(&guards, k)].1.get(k).map(|r| r.rank))
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| bad("rank exhausted"))?;
        let frame = format::encode(
            rank,
            changes.iter().map(|(k, v)| (k.as_slice(), v.as_deref())),
        )?;
        let ticket = {
            let mut d = lane.data.lock().unwrap();
            self.ready()?;
            let next = d
                .written
                .checked_add(1)
                .ok_or_else(|| bad("ticket exhausted"))?;
            self.checked((&*d.file).write_all(&frame))?;
            d.written = next;
            d.cost.write += frame.len() as u64;
            next
        };
        // Capture only completed appends. Writes racing the syscall have later
        // tickets and cannot rely on this sync. Other lanes have their own locks.
        {
            let _leader = lane.sync.lock().unwrap();
            let d = lane.data.lock().unwrap();
            self.ready()?;
            if ticket > d.sealed {
                let through = d.written;
                let fd = d.file.clone();
                drop(d);
                self.checked(fd.sync_data())?;
                let mut d = lane.data.lock().unwrap();
                d.sealed = through;
                d.cost.file_sync += 1;
            }
        }
        for (k, v) in changes {
            let n = self.pos(&guards, &k);
            guards[n].1.insert(
                k,
                Row {
                    rank,
                    lane: i,
                    value: v,
                },
            );
        }
        Ok(())
    }
    pub fn cost(&self) -> Cost {
        let mut c = *self.maintenance.lock().unwrap();
        for lane in &self.lanes {
            c.add(lane.data.lock().unwrap().cost);
        }
        c
    }
    pub fn space(&self) -> io::Result<(u64, u64)> {
        let (mut len, mut alloc) = (0, 0);
        for i in 0..LANES {
            for name in [lane_name(i), stage_name(i)] {
                match fs::metadata(self.path.join(name)) {
                    Ok(m) => {
                        len += m.len();
                        alloc += m.blocks() * 512;
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                    Err(e) => return Err(e),
                }
            }
        }
        Ok((len, alloc))
    }
    pub fn fold(&self) -> io::Result<FoldStats> {
        self.fold_mode(true)
    }
    pub fn fold_mode(&self, allow_trim: bool) -> io::Result<FoldStats> {
        // Writers already take at least one stripe. No new common read lock or
        // persistent locator is added to a foreground commit.
        let mut tables: Vec<_> = self.tables.iter().map(|t| t.lock().unwrap()).collect();
        self.ready()?;
        self.checked(self.project(&mut tables, allow_trim))
    }
    fn project(
        &self,
        tables: &mut [MutexGuard<'_, Table>],
        allow_trim: bool,
    ) -> io::Result<FoldStats> {
        let mut seen = HashSet::new();
        let mut exposed = HashSet::new();
        let mut physical = [0usize; LANES];
        let mut surviving: [Vec<(&Vec<u8>, &Row)>; LANES] = std::array::from_fn(|_| Vec::new());
        let mut prefix = [Some(0u64); LANES];
        let mut cost = self.maintenance.lock().unwrap();
        for (i, lane) in self.lanes.iter().enumerate() {
            let d = lane.data.lock().unwrap();
            let mut stale = false;
            let (end, len) = scan(&d.file, &mut cost, |rank, members, end| {
                let mut winners = 0;
                let count = members.len();
                for (k, v) in members {
                    physical[i] += 1;
                    let (key, row) = tables[self.stripe(&k)]
                        .get_key_value(&k)
                        .ok_or_else(|| bad("unknown historical member"))?;
                    if row.value.is_none() {
                        prefix[i] = None;
                    }
                    if rank == row.rank {
                        winners += 1;
                    }
                    if rank > row.rank {
                        return Err(bad("unexpected new version"));
                    }
                    if rank == row.rank
                        && (i != row.lane || row.value != v || !seen.insert(key.as_slice()))
                    {
                        return Err(bad("incorrect winner"));
                    }
                    if rank == row.rank {
                        surviving[i].push((key, row));
                    }
                    if row.value.is_none() && v.is_some() && i != row.lane {
                        exposed.insert(k);
                    }
                }
                // Trim only whole frames. Every omitted member has a strictly newer
                // surviving live winner, so even an intermediate truncated prefix is safe.
                if winners == count && !stale {
                    if let Some(p) = &mut prefix[i] {
                        *p = end;
                    }
                } else {
                    if winners != 0 {
                        prefix[i] = None;
                    }
                    stale = true;
                }
                Ok(())
            })?;
            if end != len {
                return Err(bad("short sealed lane"));
            }
        }
        if seen.len() != tables.iter().map(|t| t.len()).sum() {
            return Err(bad("missing winner"));
        }
        drop(seen);
        for rows in &mut surviving {
            rows.retain(|(k, r)| r.value.is_some() || exposed.contains(k.as_slice()));
        }
        let mut stats = FoldStats {
            retained_deletes: exposed.len(),
            ..FoldStats::default()
        };
        let mut staged = Vec::new();
        let mut trims = Vec::new();
        for (i, rows) in surviving.iter_mut().enumerate() {
            if rows.len() == physical[i] {
                continue;
            }
            if allow_trim && let Some(end) = prefix[i] {
                trims.push((i, end));
                continue;
            }
            // Scan order preserves unchanged cold prefixes without a new sort or heat index.
            let mut file = open_file(&self.path.join(stage_name(i)), true)?;
            for (k, row) in rows {
                let frame = format::encode(row.rank, [(k.as_slice(), row.value.as_deref())])?;
                file.write_all(&frame)?;
                cost.write += frame.len() as u64;
            }
            file.sync_data()?;
            cost.file_sync += 1;
            staged.push((i, file));
        }
        let peak = self.space()?;
        stats.peak_logical = peak.0;
        stats.peak_allocated = peak.1;
        stats.rewritten = staged.len();
        stats.trimmed = trims.len();
        for (i, end) in trims {
            let d = self.lanes[i].data.lock().unwrap();
            d.file.set_len(end)?;
            d.file.sync_data()?;
            cost.file_sync += 1;
        }
        for (i, file) in staged {
            fs::rename(self.path.join(stage_name(i)), self.path.join(lane_name(i)))?;
            self.lanes[i].data.lock().unwrap().file = Arc::new(file);
        }
        if stats.rewritten != 0 {
            self.dir.sync_all()?;
            cost.dir_sync += 1;
        }
        // Only now may a forgotten key start from rank one. No writer held over.
        drop(surviving);
        for t in tables.iter_mut() {
            t.retain(|k, r| r.value.is_some() || exposed.contains(k));
            if t.capacity() > t.len().saturating_mul(4).max(16) {
                t.shrink_to_fit();
            }
        }
        Ok(stats)
    }
}
#[cfg(test)]
mod native;
#[cfg(test)]
mod tests;
