//! A snapshot keeps one WAL address. Physical segmentation runs on append and
//! is independent of whether a snapshot is being captured or serialized.
use super::*;

const OFFSET_IMAGE: &[u8; 8] = b"NZCOFFS1";
const ADDRESS_LEN: usize = 32;
const SEGMENT_TARGET: u64 = 4 << 20;

impl Disk {
    pub(super) fn ensure_segment_room(&mut self, frame_len: u64) -> io::Result<()> {
        // A transaction stays atomic even when its one frame exceeds the
        // nominal target. Such a frame occupies a segment by itself.
        if self.seq == 0 || frame_len <= SEGMENT_TARGET.saturating_sub(self.cursor.offset) {
            return Ok(());
        }
        let next = self
            .generation
            .checked_add(1)
            .ok_or_else(|| invalid("log generation exhausted"))?;
        let wal = prepare_files(&self.dir, &self.id, next)?;
        self.activate_next(wal, next)
    }

    /// Call at the frozen root cut. The journal mutex already excludes new WAL
    /// appends. This step performs only memory operations.
    pub(crate) fn offset_cut(&self) -> io::Result<OffsetCut> {
        let reservation = self.reserve_cut()?;
        Ok(OffsetCut {
            lease: reservation.0,
            cursor: self.cursor,
            // A Sync handle may have reopened a database written in Write mode.
            // Its recovered prefix can still be dirty even before its first write.
            prefix: (self.seq != 0).then(|| Arc::clone(&self.wal)),
        })
    }
}

pub(crate) struct OffsetCut {
    lease: Cut,
    cursor: Cursor,
    prefix: Option<Arc<File>>,
}
impl OffsetCut {
    pub(crate) fn install(
        self,
        emit: impl FnOnce(&mut ImageSink) -> io::Result<()>,
    ) -> io::Result<()> {
        // Write-mode ACKs need not have fenced this prefix yet. An image that
        // points inside the WAL may be made authoritative only after its
        // boundary is durable. This happens outside all engine locks.
        if let Some(file) = &self.prefix {
            file.sync_data()?;
        }
        let fixed = header(OFFSET_IMAGE, &self.lease.id, self.lease.generation);
        let mut hdr = [0; HEAD as usize + ADDRESS_LEN];
        hdr[..HEAD as usize].copy_from_slice(&fixed);
        let addr = &mut hdr[HEAD as usize..];
        addr[..8].copy_from_slice(&self.cursor.offset.to_le_bytes());
        addr[8..16].copy_from_slice(&self.cursor.seq.to_le_bytes());
        addr[16..24].copy_from_slice(&self.cursor.previous.to_le_bytes());
        addr[24..28].copy_from_slice(&self.cursor.previous_header_crc.to_le_bytes());
        let sum = crc(&hdr[..hdr.len() - 4]);
        hdr[HEAD as usize + 28..].copy_from_slice(&sum.to_le_bytes());
        install_image(&self.lease.dir, &hdr, emit)?;
        // Retain the segment containing the cut: its suffix may already have
        // been acknowledged while this image was being written.
        reclaim_prefix(&self.lease.dir, self.lease.generation - 1)
    }
}

pub(super) fn load_image(
    dir: &Path,
    id: &[u8; 16],
    active: u64,
    apply: &mut impl FnMut(Change<'_>) -> io::Result<()>,
) -> io::Result<(u64, Cursor)> {
    let mut image = match File::open(dir.join("image")) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((1, Cursor::START)),
        Err(e) => return Err(e),
    };
    let (owner, generation) = read_header(&mut image, OFFSET_IMAGE)?;
    if owner != *id || generation > active {
        return Err(invalid("offset image owner or generation mismatch"));
    }
    let mut hdr = [0; HEAD as usize + ADDRESS_LEN];
    hdr[..HEAD as usize].copy_from_slice(&header(OFFSET_IMAGE, id, generation));
    image.read_exact(&mut hdr[HEAD as usize..])?;
    let addr = &hdr[HEAD as usize..];
    if crc(&hdr[..hdr.len() - 4]) != u32le(&addr[28..]) {
        return Err(invalid("invalid cut address checksum"));
    }
    let cursor = Cursor {
        offset: u64le(&addr[..8]),
        seq: u64le(&addr[8..16]),
        previous: u64le(&addr[16..24]),
        previous_header_crc: u32le(&addr[24..28]),
    };
    let image_start = Cursor {
        offset: hdr.len() as u64,
        ..Cursor::START
    };
    replay_from(&mut image, true, false, image_start, apply)?;
    Ok((generation, cursor))
}

pub(super) fn verify_anchor(file: &mut File, cursor: Cursor) -> io::Result<()> {
    if cursor == Cursor::START {
        return Ok(());
    }
    if cursor.seq == 0
        || cursor.previous < HEAD
        || cursor.previous >= cursor.offset
        || cursor.offset > file.metadata()?.len()
        || cursor.offset - cursor.previous <= FRAME
    {
        return Err(invalid("invalid checkpoint boundary"));
    }
    file.seek(SeekFrom::Start(cursor.previous))?;
    let mut h = [0; FRAME as usize];
    file.read_exact(&mut h)?;
    if crc(&h[..20]) != u32le(&h[20..])
        || u32le(&h[20..]) != cursor.previous_header_crc
        || u64le(&h[..8]) != cursor.seq - 1
        || u64le(&h[8..16]) != cursor.offset - cursor.previous - FRAME
    {
        return Err(invalid("checkpoint boundary disagrees with WAL frame"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::atomic::AtomicU64;

    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "nzc-offset-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        fn open(&self, sync: bool) -> (Disk, BTreeMap<Vec<u8>, Vec<u8>>) {
            let mut map = BTreeMap::<Vec<u8>, Vec<u8>>::new();
            let disk = Disk::open(&self.0, sync, |change| {
                match change {
                    Change::Put(key, value, _) => {
                        map.insert(key.into(), value.into());
                    }
                    Change::Delete(key) => {
                        map.remove(key);
                    }
                    Change::Patch(key, offset, bytes) => {
                        map.get_mut(key)
                            .and_then(|v| v.get_mut(offset..))
                            .and_then(|v| v.get_mut(..bytes.len()))
                            .ok_or_else(|| invalid("absent patch target"))?
                            .copy_from_slice(bytes);
                    }
                    Change::Deadline(_, _) => {}
                }
                Ok(())
            })
            .unwrap();
            (disk, map)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn cut_keeps_segment_fd_and_accepts_exact_concurrent_suffix() {
        let dir = Dir::new();
        let (mut d, _) = dir.open(false);
        d.append(&[Change::Put(b"a", b"one", 0)]).unwrap();
        let generation = d.generation;
        let pos = d.cursor;
        let cut = d.offset_cut().unwrap();
        assert_eq!(d.generation, generation);
        assert_eq!(d.cursor, pos);
        assert!(matches!(d.offset_cut(),Err(e) if e.kind()==io::ErrorKind::WouldBlock));
        let sync = std::sync::Barrier::new(2);
        std::thread::scope(|t| {
            let bsp = &sync;
            let cp = t.spawn(move || {
                cut.install(|s| {
                    bsp.wait();
                    bsp.wait();
                    s.put(b"a", b"one", 0)
                })
            });
            sync.wait();
            d.append(&[
                Change::Patch(b"a", 1, b"!"),
                Change::Put(b"b", b"suffix", 0),
            ])
            .unwrap();
            sync.wait();
            cp.join().unwrap().unwrap();
        });
        d.sync().unwrap();
        drop(d);
        let (_, map) = dir.open(true);
        assert_eq!(map[b"a".as_slice()], b"o!e");
        assert_eq!(map[b"b".as_slice()], b"suffix");
    }
    #[test]
    fn rollover_inside_checkpoint_and_failed_retry_reclaims_prefix() {
        let dir = Dir::new();
        let (mut d, _) = dir.open(false);
        let oversized = vec![16; SEGMENT_TARGET as usize + 321];
        d.append(&[Change::Put(b"k", &oversized, 0)]).unwrap();
        let first = d.offset_cut().unwrap();
        let first_size = d.cursor.offset;
        d.append(&[Change::Put(b"k", b"two", 0)]).unwrap();
        assert_eq!(d.generation, 2);
        first.install(|s| s.put(b"k", &oversized, 0)).unwrap();
        assert_eq!(
            fs::metadata(dir.0.join(wal_name(1))).unwrap().len(),
            first_size + FRAME
        );
        let failed = d.offset_cut().unwrap();
        d.append(&[Change::Patch(b"k", 0, b"T")]).unwrap();
        assert!(
            failed
                .install(|s| {
                    s.put(b"k", b"two", 0)?;
                    Err(io::Error::other("injected"))
                })
                .is_err()
        );
        drop(d);
        let (mut d, map) = dir.open(true);
        assert_eq!(map[b"k".as_slice()], b"Two");
        let cut = d.offset_cut().unwrap();
        d.append(&[Change::Delete(b"k"), Change::Put(b"done", b"ok", 0)])
            .unwrap();
        cut.install(|s| s.put(b"k", b"Two", 0)).unwrap();
        drop(d);
        assert!(!dir.0.join(wal_name(1)).exists());
        let (_, map) = dir.open(true);
        assert_eq!(map.len(), 1);
        assert_eq!(map[b"done".as_slice()], b"ok");
    }
    #[test]
    fn checkpoint_rejects_missing_or_damaged_anchor_and_tolerates_torn_tail() {
        let dir = Dir::new();
        let (mut d, _) = dir.open(true);
        d.append(&[Change::Put(b"x", b"origin", 0)]).unwrap();
        let cut = d.offset_cut().unwrap();
        let boundary = d.cursor;
        cut.install(|s| s.put(b"x", b"origin", 0)).unwrap();
        d.append(&[Change::Delete(b"x"), Change::Put(b"y", b"after", 0)])
            .unwrap();
        drop(d);
        let wal = dir.0.join(wal_name(1));
        let bytes = fs::read(&wal).unwrap();
        for n in boundary.offset as usize..bytes.len() {
            fs::write(&wal, &bytes[..n]).unwrap();
            let (db, state) = dir.open(true);
            assert_eq!(state.len(), 1);
            assert_eq!(state[b"x".as_slice()], b"origin");
            drop(db);
        }
        fs::write(&wal, &bytes[..boundary.offset as usize - 1]).unwrap();
        assert!(Disk::open(&dir.0, true, |_| Ok(())).is_err());
        let mut altered = bytes.clone();
        altered[boundary.previous as usize + 16] ^= 1;
        fs::write(&wal, altered).unwrap();
        assert!(Disk::open(&dir.0, true, |_| Ok(())).is_err());
        fs::write(&wal, &bytes).unwrap();
        let mut image = fs::read(dir.0.join("image")).unwrap();
        image[HEAD as usize] ^= 1;
        fs::write(dir.0.join("image"), &image).unwrap();
        assert!(Disk::open(&dir.0, true, |_| Ok(())).is_err());
        image[HEAD as usize] ^= 1;
        fs::write(dir.0.join("image"), &image).unwrap();
        fs::remove_file(wal).unwrap();
        assert!(Disk::open(&dir.0, true, |_| Ok(())).is_err());
    }
    #[test]
    fn offset_image_empty_origin_and_abandoned_cut() {
        let dir = Dir::new();
        let (mut d, _) = dir.open(true);
        drop(d.offset_cut().unwrap());
        let cut = d.offset_cut().unwrap();
        d.append(&[Change::Put(b"a", b"later", 0)]).unwrap();
        cut.install(|_| Ok(())).unwrap();
        drop(d);
        let (_, state) = dir.open(false);
        assert_eq!(state[b"a".as_slice()], b"later");
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn reopened_sync_mode_still_fences_the_earlier_write_prefix() {
        let dir = Dir::new();
        let (mut first, _) = dir.open(false);
        first
            .append(&[Change::Put(b"k", b"write-mode", 0)])
            .unwrap();
        drop(first);
        let (mut reopened, _) = dir.open(true);
        // A failing fence must prevent image installation even in the new
        // handle's Sync mode. The real WAL remains available for recovery.
        reopened.wal = Arc::new(File::open("/dev/null").unwrap());
        let cut = reopened.offset_cut().unwrap();
        assert!(cut.install(|s| s.put(b"k", b"write-mode", 0)).is_err());
        assert!(!dir.0.join("image").exists());
        drop(reopened);
        assert_eq!(dir.open(true).1[b"k".as_slice()], b"write-mode");
    }
    #[test]
    fn process_exit_during_offset_install_and_after_suffix_ack() {
        const E: &str = "NAZO_OFFSET_CRASH_DIR";
        if let Some(path) = std::env::var_os(E) {
            let mut db = Disk::open(Path::new(&path), true, |_| Ok(())).unwrap();
            db.append(&[Change::Put(b"x", b"before", 0)]).unwrap();
            let cut = db.offset_cut().unwrap();
            db.append(&[Change::Delete(b"x"), Change::Put(b"y", b"after", 0)])
                .unwrap();
            let phase = std::env::var("NAZO_OFFSET_CRASH_PHASE").unwrap();
            if phase == "captured" {
                std::process::exit(78);
            }
            cut.install(|s| {
                s.put(b"x", b"before", 0)?;
                if phase == "emitting" {
                    s.flush_block()?;
                    s.writer.flush()?;
                    std::process::exit(78);
                }
                Ok(())
            })
            .unwrap();
            std::process::exit(78);
        }
        for phase in ["captured", "emitting", "installed"] {
            let dir = Dir::new();
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("process_exit_during_offset_install_and_after_suffix_ack")
                .arg("--nocapture")
                .env(E, &dir.0)
                .env("NAZO_OFFSET_CRASH_PHASE", phase)
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(78), "{phase}: {:?}", out);
            let (_, state) = dir.open(true);
            assert_eq!(state.len(), 1);
            assert_eq!(state[b"y".as_slice()], b"after");
        }
    }
}
