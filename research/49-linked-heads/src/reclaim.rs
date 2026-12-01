/// A pinned immutable inode. Consuming or dropping the token releases its open fd.
#[derive(Debug)]
pub struct Owner {
    file: std::fs::File,
    directory: (u64, u64),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ReclaimStats {
    pub read_bytes: u64,
    pub written_bytes: u64,
    pub heads_checked: u32,
    pub heads_replaced: u32,
}

impl<K, V> Native<K, V>
where
    K: Eq + Hash + Serialize + DeserializeOwned,
    V: Serialize + DeserializeOwned,
{
    /// Pin the immutable home of a key's bucket, including an absent key.
    pub fn owner_of<Q: Hash + Eq + ?Sized>(&self, key: &Q) -> io::Result<Owner>
    where
        K: Borrow<Q>,
    {
        self.owner_at(self.route(key) as u32)
    }

    /// Available after reopening, without retaining a token from an earlier handle.
    pub fn owner_at(&self, bucket: u32) -> io::Result<Owner> {
        if bucket as usize >= self.lanes.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "bucket outside geometry",
            ));
        }
        let _guard = self.lock(bucket as usize);
        Ok(Owner {
            file: self.disk.owner_file(bucket)?,
            directory: self.disk.directory_id()?,
        })
    }

    /// Repack surviving canonical members only if the replacement is at most half as large.
    /// A successful rewrite changes generations but preserves every live value and absolute TTL.
    pub fn reclaim(&self, owner: Owner) -> io::Result<ReclaimStats> {
        self.reclaim_with(owner, |_, _| Ok(()))
    }

    fn reclaim_with(
        &self,
        mut owner: Owner,
        hook: impl FnMut(&str, u32) -> io::Result<()>,
    ) -> io::Result<ReclaimStats> {
        use std::io::Read;
        use std::os::unix::fs::MetadataExt;

        self.healthy()?;
        if self.disk.directory_id()? != owner.directory {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "owner belongs to another store",
            ));
        }
        let source = owner.file.metadata()?;
        let mut stats = ReclaimStats::default();
        if source.nlink() == 0 {
            return Ok(stats);
        }
        let frames = {
            let mut raw = Vec::new();
            owner.file.read_to_end(&mut raw)?;
            stats.read_bytes = raw.len() as u64;
            crate::format::decode(self.disk.schema(), &raw)?
        };
        if frames.iter().any(|b| b.id as usize >= self.lanes.len()) {
            return Err(invalid("source member outside geometry"));
        }
        // Decode already established ascending, distinct ids. Acquire the same locks
        // as a foreground transaction and retain them until its RAM images are installed.
        let mut lanes: Vec<_> = frames.iter().map(|b| self.lock(b.id as usize)).collect();
        self.healthy()?;
        let mut survivors = Vec::new();
        let mut destination_bytes = crate::format::OBJECT_OVERHEAD;
        for (pos, frame) in frames.into_iter().enumerate() {
            stats.heads_checked += 1;
            let stat = self.disk.owner_file(frame.id)?.metadata()?;
            if (stat.dev(), stat.ino()) != (source.dev(), source.ino()) {
                continue;
            }
            if frame != lanes[pos].image {
                return Err(invalid("live owner disagrees with resident bucket image"));
            }
            destination_bytes += crate::format::bucket_wire_len(&frame);
            survivors.push((pos, frame));
        }
        if survivors.is_empty() || destination_bytes > stats.read_bytes / 2 {
            return Ok(stats);
        }
        let (positions, mut images): (Vec<_>, Vec<_>) = survivors.into_iter().unzip();
        for image in &mut images {
            image.generation = image
                .generation
                .checked_add(1)
                .ok_or_else(|| invalid("bucket generation exhausted"))?;
        }
        self.disk.publish_with(&images, hook)?;
        stats.written_bytes = destination_bytes;
        stats.heads_replaced = images.len() as u32;
        for (pos, image) in positions.into_iter().zip(images) {
            lanes[pos].image = image;
        }
        drop(lanes);
        self.healthy()?;
        Ok(stats)
    }
}

#[cfg(test)]
mod reclaim_tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU64;

    const B: u32 = 4;
    const SCHEMA: u64 = 74049;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    type State = Native<u64, Vec<u8>>;

    struct Fixture(PathBuf);
    impl Fixture {
        fn create() -> (Self, State, [u64; 4]) {
            let path = std::env::temp_dir().join(format!(
                "lh-reclaim-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let store = State::create(&path, B, SCHEMA).unwrap();
            let mut keys = [None; 4];
            for k in 0u64.. {
                keys[store.route(&k)].get_or_insert(k);
                if keys.iter().all(Option::is_some) {
                    break;
                }
            }
            (Self(path), store, keys.map(Option::unwrap))
        }

        fn open(&self) -> State {
            State::open(&self.0, B, SCHEMA).unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn pinned_old_owner_never_republishes_newer_heads_and_frees_only_after_close() {
        let (f, store, keys) = Fixture::create();
        let [hot, cold, tombstone, changed] = keys;
        store.insert(tombstone, vec![55]).unwrap();
        let ttl = Instant::now() + Duration::from_secs(600);
        store
            .transaction(keys, |_| {
                (
                    [
                        Change::set(vec![1; 65536]),
                        Change::until(vec![2], ttl),
                        Change::Delete,
                        Change::set(vec![3]),
                    ],
                    (),
                )
            })
            .unwrap();
        let selected = store.owner_of(&hot).unwrap();
        let stale = store.owner_at(store.route(&hot) as u32).unwrap();
        let held = selected.file.try_clone().unwrap();
        let source_bytes = held.metadata().unwrap().len();
        store.remove(hot).unwrap();
        store.insert(changed, vec![99]).unwrap();
        assert_eq!(held.metadata().unwrap().nlink(), 2);
        drop(store);
        let reopened = f.open();
        let result = reopened.reclaim(selected).unwrap();
        assert_eq!(result.heads_checked, 4);
        assert_eq!(result.heads_replaced, 2);
        assert_eq!(result.read_bytes, source_bytes);
        let owner = reopened.owner_of(&cold).unwrap();
        let meta = owner.file.metadata().unwrap();
        assert_eq!(result.written_bytes, meta.len());
        assert_eq!(meta.nlink(), 2);
        assert!(result.written_bytes * 2 <= result.read_bytes);
        // Filesystem has dropped its names; this still-open file pins the old blocks.
        assert_eq!(held.metadata().unwrap().nlink(), 0);
        assert_eq!(held.metadata().unwrap().len(), source_bytes);
        drop(held);
        drop(reopened);
        let verified = f.open();
        assert_eq!(verified.reclaim(stale).unwrap(), ReclaimStats::default());
        assert_eq!(verified.read(&hot, |v| v.cloned()).unwrap(), None);
        assert_eq!(verified.read(&tombstone, |v| v.cloned()).unwrap(), None);
        assert_eq!(
            verified.read(&changed, |v| v.cloned()).unwrap(),
            Some(vec![99])
        );
        verified
            .update(cold, |v| {
                let row = v.unwrap();
                assert_eq!(*row.value, vec![2]);
                let remaining = row
                    .expires_at
                    .unwrap()
                    .saturating_duration_since(Instant::now());
                assert!(
                    remaining > Duration::from_secs(300) && remaining <= Duration::from_secs(600)
                );
                (Change::Keep, ())
            })
            .unwrap();
    }

    #[test]
    fn restarted_cold_owner_finds_debt_and_threshold_skips_unprofitable_rewrite() {
        let (f, store, [a, b, _, _]) = Fixture::create();
        store
            .transaction([a, b], |_| {
                ([Change::set(vec![8; 4096]), Change::set(vec![1])], ())
            })
            .unwrap();
        let intact = store.reclaim(store.owner_of(&b).unwrap()).unwrap();
        assert!(intact.read_bytes > 4096);
        assert_eq!(
            (
                intact.heads_checked,
                intact.heads_replaced,
                intact.written_bytes
            ),
            (2, 0, 0)
        );
        store.remove(a).unwrap();
        let cold_id = store.route(&b) as u32;
        drop(store);
        let reopened = f.open();
        let outcome = reopened
            .reclaim(reopened.owner_at(cold_id).unwrap())
            .unwrap();
        assert_eq!(outcome.heads_replaced, 1);
        assert_eq!(
            outcome.written_bytes,
            reopened
                .owner_at(cold_id)
                .unwrap()
                .file
                .metadata()
                .unwrap()
                .len()
        );
        let all_live = reopened
            .reclaim(reopened.owner_at(cold_id).unwrap())
            .unwrap();
        assert_eq!(all_live.heads_replaced, 0);
        assert_eq!(all_live.written_bytes, 0);
    }

    #[test]
    #[ignore]
    fn reclaim_kill_worker() {
        let path = std::env::var_os("LH_RECLAIM_PATH").unwrap();
        let cut = std::env::var("LH_RECLAIM_CUT").unwrap();
        let s = State::open(Path::new(&path), B, SCHEMA).unwrap();
        s.reclaim_with(s.owner_at(1).unwrap(), |stage, id| {
            if id == 1 && cut == stage {
                // Worker exits inside publish; no Rust Drop or successful return.
                unsafe {
                    libc::kill(libc::getpid(), libc::SIGKILL);
                }
                panic!("SIGKILL did not terminate worker");
            }
            Ok(())
        })
        .unwrap();
        panic!("did not reach requested cut");
    }

    #[test]
    fn kill_during_reclaim_repair_then_reclaim_again() {
        use std::os::unix::process::ExitStatusExt;
        use std::process::Command;
        for cut in ["data", "rename"] {
            let (f, store, [hot, cold, tomb, _]) = Fixture::create();
            store.insert(tomb, vec![55]).unwrap();
            store
                .transaction([hot, cold, tomb], |_| {
                    (
                        [
                            Change::set(vec![1; 65536]),
                            Change::set(vec![2]),
                            Change::Delete,
                        ],
                        (),
                    )
                })
                .unwrap();
            store.remove(hot).unwrap();
            let old_gen = store.lock(1).image.generation;
            let tomb_gen = store.lock(2).image.generation;
            drop(store);
            let worker = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "native::reclaim_tests::reclaim_kill_worker",
                ])
                .env("LH_RECLAIM_PATH", &f.0)
                .env("LH_RECLAIM_CUT", cut)
                .output()
                .unwrap();
            assert_eq!(worker.status.signal(), Some(libc::SIGKILL), "{:?}", worker);
            let reopened = f.open();
            assert_eq!(
                reopened.lock(1).image.generation,
                old_gen + u64::from(cut == "rename")
            );
            assert_eq!(
                reopened.lock(2).image.generation,
                tomb_gen + u64::from(cut == "rename")
            );
            let result = reopened.reclaim(reopened.owner_at(1).unwrap()).unwrap();
            assert_eq!(result.heads_replaced, if cut == "data" { 2 } else { 0 });
            drop(reopened);
            let verified = f.open();
            assert_eq!(verified.lock(1).image.generation, old_gen + 1);
            assert_eq!(verified.lock(2).image.generation, tomb_gen + 1);
            assert!(verified.read(&hot, |row| row.is_none()).unwrap());
            assert!(verified.read(&tomb, |row| row.is_none()).unwrap());
            assert_eq!(
                verified.read(&cold, |row| row.cloned()).unwrap(),
                Some(vec![2])
            );
        }
    }

    /// Run explicitly on Linux tmpfs, separate from pass/fail correctness tests.
    #[test]
    #[ignore]
    fn reclaim_cost_receipt() {
        const SAMPLES: usize = 1024;
        fn process_ns() -> u64 {
            let mut t = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            // Valid, writable timespec for this process's CPU clock.
            assert_eq!(
                unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) },
                0
            );
            (t.tv_sec as u64) * 1_000_000_000 + t.tv_nsec as u64
        }
        let mut times = [Vec::with_capacity(SAMPLES), Vec::with_capacity(SAMPLES)];
        let mut cpu = [0u64; 2];
        let mut profiles = [ReclaimStats::default(); 2];
        let (_dir, store, [hot, cold, tomb, _]) = Fixture::create();
        store.insert(tomb, vec![55]).unwrap();
        for i in 0..SAMPLES {
            store
                .transaction([hot, cold, tomb], |_| {
                    (
                        [
                            Change::set(vec![i as u8; 65536]),
                            Change::set(vec![13]),
                            Change::Delete,
                        ],
                        (),
                    )
                })
                .unwrap();
            for j in 0..2 {
                if j == 1 {
                    store.remove(hot).unwrap();
                }
                let cpu_start = process_ns();
                let start = Instant::now();
                let actual = store.reclaim(store.owner_of(&cold).unwrap()).unwrap();
                times[j].push(start.elapsed().as_nanos() as u64);
                cpu[j] += process_ns() - cpu_start;
                if i == 0 {
                    profiles[j] = actual;
                }
                assert_eq!(actual, profiles[j]);
            }
        }
        let status = fs::read_to_string("/proc/self/status").unwrap();
        let high = status
            .lines()
            .find_map(|line| line.strip_prefix("VmHWM:"))
            .unwrap();
        println!("RECEIPT_HWM {}", high.split_whitespace().next().unwrap());
        for (j, kind) in ["skip_all_live", "reclaim_two_survivors"]
            .iter()
            .enumerate()
        {
            let s = profiles[j];
            assert_eq!(
                (s.heads_checked, s.heads_replaced),
                (3, if j == 0 { 0 } else { 2 })
            );
            times[j].sort_unstable();
            let at = |n: usize| times[j][(SAMPLES * n).div_ceil(1000) - 1];
            println!(
                "RECEIPT {{\"case\":\"{kind}\",\"samples\":{SAMPLES},\"read_B\":{},\"written_B\":{},\"heads_checked\":{},\"heads_replaced\":{},\"CPU_ns_total\":{},\"p50_ns\":{},\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{},\"max_ns\":{}}}",
                s.read_bytes,
                s.written_bytes,
                s.heads_checked,
                s.heads_replaced,
                cpu[j],
                at(500),
                at(950),
                at(990),
                at(999),
                at(1000)
            );
        }
    }

    #[test]
    fn foreign_owner_is_rejected() {
        let (_a, first, _) = Fixture::create();
        let (_b, other, _) = Fixture::create();
        assert_eq!(
            other
                .reclaim(first.owner_at(0).unwrap())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
