#![cfg(all(target_os = "linux", feature = "persistence"))]
use nazo_state::{DurableStore, WriteStore};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};
type S = DurableStore;
type W = WriteStore;
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "nazo-parallel-prefix-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn root(p: &Path) -> Vec<u8> {
    fs::read(p.join("state.wal")).unwrap()[..8].to_vec()
}
#[test]
fn existing_format_wins_and_both_contracts_reopen() -> io::Result<()> {
    let old = Temp::new();
    drop(W::open(&old.0)?);
    let first = root(&old.0);
    drop(S::open_parallel_with_shards(&old.0, 8)?);
    assert_eq!(root(&old.0), first);
    let d = Temp::new();
    let s = S::open_parallel_with_shards(&d.0, 8)?;
    assert!(matches!(W::open(&d.0),Err(e) if e.kind()==io::ErrorKind::WouldBlock));
    assert_ne!(root(&d.0), first);
    s.replace_many_owned(vec![(vec![1], vec![91; 16384]), (vec![2], vec![31; 16384])])?;
    drop(s);
    let w = W::open(&d.0)?;
    let before = w.written_prefix()?.sequence();
    assert_eq!(w.remove(vec![1])?, Some(vec![91; 16384]));
    w.insert(vec![3], vec![])?;
    let end = w.written_prefix()?;
    assert_eq!(end.sequence(), before + 2);
    end.sync()?;
    w.checkpoint()?;
    assert_eq!(w.written_prefix()?.sequence(), end.sequence());
    drop(w);
    let s = S::open(&d.0)?;
    assert!(s.read(&[1], |v| v.is_none())?);
    assert_eq!(
        s.read(&[2], |v| v.map(<[u8]>::to_vec))?,
        Some(vec![31; 16384])
    );
    assert_eq!(s.read(&[3], |v| v.map(<[u8]>::to_vec))?, Some(vec![]));
    Ok(())
}
#[test]
fn rollback_of_data_cannot_discard_certified_prefix() -> io::Result<()> {
    let d = Temp::new();
    let s = S::open_parallel_with_shards(&d.0, 8)?;
    s.insert(vec![1], vec![0; 16384])?;
    drop(s);
    let data = fs::read_dir(&d.0)?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .find(|f| {
            f.path().extension().is_some_and(|e| e == "data") && f.metadata().unwrap().len() > 0
        })
        .unwrap()
        .path();
    let saved = fs::read(&data)?;
    fs::write(&data, [])?;
    assert!(matches!(W::open(&d.0),Err(e) if e.kind()==io::ErrorKind::InvalidData));
    fs::write(&data, saved)?;
    assert_eq!(S::open(&d.0)?.read(&[1], |v| v.unwrap().len())?, 16384);
    Ok(())
}

#[test]
fn a_checkpoint_truncated_to_an_empty_root_is_rejected() -> io::Result<()> {
    let d = Temp::new();
    let s = S::open_parallel_with_shards(&d.0, 8)?;
    s.insert(vec![1], vec![7; 16384])?;
    s.checkpoint()?;
    drop(s);
    let root = d.0.join("state.wal");
    let original = fs::read(&root)?;
    fs::write(&root, &original[..24])?;
    assert!(matches!(S::open(&d.0),Err(e) if e.kind()==io::ErrorKind::InvalidData));
    assert_eq!(fs::read(&root)?, &original[..24]);
    fs::write(&root, original)?;
    assert!(S::open(&d.0)?.read(&[1], |v| v.unwrap() == [7; 16384])?);
    Ok(())
}

#[test]
fn unrelated_valid_ordinary_root_cannot_hide_committed_extents() -> io::Result<()> {
    let old = Temp::new();
    drop(W::open(&old.0)?);
    let dir = Temp::new();
    let db = S::open_parallel_with_shards(&dir.0, 8)?;
    db.replace_many_owned(vec![(vec![1], vec![17]), (vec![2], vec![19])])?;
    drop(db);
    let root = dir.0.join("state.wal");
    let real = fs::read(&root)?;
    fs::copy(old.0.join("state.wal"), &root)?;
    assert!(matches!(S::open(&dir.0), Err(e) if e.kind()==io::ErrorKind::InvalidData));
    fs::write(root, real)?;
    let db = S::open(&dir.0)?;
    assert_eq!(db.read(&[1], |v| v.map(<[u8]>::to_vec))?, Some(vec![17]));
    assert_eq!(db.read(&[2], |v| v.map(<[u8]>::to_vec))?, Some(vec![19]));
    Ok(())
}

#[test]
fn default_sync_creates_extents_and_preserves_existing_wal() -> io::Result<()> {
    let fresh = Temp::new();
    let sync = S::open(&fresh.0)?;
    sync.replace_many_owned(vec![(vec![1], vec![7]), (vec![2], vec![9])])?;
    assert_eq!(root(&fresh.0), b"NZHYB257");
    drop(sync);
    assert_eq!(
        W::open(&fresh.0)?.read(&[2], |v| v.map(<[u8]>::to_vec))?,
        Some(vec![9])
    );
    let ordinary = Temp::new();
    drop(W::open(&ordinary.0)?);
    let format = root(&ordinary.0);
    drop(S::open(&ordinary.0)?);
    assert_eq!(root(&ordinary.0), format);
    Ok(())
}

#[test]
fn missing_root_cannot_clean_committed_or_unrelated_lanes() -> io::Result<()> {
    let dir = Temp::new();
    let db = S::open(&dir.0)?;
    db.replace_many_owned(vec![(vec![1], vec![7]), (vec![2], vec![9])])?;
    drop(db);
    let root_path = dir.0.join("state.wal");
    let saved = fs::read(&root_path)?;
    fs::remove_file(&root_path)?;
    for marker in [None, Some(saved.clone()), Some(vec![0; 24])] {
        if let Some(b) = marker {
            fs::write(dir.0.join("prefix.tmp"), b)?;
        }
        assert!(matches!(S::open(&dir.0), Err(e) if e.kind()==io::ErrorKind::InvalidData));
    }
    fs::write(&root_path, saved)?;
    assert_eq!(
        S::open(&dir.0)?.read(&[1], |v| v.map(<[u8]>::to_vec))?,
        Some(vec![7])
    );
    Ok(())
}

#[test]
fn interrupted_empty_creation_is_retriable_but_cannot_discard_a_foreign_generation()
-> io::Result<()> {
    let d = Temp::new();
    drop(S::open(&d.0)?);
    let mark = d.0.join("state.wal");
    let intent = d.0.join("prefix.tmp");
    fs::rename(&mark, &intent)?;
    let header = fs::read(&intent)?;
    let generation = u64::from_le_bytes(header[8..16].try_into().unwrap());
    fs::remove_file(d.0.join(format!("p256-{generation:016x}-2.proof")))?;
    let foreign = d.0.join(format!("p256-{:016x}-0.data", !generation));
    fs::write(&foreign, [])?;
    assert!(matches!(S::open(&d.0), Err(e) if e.kind()==io::ErrorKind::InvalidData));
    assert!(foreign.exists() && intent.exists() && !mark.exists());
    fs::remove_file(foreign)?;
    S::open(&d.0)?.insert(vec![2], vec![3])?;
    assert_eq!(
        S::open(&d.0)?.read(&[2], |x| x.map(<[u8]>::to_vec))?,
        Some(vec![3])
    );
    Ok(())
}

#[test]
fn proofs_from_different_lanes_must_agree_at_every_shared_ticket() -> io::Result<()> {
    let dir = Temp::new();
    let db = S::open_parallel_with_shards(&dir.0, 8)?;
    for n in 0u8..3 {
        db.put(b"k", &[n], None)?;
    }
    drop(db);
    let mut proofs = fs::read_dir(&dir.0)?
        .map(|item| item.map(|item| item.path()))
        .collect::<io::Result<Vec<_>>>()?;
    proofs.retain(|p| p.extension().is_some_and(|e| e == "proof"));
    proofs.sort();
    // A single writer uses lane 0. Reproduce a second valid certificate for
    // its middle ticket, then corrupt only that digest and reseal the header.
    let bytes = fs::read(&proofs[0])?;
    let mut middle = bytes[45..90].to_vec();
    for conflict in [false, true] {
        if conflict {
            middle[32] ^= 1;
        }
        let mut hash = crc32fast::Hasher::new_with_initial(6); // lane 1 proof
        hash.update(&middle[..40]);
        middle[40..44].copy_from_slice(&hash.finalize().to_le_bytes());
        fs::write(&proofs[1], &middle)?;
        if conflict {
            assert!(matches!(S::open(&dir.0), Err(e) if e.kind() == io::ErrorKind::InvalidData));
            assert_eq!(fs::read(&proofs[1])?, middle);
        } else {
            assert!(S::open(&dir.0)?.read(b"k", |v| v == Some(&[2][..]))?);
        }
    }
    Ok(())
}
