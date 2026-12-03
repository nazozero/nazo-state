use super::*;
use sha2::{Digest, Sha256};

#[derive(Clone)]
pub(crate) struct Branch {
    dir: PathBuf,
    id: [u8; 16],
    pub(super) established: bool,
}

impl Branch {
    pub(crate) fn open(live: &Path, count: usize) -> io::Result<Self> {
        let dir = live
            .join("state.wal")
            .join(format!("layout-v1-{count}-sealed"));
        let anchor = dir.join("branch");
        let established = dir.join("complete").try_exists()?;
        if !anchor.try_exists()? {
            if established {
                return Err(invalid("missing source branch witness"));
            }
            for id in 0..count {
                if live.join(format!("shard-{id}/manifest")).try_exists()?
                    && !anchor.try_exists()?
                {
                    return Err(invalid("missing source branch witness"));
                }
            }
            let mut id = [0; 16];
            File::open("/dev/urandom")?.read_exact(&mut id)?;
            let stage = dir.join(format!("branch-{:032x}.next", u128::from_le_bytes(id)));
            let mut f = File::create_new(&stage)?;
            f.write_all(&id)?;
            f.sync_all()?;
            match fs::hard_link(&stage, &anchor) {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e),
            }
            fs::remove_file(stage)?;
            for p in [&dir, &live.join("state.wal"), &live.to_path_buf()] {
                File::open(p)?.sync_all()?;
            }
        }
        let id = fs::read(anchor)?
            .try_into()
            .map_err(|_| invalid("invalid branch identity"))?;
        Ok(Self {
            dir,
            id,
            established,
        })
    }

    pub(crate) fn finish_initialization(&self) -> io::Result<()> {
        if !self.established {
            match fs::create_dir(self.dir.join("complete")) {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e),
            }
            File::open(&self.dir)?.sync_all()?;
        }
        Ok(())
    }

    fn path(&self, ident: Identity) -> PathBuf {
        self.dir
            .join(format!("seal-{}.{}", ident.id, ident.generation & 1))
    }

    pub(crate) fn install(&self, seal: &Seal, id: usize, sync: bool) -> io::Result<()> {
        let generation = u64_at(&seal.manifest, 16);
        let target = self.dir.join(format!("seal-{id}.{}", generation & 1));
        let stage = self.dir.join(format!("seal-{id}.next"));
        let mut file = File::create(&stage)?;
        let mut owned = seal.clone();
        owned.branch = self.id;
        file.write_all(&owned.encode())?;
        if sync {
            file.sync_all()?;
        }
        fs::rename(stage, target)?;
        if sync {
            File::open(&self.dir)?.sync_all()?;
        }
        Ok(())
    }
}

pub(crate) const SEAL_LEN: usize = 8 + 16 + MANIFEST_LEN + 16 + 64 + 4;
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Seal {
    branch: [u8; 16],
    pub(super) manifest: [u8; MANIFEST_LEN],
    pub(crate) seq: u64,
    pub(super) wal_len: u64,
    pub(super) snapshot: [u8; 32],
    pub(super) wal: [u8; 32],
}

impl Seal {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(SEAL_LEN);
        b.extend_from_slice(b"NZSEAL01");
        b.extend_from_slice(&self.branch);
        b.extend_from_slice(&self.manifest);
        b.extend_from_slice(&self.seq.to_le_bytes());
        b.extend_from_slice(&self.wal_len.to_le_bytes());
        b.extend_from_slice(&self.snapshot);
        b.extend_from_slice(&self.wal);
        b.extend_from_slice(&crc32fast::hash(&b).to_le_bytes());
        b
    }

    pub(crate) fn decode(b: &[u8]) -> io::Result<Self> {
        if b.len() != SEAL_LEN
            || &b[..8] != b"NZSEAL01"
            || u32_at(b, SEAL_LEN - 4) != crc32fast::hash(&b[..SEAL_LEN - 4])
        {
            return Err(invalid("invalid source seal"));
        }
        let n = 24 + MANIFEST_LEN;
        Ok(Self {
            branch: b[8..24].try_into().unwrap(),
            manifest: b[24..n].try_into().unwrap(),
            seq: u64_at(b, n),
            wal_len: u64_at(b, n + 8),
            snapshot: b[n + 16..n + 48].try_into().unwrap(),
            wal: b[n + 48..n + 80].try_into().unwrap(),
        })
    }

    pub(crate) fn same_snapshot(&self, other: &Self) -> bool {
        self.manifest == other.manifest && self.snapshot == other.snapshot
    }
}

pub(super) fn file_hash(file: File, len: u64) -> io::Result<Sha256> {
    let mut hash = Sha256::new();
    if io::copy(&mut file.take(len), &mut hash)? != len {
        return Err(invalid("short sealed file"));
    }
    Ok(hash)
}

pub(super) struct WriterSeal {
    pub(super) branch: Branch,
    pub(super) expected: Seal,
    pub(super) wal_hash: Sha256,
}

impl WriterSeal {
    pub(super) fn generation(
        branch: &Branch,
        root: Manifest,
        hash: Sha256,
        sync: bool,
    ) -> io::Result<Self> {
        let wal_hash = Sha256::new_with_prefix(root.identity.header(WAL_MAGIC));
        let expected = Seal {
            branch: branch.id,
            manifest: root.encode(),
            seq: root.identity.cut,
            wal_len: HEADER as u64,
            snapshot: hash.finalize().into(),
            wal: wal_hash.clone().finalize().into(),
        };
        branch.install(&expected, root.identity.id as usize, sync)?;
        Ok(Self {
            branch: branch.clone(),
            expected,
            wal_hash,
        })
    }

    pub(super) fn recover(branch: &Branch, root: Manifest) -> io::Result<Self> {
        let expected = Seal::decode(&fs::read(branch.path(root.identity))?)?;
        if expected.branch != branch.id
            || expected.manifest != root.encode()
            || expected.wal_len < HEADER as u64
        {
            return Err(invalid(
                "source seal disagrees with selected manifest or branch",
            ));
        }
        Ok(Self {
            branch: branch.clone(),
            expected,
            wal_hash: Sha256::new(),
        })
    }

    pub(super) fn appended(&mut self, fields: &[u8], key: &[u8], value: &[u8], crc: &[u8]) {
        for bytes in [fields, key, value, crc] {
            self.wal_hash.update(bytes);
        }
    }

    pub(super) fn flush(&mut self, seq: u64, bytes: u64, sync: bool) -> io::Result<()> {
        self.expected.seq = seq;
        self.expected.wal_len = HEADER as u64 + bytes;
        self.expected.wal = self.wal_hash.clone().finalize().into();
        self.branch.install(
            &self.expected,
            u32_at(&self.expected.manifest, 8) as usize,
            sync,
        )
    }
}
