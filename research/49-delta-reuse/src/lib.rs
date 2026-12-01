mod bridge;
mod format;

use format::{Changes, Next, bad};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard};

const LANES: usize = 3;
const STRIPES: usize = 16;
struct Row {
    rank: u64,
    lane: usize,
    value: Option<Vec<u8>>,
}
type Table = HashMap<u64, Row>;
struct LaneData {
    file: File,
    mark: Option<u64>,
}
struct Lane {
    data: Mutex<LaneData>,
    owners: AtomicUsize,
}
struct Store {
    _directory: File,
    lanes: Vec<Lane>,
    tables: [Mutex<Table>; STRIPES],
    failed: AtomicBool,
}
fn stripe(key: u64) -> usize {
    key as usize % STRIPES
}
type Guards<'a> = Vec<(usize, MutexGuard<'a, Table>)>;
fn table<'a, 'b>(guards: &'a Guards<'b>, key: u64) -> &'a Table {
    &guards[guards
        .binary_search_by_key(&stripe(key), |(i, _)| *i)
        .unwrap()]
    .1
}
fn table_mut<'a, 'b>(guards: &'a mut Guards<'b>, key: u64) -> &'a mut Table {
    let i = guards
        .binary_search_by_key(&stripe(key), |(i, _)| *i)
        .unwrap();
    &mut guards[i].1
}
impl Store {
    fn open(path: &Path, create: bool) -> io::Result<Self> {
        if create {
            fs::create_dir(path)?;
        }
        let dir = File::open(path)?;
        dir.try_lock().map_err(io::Error::from)?;
        let mut lanes = Vec::new();
        let mut tables: [Table; STRIPES] = std::array::from_fn(|_| Table::new());
        let mut lengths = Vec::new();
        let mut inodes = HashSet::new();
        let mut ambiguous = HashSet::new();
        // Validate every lane before mutating any tail. Missing required names fail closed.
        for lane in 0..LANES {
            let file = OpenOptions::new()
                .read(true)
                .append(true)
                .create_new(create)
                .open(path.join(format!("lane-{lane}")))?;
            let meta = file.metadata()?;
            if !meta.is_file() || !inodes.insert((meta.dev(), meta.ino())) {
                return Err(bad("lanes require distinct regular files"));
            }
            let length = meta.len();
            let mut reader = BufReader::new(&file);
            let mut end = 0;
            while let Next::Frame(rank, changes, bytes) = format::next(&mut reader, length - end)? {
                for (key, value) in changes {
                    use std::collections::hash_map::Entry;
                    match tables[stripe(key)].entry(key) {
                        Entry::Vacant(cell) => {
                            cell.insert(Row { rank, lane, value });
                        }
                        Entry::Occupied(mut cell) => {
                            if cell.get().rank == rank {
                                ambiguous.insert(key);
                            }
                            if cell.get().rank < rank {
                                ambiguous.remove(&key);
                                cell.insert(Row { rank, lane, value });
                            }
                        }
                    }
                }
                end += bytes;
            }
            lengths.push((end, length));
            lanes.push(Lane {
                data: Mutex::new(LaneData { file, mark: None }),
                owners: AtomicUsize::new(0),
            });
        }
        if !ambiguous.is_empty() {
            return Err(bad("duplicate maximal key rank"));
        }
        // A process-only restart can see valid dirty pages. Seal the whole verified
        // prefix in every lane before a dependent transaction can ACK elsewhere.
        for (lane, (end, length)) in lanes.iter_mut().zip(lengths) {
            let file = &lane.data.get_mut().unwrap().file;
            if end != length {
                file.set_len(end)?;
            }
            file.sync_data()?;
        }
        // Seal names and the store directory itself, including interrupted bootstrap.
        dir.sync_all()?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        File::open(parent)?.sync_all()?;
        for row in tables.iter().flat_map(|t| t.values()) {
            *lanes[row.lane].owners.get_mut() += 1;
        }
        Ok(Self {
            _directory: dir,
            lanes,
            tables: tables.map(Mutex::new),
            failed: false.into(),
        })
    }
    fn ready(&self) -> io::Result<()> {
        if self.failed.load(SeqCst) {
            Err(io::Error::other("I/O failure: reopen required"))
        } else {
            Ok(())
        }
    }
    fn io<T>(&self, res: io::Result<T>) -> io::Result<T> {
        res.inspect_err(|_| {
            self.failed.store(true, SeqCst);
        })
    }
    fn lock_keys(&self, keys: impl IntoIterator<Item = u64>) -> Guards<'_> {
        let mut stripes: Vec<_> = keys.into_iter().map(stripe).collect();
        stripes.sort_unstable();
        stripes.dedup();
        stripes
            .into_iter()
            .map(|i| (i, self.tables[i].lock().unwrap()))
            .collect()
    }
    fn get(&self, key: u64) -> io::Result<Option<Vec<u8>>> {
        let guard = self.tables[stripe(key)].lock().unwrap();
        self.ready()?;
        Ok(guard.get(&key).and_then(|r| r.value.clone()))
    }
    fn commit(&self, lane: usize, changes: Changes) -> io::Result<()> {
        let mut guards = self.lock_keys(changes.iter().map(|(key, _)| *key));
        self.publish(lane, changes, &mut guards)
    }
    fn copy_value(&self, lane: usize, source: u64, dest: u64) -> io::Result<()> {
        let mut guards = self.lock_keys([source, dest]);
        let value = table(&guards, source)
            .get(&source)
            .and_then(|r| r.value.clone());
        self.publish(lane, vec![(dest, value)], &mut guards)
    }
    fn publish(&self, lane: usize, changes: Changes, guards: &mut Guards<'_>) -> io::Result<()> {
        let target = self
            .lanes
            .get(lane)
            .ok_or_else(|| bad("lane out of range"))?;
        let rank = changes
            .iter()
            .filter_map(|(key, _)| table(guards, *key).get(key))
            .map(|row| row.rank)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| bad("rank exhausted"))?;
        let bytes = format::encode(rank, &changes)?;
        let mut data = target.data.lock().unwrap();
        let file = &mut data.file;
        self.ready()?;
        self.io(file.write_all(&bytes))?;
        self.io(file.sync_data())?;
        for (key, value) in changes {
            let old = table_mut(guards, key).insert(key, Row { rank, lane, value });
            let previous = old.map(|r| r.lane);
            if previous != Some(lane) {
                target.owners.fetch_add(1, SeqCst);
                if let Some(previous) = previous {
                    self.lanes[previous].owners.fetch_sub(1, SeqCst);
                }
            }
        }
        Ok(())
    }
    fn reclaim(&self, index: usize) -> io::Result<bool> {
        let lane = self
            .lanes
            .get(index)
            .ok_or_else(|| bad("lane out of range"))?;
        let mut data = lane.data.lock().unwrap();
        let file = &data.file;
        self.ready()?;
        // Incoming owners and truncation share the target file mutex. Outgoing
        // owners are subtracted only AFTER their replacements sync on another file.
        if lane.owners.load(SeqCst) != 0 || self.io(file.metadata())?.len() == 0 {
            return Ok(false);
        }
        self.io(file.set_len(0))?;
        self.io(file.sync_data())?;
        data.mark = None;
        Ok(true)
    }
    // A mark is an in-process observation made at a verified frame boundary.
    // No per-append locator, persisted mark, or arbitrary caller offset.
    fn mark(&self, index: usize) -> io::Result<()> {
        let lane = self
            .lanes
            .get(index)
            .ok_or_else(|| bad("lane out of range"))?;
        let mut data = lane.data.lock().unwrap();
        self.ready()?;
        data.mark = Some(self.io(data.file.metadata())?.len());
        Ok(())
    }
    fn trim(&self, index: usize) -> io::Result<bool> {
        let lane = self
            .lanes
            .get(index)
            .ok_or_else(|| bad("lane out of range"))?;
        let data = lane.data.lock().unwrap();
        self.ready()?;
        let Some(mark) = data.mark else {
            return Ok(false);
        };
        let length = self.io(data.file.metadata())?.len();
        if length == mark {
            return Ok(false);
        }
        if length < mark {
            return self.io(Err(bad("file shorter than mark")));
        }
        let mut file = &data.file;
        self.io(file.seek(SeekFrom::Start(mark)))?;
        let mut reader = BufReader::new(file);
        let mut cursor = mark;
        while cursor < length {
            let Next::Frame(rank, members, bytes) =
                self.io(format::next(&mut reader, length - cursor))?
            else {
                return self.io(Err(bad("short frame in sealed suffix")));
            };
            for (key, _) in members {
                // A publisher holds stripes before taking its lane. Never block in
                // the opposite order. While this lane stays locked no discarded
                // version can regain ownership; newer versions can only supersede it.
                let Ok(guard) = self.tables[stripe(key)].try_lock() else {
                    return Ok(false);
                };
                let row = self.io(guard.get(&key).ok_or_else(|| bad("untracked suffix key")))?;
                if row.rank < rank || (row.rank == rank && row.lane != index) {
                    return self.io(Err(bad("suffix conflicts with sealed owner")));
                }
                if row.rank == rank {
                    return Ok(false);
                }
            }
            cursor += bytes;
        }
        self.io(file.set_len(mark))?;
        self.io(file.sync_data())?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
