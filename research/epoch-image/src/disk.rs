//! One atomic root selects one of two image files per shard. An unselected
//! file is scratch space and is never consulted to recover from corruption.
use crc32fast::Hasher;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FORMAT: &str = "state.wal";
const FORMAT_MAGIC: &[u8; 8] = b"NZEIMG01";
const ROOT: &str = "epoch.root";
const TEMP: &str = "epoch.root.next";
const ROOT_MAGIC: &[u8; 8] = b"NZEROOT1";
const SHARD_MAGIC: &[u8; 8] = b"NZESHRD1";
const SLOT_BYTES: usize = 13;

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn shard_name(id: usize, lane: u8) -> String {
    format!("epoch.{id}.{lane}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    id: usize,
    lane: u8,
    len: u64,
    crc: u32,
}

struct DirectoryLock(File);

impl Drop for DirectoryLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub(crate) struct Disk {
    path: PathBuf,
    dir: File,
    _lock: DirectoryLock,
    active: Vec<Option<Slot>>,
    uncertain: bool,
}

impl Disk {
    pub(crate) fn open(
        path: &Path,
        n: usize,
        mut load: impl FnMut(Vec<u8>, Vec<u8>, Option<SystemTime>),
    ) -> io::Result<Self> {
        if n == 0 {
            return Err(invalid("empty shard set"));
        }
        // Validate the expected root size before any directory mutation.
        root_len(n)?;
        fs::create_dir_all(path)?;
        let path = path.canonicalize()?;
        // Retry after an interrupted mkdir must also persist existing ancestors.
        for ancestor in path.ancestors().skip(1) {
            File::open(ancestor)?.sync_all()?;
        }
        let dir = File::open(&path)?;
        let lock_path = path.join(".lock");
        match fs::symlink_metadata(&lock_path) {
            Ok(meta) if !meta.is_file() => return Err(invalid("invalid lock file")),
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock_path)?;
        file.try_lock().map_err(|e| match e {
            TryLockError::WouldBlock => {
                io::Error::new(io::ErrorKind::WouldBlock, "directory in use")
            }
            TryLockError::Error(e) => e,
        })?;
        let lock = DirectoryLock(file);
        let mut has_marker = false;
        let mut has_root = false;
        let mut has_shard = false;
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                return Err(invalid("expected private epoch image directory"));
            }
            let name = entry.file_name();
            match name.to_str() {
                Some(".lock" | TEMP) => {}
                Some(ROOT) => has_root = true,
                Some(FORMAT) => has_marker = true,
                Some(name) if valid_shard_name(name, n) => has_shard = true,
                _ => return Err(invalid("foreign file in epoch image directory")),
            }
        }
        if !has_root && has_shard {
            return Err(invalid("missing root in initialized directory"));
        }
        let marker_path = path.join(FORMAT);
        if has_marker {
            let mut marker = File::open(&marker_path)?;
            let mut magic = [0; 8];
            if marker.metadata()?.len() != 8 {
                return Err(invalid("foreign WAL in epoch image directory"));
            }
            marker.read_exact(&mut magic)?;
            if &magic != FORMAT_MAGIC {
                return Err(invalid("foreign WAL in epoch image directory"));
            }
        } else if has_root {
            return Err(invalid("missing format marker in initialized directory"));
        } else {
            // Reserve the legacy name with an incompatible magic before any
            // image can be acknowledged. A stopped initializer leaves either
            // disposable scratch or a complete marker. Never rewrite a WAL.
            let mut temp = File::create(path.join(TEMP))?;
            temp.write_all(FORMAT_MAGIC)?;
            temp.sync_all()?;
            fault_stage("marker-synced")?;
            fs::rename(path.join(TEMP), marker_path)?;
            fault_stage("marker-renamed")?;
        }
        // A previous rename might be visible while its directory sync failed.
        // Persist the choice before ever reusing the opposite lane.
        dir.sync_all()?;
        fault_stage("marker-durable")?;
        let active = if has_root {
            read_root(&path, n)?
        } else {
            vec![None; n]
        };
        let mut disk = Self {
            path,
            dir,
            _lock: lock,
            active,
            uncertain: false,
        };
        if !has_root {
            disk.publish(vec![])?;
        }
        for slot in disk.active.iter().flatten() {
            load_shard(&disk.path, *slot, &mut load)?;
        }
        Ok(disk)
    }

    pub(crate) fn write_shard<'a>(
        &mut self,
        id: usize,
        records: impl Iterator<Item = (&'a [u8], &'a [u8], Option<SystemTime>)>,
    ) -> io::Result<Slot> {
        self.healthy()?;
        let previous = self
            .active
            .get(id)
            .ok_or_else(|| invalid("invalid shard id"))?;
        let lane = previous.map_or(0, |slot| 1 - slot.lane);
        let file = File::create(self.path.join(shard_name(id, lane)))?;
        let mut out = BufWriter::new(file);
        let mut crc = Hasher::new();
        let mut len = 0u64;
        let mut put = |bytes: &[u8]| -> io::Result<()> {
            len = len
                .checked_add(bytes.len() as u64)
                .ok_or_else(|| invalid("image is too large"))?;
            out.write_all(bytes)?;
            crc.update(bytes);
            Ok(())
        };
        put(SHARD_MAGIC)?;
        put(&(id as u64).to_le_bytes())?;
        put(&[lane])?;
        for (key, value, expiry) in records {
            put(&(key.len() as u64).to_le_bytes())?;
            put(&(value.len() as u64).to_le_bytes())?;
            match expiry {
                None => put(&[0])?,
                Some(time) => {
                    let (tag, duration) = match time.duration_since(UNIX_EPOCH) {
                        Ok(d) => (1, d),
                        Err(e) => (2, e.duration()),
                    };
                    put(&[tag])?;
                    put(&duration.as_secs().to_le_bytes())?;
                    put(&duration.subsec_nanos().to_le_bytes())?;
                }
            }
            put(key)?;
            put(value)?;
        }
        out.flush()?;
        fault_stage("slot-written")?;
        out.get_ref().sync_all()?;
        fault_stage("slot-synced")?;
        Ok(Slot {
            id,
            lane,
            len,
            crc: crc.finalize(),
        })
    }

    pub(crate) fn publish(&mut self, updates: Vec<(usize, Slot)>) -> io::Result<()> {
        self.healthy()?;
        let mut next = self.active.clone();
        for (id, slot) in updates {
            let entry = next
                .get_mut(id)
                .ok_or_else(|| invalid("invalid shard id"))?;
            if slot.id != id || slot.lane != entry.map_or(0, |old| 1 - old.lane) {
                return Err(invalid("wrong staged shard or lane"));
            }
            *entry = Some(slot);
        }
        self.uncertain = true;
        let bytes = encode_root(&next)?;
        let mut temp = File::create(self.path.join(TEMP))?;
        temp.write_all(&bytes)?;
        fault_stage("root-written")?;
        temp.sync_all()?;
        fault_stage("root-synced")?;
        // A new root may reference a newly created file name.
        self.dir.sync_all()?;
        fault_stage("before-rename")?;
        fs::rename(self.path.join(TEMP), self.path.join(ROOT))?;
        fault_stage("after-rename")?;
        self.dir.sync_all()?;
        fault_stage("published")?;
        self.active = next;
        self.uncertain = false;
        Ok(())
    }

    /// Caller excludes save/staging. The selected root is already durable.
    /// A partial cleanup can leak unselected files but cannot alter a live slot.
    pub(crate) fn reclaim_inactive(&self) -> io::Result<()> {
        self.healthy()?;
        let remove = |path: PathBuf| match fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        };
        for (id, selected) in self.active.iter().enumerate() {
            for lane in 0..=1 {
                if selected.is_none_or(|s| s.lane != lane) {
                    remove(self.path.join(shard_name(id, lane)))?;
                }
            }
        }
        remove(self.path.join(TEMP))?;
        self.dir.sync_all()
    }

    fn healthy(&self) -> io::Result<()> {
        if self.uncertain {
            return Err(io::Error::other("publication failed; reopen required"));
        }
        Ok(())
    }
}

fn valid_shard_name(name: &str, n: usize) -> bool {
    let Some((id, lane)) = name.strip_prefix("epoch.").and_then(|s| s.split_once('.')) else {
        return false;
    };
    let Ok(index) = id.parse::<usize>() else {
        return false;
    };
    index < n && id == index.to_string() && matches!(lane, "0" | "1")
}

fn root_len(n: usize) -> io::Result<usize> {
    n.checked_mul(SLOT_BYTES)
        .and_then(|v| v.checked_add(20))
        .ok_or_else(|| invalid("root too large"))
}

fn encode_root(active: &[Option<Slot>]) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    out.try_reserve_exact(root_len(active.len())?)
        .map_err(io::Error::other)?;
    out.extend_from_slice(ROOT_MAGIC);
    out.extend_from_slice(&(active.len() as u64).to_le_bytes());
    for slot in active {
        match slot {
            None => out.extend_from_slice(&[0; SLOT_BYTES]),
            Some(slot) => {
                out.push(slot.lane + 1);
                out.extend_from_slice(&slot.len.to_le_bytes());
                out.extend_from_slice(&slot.crc.to_le_bytes());
            }
        }
    }
    out.extend_from_slice(&crc32fast::hash(&out).to_le_bytes());
    Ok(out)
}

fn read_root(path: &Path, n: usize) -> io::Result<Vec<Option<Slot>>> {
    let file = File::open(path.join(ROOT))?;
    let len = root_len(n)?;
    if file.metadata()?.len() != len as u64 {
        return Err(invalid("wrong root length or shard count"));
    }
    let mut b = Vec::new();
    b.try_reserve_exact(len).map_err(io::Error::other)?;
    file.take(len as u64).read_to_end(&mut b)?;
    if b.len() != len
        || &b[..8] != ROOT_MAGIC
        || b[8..16] != (n as u64).to_le_bytes()
        || b[len - 4..] != crc32fast::hash(&b[..len - 4]).to_le_bytes()
    {
        return Err(invalid("invalid epoch root"));
    }
    b[16..len - 4]
        .chunks_exact(SLOT_BYTES)
        .enumerate()
        .map(|(id, row)| match row[0] {
            0 if row[1..] == [0; 12] => Ok(None),
            1 | 2 => Ok(Some(Slot {
                id,
                lane: row[0] - 1,
                len: u64::from_le_bytes(row[1..9].try_into().unwrap()),
                crc: u32::from_le_bytes(row[9..13].try_into().unwrap()),
            })),
            _ => Err(invalid("invalid shard pointer")),
        })
        .collect()
}

// The caller builds an unpublished store and discards it if any shard fails.
fn load_shard(
    path: &Path,
    slot: Slot,
    load: &mut impl FnMut(Vec<u8>, Vec<u8>, Option<SystemTime>),
) -> io::Result<()> {
    let file = File::open(path.join(shard_name(slot.id, slot.lane)))?;
    if file.metadata()?.len() != slot.len {
        return Err(invalid("wrong shard length"));
    }
    let mut reader = ImageReader {
        file: BufReader::new(file),
        crc: Hasher::new(),
        left: slot.len,
    };
    if reader.array::<8>()? != *SHARD_MAGIC
        || reader.array::<8>()? != (slot.id as u64).to_le_bytes()
        || reader.array::<1>()? != [slot.lane]
    {
        return Err(invalid("wrong shard identity"));
    }
    while reader.left > 0 {
        let key_len = u64::from_le_bytes(reader.array()?);
        let value_len = u64::from_le_bytes(reader.array()?);
        let expiry = match reader.array::<1>()?[0] {
            0 => None,
            tag @ (1 | 2) => {
                let secs = u64::from_le_bytes(reader.array()?);
                let nanos = u32::from_le_bytes(reader.array()?);
                if nanos >= 1_000_000_000 || (tag == 2 && secs == 0 && nanos == 0) {
                    return Err(invalid("invalid timestamp"));
                }
                let delta = Duration::new(secs, nanos);
                let time = if tag == 1 {
                    UNIX_EPOCH.checked_add(delta)
                } else {
                    UNIX_EPOCH.checked_sub(delta)
                };
                Some(time.ok_or_else(|| invalid("timestamp out of range"))?)
            }
            _ => return Err(invalid("invalid timestamp tag")),
        };
        if key_len
            .checked_add(value_len)
            .is_none_or(|total| total > reader.left)
        {
            return Err(invalid("invalid record length"));
        }
        load(reader.bytes(key_len)?, reader.bytes(value_len)?, expiry);
    }
    if reader.crc.finalize() != slot.crc {
        return Err(invalid("shard checksum mismatch"));
    }
    Ok(())
}

struct ImageReader {
    file: BufReader<File>,
    crc: Hasher,
    left: u64,
}

impl ImageReader {
    fn read(&mut self, output: &mut [u8]) -> io::Result<()> {
        self.left = self
            .left
            .checked_sub(output.len() as u64)
            .ok_or_else(|| invalid("short record"))?;
        self.file.read_exact(output)?;
        self.crc.update(output);
        Ok(())
    }

    fn array<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut result = [0; N];
        self.read(&mut result)?;
        Ok(result)
    }

    fn bytes(&mut self, len: u64) -> io::Result<Vec<u8>> {
        let len = usize::try_from(len).map_err(io::Error::other)?;
        let mut result = Vec::new();
        result.try_reserve_exact(len).map_err(io::Error::other)?;
        result.resize(len, 0);
        self.read(&mut result)?;
        Ok(result)
    }
}

#[inline]
fn fault_stage(_stage: &str) -> io::Result<()> {
    #[cfg(test)]
    if std::env::var("NAZO_IMAGE_TEST_STAGE").as_deref() == Ok(_stage) {
        if std::env::var_os("NAZO_IMAGE_TEST_EIO").is_some() {
            return Err(io::Error::other("injected storage error"));
        }
        use std::io::Write as _;
        println!("stopped at {_stage}");
        io::stdout().flush()?;
        loop {
            std::thread::park();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::io::BufRead;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static ID: AtomicU64 = AtomicU64::new(0);
            let p = std::env::temp_dir().join(format!(
                "epoch-image-disk-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&p).unwrap();
            Self(p)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn read(path: &Path) -> BTreeMap<Vec<u8>, (Vec<u8>, Option<SystemTime>)> {
        let mut rows = BTreeMap::new();
        Disk::open(path, 2, |k, v, e| {
            assert!(rows.insert(k, (v, e)).is_none());
        })
        .unwrap();
        rows
    }

    fn stage(disk: &mut Disk, id: usize, value: u8) -> Slot {
        let key = [id as u8];
        let data = [value; 128];
        let expiry = if id == 0 {
            UNIX_EPOCH - Duration::from_nanos(9)
        } else {
            UNIX_EPOCH + Duration::new(1_800_000_000, 123_456_789)
        };
        disk.write_shard(
            id,
            std::iter::once((key.as_slice(), data.as_slice(), Some(expiry))),
        )
        .unwrap()
    }

    fn set_both(disk: &mut Disk, value: u8) {
        let a = stage(disk, 0, value);
        let b = stage(disk, 1, value);
        disk.publish(vec![(0, a), (1, b)]).unwrap();
    }

    fn open(path: &Path) -> io::Result<Disk> {
        Disk::open(path, 2, |_, _, _| ())
    }

    #[test]
    fn sparse_updates_retire_only_unreferenced_slots_and_bound_space() {
        let dir = TempDir::new();
        let mut disk = open(&dir.0).unwrap();
        set_both(&mut disk, 0);
        let untouched = fs::read(dir.0.join(shard_name(1, 0))).unwrap();
        for i in 1..32 {
            let slot = stage(&mut disk, 0, i);
            disk.publish(vec![(0, slot)]).unwrap();
        }
        // Staging without publishing can overwrite only the unreferenced lane.
        stage(&mut disk, 0, 255);
        assert!(fs::read_dir(&dir.0).unwrap().count() <= 2 * 2 + 3);
        assert_eq!(fs::read(dir.0.join(shard_name(1, 0))).unwrap(), untouched);
        assert!(!dir.0.join(shard_name(1, 1)).exists());
        drop(disk);
        let rows = read(&dir.0);
        assert_eq!(
            rows[&vec![0]],
            (vec![31; 128], Some(UNIX_EPOCH - Duration::from_nanos(9)))
        );
        assert_eq!(
            rows[&vec![1]],
            (
                vec![0; 128],
                Some(UNIX_EPOCH + Duration::new(1_800_000_000, 123_456_789))
            )
        );
    }

    #[test]
    fn historical_large_value_is_reclaimed_without_another_mutation() {
        let dir = TempDir::new();
        let mut disk = open(&dir.0).unwrap();
        let big = vec![7u8; 1 << 20];
        let a = disk
            .write_shard(0, std::iter::once((b"k".as_slice(), big.as_slice(), None)))
            .unwrap();
        disk.publish(vec![(0, a)]).unwrap();
        let small = b"tiny";
        let b = disk
            .write_shard(
                0,
                std::iter::once((b"k".as_slice(), small.as_slice(), None)),
            )
            .unwrap();
        disk.publish(vec![(0, b)]).unwrap();
        drop(disk);
        let expected = read(&dir.0);
        assert_eq!(expected[&b"k".to_vec()], (small.to_vec(), None));
        let disk = open(&dir.0).unwrap();
        let obsolete = dir.0.join(shard_name(0, a.lane));
        assert!(fs::metadata(&obsolete).unwrap().len() > 1 << 20);
        disk.reclaim_inactive().unwrap();
        disk.reclaim_inactive().unwrap();
        assert!(!obsolete.exists());
        assert!(
            fs::metadata(dir.0.join(shard_name(0, b.lane)))
                .unwrap()
                .len()
                < 64
        );
        drop(disk);
        assert_eq!(read(&dir.0), expected);
    }

    #[test]
    fn wrong_directory_and_mixed_formats_are_refused() {
        let dir = TempDir::new();
        let mut disk = open(&dir.0).unwrap();
        set_both(&mut disk, 7);
        assert!(matches!(open(&dir.0), Err(e) if e.kind() == io::ErrorKind::WouldBlock));
        drop(disk);
        assert!(Disk::open(&dir.0, 1, |_, _, _| ()).is_err());
        type Legacy = nazo_state::DurableStore<Vec<u8>, Vec<u8>>;
        assert!(Legacy::open(&dir.0).is_err());
        assert_eq!(fs::read(dir.0.join(FORMAT)).unwrap(), FORMAT_MAGIC);
        assert!(read(&dir.0).values().all(|(v, _)| *v == vec![7; 128]));
        let legacy_dir = TempDir::new();
        let legacy = Legacy::open(&legacy_dir.0).unwrap();
        legacy
            .insert(b"key".to_vec(), b"original".to_vec())
            .unwrap();
        drop(legacy);
        let original = fs::read(legacy_dir.0.join(FORMAT)).unwrap();
        assert!(open(&legacy_dir.0).is_err());
        assert_eq!(fs::read(legacy_dir.0.join(FORMAT)).unwrap(), original);
        assert_eq!(
            Legacy::open(&legacy_dir.0)
                .unwrap()
                .read(b"key".as_slice(), |v| v.cloned())
                .unwrap(),
            Some(b"original".to_vec())
        );
        // An image without its marker must not be silently reinitialized.
        fs::remove_file(dir.0.join(FORMAT)).unwrap();
        assert!(open(&dir.0).is_err());
        let fresh = TempDir::new();
        let contents = b"existing user data";
        fs::write(fresh.0.join("unrelated"), contents).unwrap();
        assert!(open(&fresh.0).is_err());
        assert_eq!(fs::read(fresh.0.join("unrelated")).unwrap(), contents);
        assert!(!fresh.0.join(ROOT).exists());
    }

    #[test]
    fn missing_corrupt_swapped_or_trailing_selected_files_fail_closed() {
        for mode in [
            "missing-root",
            "root-crc",
            "root-tail",
            "missing-shard",
            "shard-crc",
            "short-shard",
            "shard-tail",
            "swap",
            "rollback-lane",
        ] {
            let dir = TempDir::new();
            let mut disk = open(&dir.0).unwrap();
            set_both(&mut disk, 1);
            set_both(&mut disk, 2);
            drop(disk);
            let root = dir.0.join(ROOT);
            let shard = dir.0.join(shard_name(0, 1));
            match mode {
                "missing-root" => fs::remove_file(root).unwrap(),
                "root-crc" => {
                    let mut b = fs::read(&root).unwrap();
                    b[17] ^= 16;
                    fs::write(root, b).unwrap();
                }
                "root-tail" => OpenOptions::new()
                    .append(true)
                    .open(root)
                    .unwrap()
                    .write_all(&[0])
                    .unwrap(),
                "missing-shard" => fs::remove_file(shard).unwrap(),
                "shard-crc" => {
                    let mut b = fs::read(&shard).unwrap();
                    *b.last_mut().unwrap() ^= 1;
                    fs::write(shard, b).unwrap();
                }
                "short-shard" => {
                    let size = fs::metadata(&shard).unwrap().len();
                    File::options()
                        .write(true)
                        .open(shard)
                        .unwrap()
                        .set_len(size - 1)
                        .unwrap();
                }
                "shard-tail" => OpenOptions::new()
                    .append(true)
                    .open(shard)
                    .unwrap()
                    .write_all(&[0])
                    .unwrap(),
                "swap" => {
                    fs::copy(dir.0.join(shard_name(1, 1)), shard).unwrap();
                }
                "rollback-lane" => {
                    fs::copy(dir.0.join(shard_name(0, 0)), shard).unwrap();
                }
                _ => unreachable!(),
            }
            assert!(
                open(&dir.0).is_err(),
                "{mode} quietly selected a previous generation"
            );
        }
    }

    #[test]
    #[ignore = "child process entrypoint for crash and error injection"]
    fn interrupted_writer() {
        let path = std::env::var_os("NAZO_IMAGE_TEST_DIR").unwrap();
        let mut disk = open(Path::new(&path)).unwrap();
        if std::env::var_os("NAZO_IMAGE_TEST_EIO").is_some() {
            let a = stage(&mut disk, 0, 2);
            let b = stage(&mut disk, 1, 2);
            assert!(disk.publish(vec![(0, a), (1, b)]).is_err());
            assert!(disk.write_shard(1, std::iter::empty()).is_err());
            assert!(disk.publish(vec![]).is_err());
        } else {
            set_both(&mut disk, 2);
        }
    }

    #[test]
    fn process_kill_at_each_publication_boundary_never_tears_the_pair() {
        for stage in [
            "slot-written",
            "slot-synced",
            "root-written",
            "root-synced",
            "before-rename",
            "after-rename",
            "published",
        ] {
            let dir = TempDir::new();
            set_both(&mut open(&dir.0).unwrap(), 1);
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "disk::tests::interrupted_writer",
                    "--nocapture",
                ])
                .env("NAZO_IMAGE_TEST_DIR", &dir.0)
                .env("NAZO_IMAGE_TEST_STAGE", stage)
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let expected = format!("stopped at {stage}");
            let lines = BufReader::new(child.stdout.take().unwrap()).lines();
            assert!(
                lines.map_while(Result::ok).any(|s| s.contains(&expected)),
                "child did not reach {stage}"
            );
            child.kill().unwrap();
            assert!(!child.wait().unwrap().success());
            let value = if matches!(stage, "after-rename" | "published") {
                2
            } else {
                1
            };
            let rows = read(&dir.0);
            assert_eq!(rows.len(), 2, "{stage}");
            assert!(
                rows.values().all(|(v, _)| *v == vec![value; 128]),
                "{stage}"
            );
            // Following a crash, a second commit may immediately reuse the other lane.
            set_both(&mut open(&dir.0).unwrap(), 3);
            assert!(read(&dir.0).values().all(|(v, _)| *v == vec![3; 128]));
        }
    }

    #[test]
    fn interrupted_initialization_resumes_before_any_state_is_acknowledged() {
        for stage in [
            "marker-synced",
            "marker-renamed",
            "marker-durable",
            "root-written",
            "after-rename",
        ] {
            let dir = TempDir::new();
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "disk::tests::interrupted_writer",
                    "--nocapture",
                ])
                .env("NAZO_IMAGE_TEST_DIR", &dir.0)
                .env("NAZO_IMAGE_TEST_STAGE", stage)
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let expected = format!("stopped at {stage}");
            let lines = BufReader::new(child.stdout.take().unwrap()).lines();
            assert!(lines.map_while(Result::ok).any(|s| s.contains(&expected)));
            child.kill().unwrap();
            assert!(!child.wait().unwrap().success());
            if dir.0.join(FORMAT).exists() {
                assert!(nazo_state::DurableStore::<Vec<u8>, Vec<u8>>::open(&dir.0).is_err());
            }
            assert!(read(&dir.0).is_empty());
            set_both(&mut open(&dir.0).unwrap(), 4);
            assert!(read(&dir.0).values().all(|(v, _)| *v == vec![4; 128]));
        }
    }

    #[test]
    fn publication_error_requires_reopen_and_preserves_whole_visible_generation() {
        for (stage, visible) in [("root-written", 1), ("after-rename", 2)] {
            let dir = TempDir::new();
            set_both(&mut open(&dir.0).unwrap(), 1);
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "disk::tests::interrupted_writer"])
                .env("NAZO_IMAGE_TEST_DIR", &dir.0)
                .env("NAZO_IMAGE_TEST_STAGE", stage)
                .env("NAZO_IMAGE_TEST_EIO", "1")
                .output()
                .unwrap();
            assert!(
                status.status.success(),
                "{}",
                String::from_utf8_lossy(&status.stdout)
            );
            let rows = read(&dir.0);
            assert_eq!(rows.len(), 2);
            assert!(rows.values().all(|(v, _)| *v == vec![visible; 128]));
        }
    }
}
