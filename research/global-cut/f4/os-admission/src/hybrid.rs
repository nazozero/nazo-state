use kevy_persist::{Aof, Argv, Fsync, ReplayMode, ReplaySummary, replay_aof_in_place};
use kevy_resp::ArgvView;
use nazo_shard_persistence::{MemoryShard, ShardState};
use parking_lot::Mutex;
use std::{
    fs::{self, File},
    io,
    path::Path,
    sync::Arc,
};

const CAPACITY: u64 = 4 * 1024 * 1024;
struct Frame<'a>(&'a [&'a [u8]]);
impl std::ops::Index<usize> for Frame<'_> {
    type Output = [u8];
    fn index(&self, i: usize) -> &Self::Output {
        self.0[i]
    }
}
impl ArgvView for Frame<'_> {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn get(&self, i: usize) -> Option<&[u8]> {
        self.0.get(i).copied()
    }
}

struct Part {
    table: MemoryShard,
    aof: Aof,
    failed: bool,
}
pub struct Shards {
    parts: Vec<Mutex<Part>>,
    staged: bool,
    _owner: File,
}
fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

pub fn shard(key: &[u8], n: usize) -> usize {
    let h = key.iter().fold(0xcbf29ce484222325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    ((h ^ (h >> 32)) as usize) & (n - 1)
}

impl Shards {
    pub fn open(dir: &Path, n: usize, staged: bool) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let owner = File::open(dir)?;
        owner.try_lock().map_err(io::Error::other)?;
        let marker = dir.join(format!(
            "admission-v1-{n}-{}",
            if staged { "stage" } else { "direct" }
        ));
        let established = marker.is_dir();
        if !established && fs::read_dir(dir)?.next().is_some() {
            return Err(invalid("foreign or interrupted layout"));
        }
        let mut parts = Vec::with_capacity(n);
        for id in 0..n {
            let log = dir.join(format!("shard-{id}.aof"));
            let stage = dir.join(format!("shard-{id}.stage"));
            if established && (!log.is_file() || staged && !stage.is_file()) {
                return Err(invalid("missing selected file"));
            }
            let mut table = MemoryShard::default();
            let mut valid = true;
            let mut apply = |argv: &mut Argv| {
                let mutation = match argv.len() {
                    2 if &argv[0][..] == b"DEL" => None,
                    3 if &argv[0][..] == b"SET" => Some(Arc::new(argv[2].to_vec())),
                    _ => {
                        valid = false;
                        return;
                    }
                };
                if shard(&argv[1], n) != id {
                    valid = false;
                    return;
                }
                table.apply(Arc::from(&argv[1][..]), mutation);
            };
            let report =
                replay_aof_in_place(&log, ReplayMode::Strict, ReplaySummary::Quiet, &mut apply)?;
            if report.corrupt || report.dropped_bytes != 0 {
                return Err(invalid("unexpected AOF tail"));
            }
            let mut aof = Aof::open_after_replay(
                &log,
                Fsync::No,
                ReplayMode::Strict,
                Some(report.replayed_bytes),
            )?;
            if staged {
                let r = aof.open_stage(&stage, CAPACITY, &mut apply)?;
                if r.discarded.is_some() || r.torn || aof.stage_path().is_none() {
                    return Err(invalid("invalid stage"));
                }
            }
            if !valid {
                return Err(invalid("unsupported record"));
            }
            parts.push(Mutex::new(Part {
                table,
                aof,
                failed: false,
            }));
        }
        if !established {
            fs::create_dir(marker)?;
            owner.sync_all()?;
        }
        Ok(Self {
            parts,
            staged,
            _owner: owner,
        })
    }

    pub fn write(&self, key: Vec<u8>, val: Option<Vec<u8>>) -> io::Result<()> {
        let mut p = self.parts[shard(&key, self.parts.len())].lock();
        if p.failed {
            return Err(io::Error::other("shard failed"));
        }
        let k: Arc<[u8]> = key.into();
        let v = val.map(Arc::new);
        let result = match &v {
            Some(v) => p.aof.append(&Frame(&[b"SET", &k, v])),
            None => p.aof.append(&Frame(&[b"DEL", &k])),
        }
        .and_then(|_| {
            if self.staged {
                Ok(())
            } else {
                p.aof.tick().map(|_| ())
            }
        });
        if let Err(e) = result {
            p.failed = true;
            return Err(e);
        }
        p.table.apply(k, v);
        Ok(())
    }
    pub fn read(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>)) -> io::Result<()> {
        let p = self.parts[shard(key, self.parts.len())].lock();
        if p.failed {
            return Err(io::Error::other("shard failed"));
        }
        f(p.table.get(key));
        Ok(())
    }
    pub fn barrier(&self) -> io::Result<()> {
        for part in &self.parts {
            let mut p = part.lock();
            if p.failed {
                return Err(io::Error::other("shard failed"));
            }
            if let Err(e) = p.aof.sync_now() {
                p.failed = true;
                return Err(e);
            }
        }
        Ok(())
    }
}
