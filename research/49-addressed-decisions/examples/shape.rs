//! Count published representation bytes. No timings, block-I/O or device measurements.
use local_decision::{Changes, Disk, leaf_for, path_for};
use std::{env, fs, io, path::Path};

const LEAVES: u32 = 64;
const TXS: usize = 256;
const SCHEMA: u64 = 1;

fn key_sets() -> Vec<Vec<[u8; 8]>> {
    let mut buckets = vec![Vec::new(); LEAVES as usize];
    for serial in 0u64.. {
        let key = serial.to_le_bytes();
        let i = (leaf_for(&key, LEAVES) - LEAVES) as usize;
        if buckets[i].len() < 8 {
            buckets[i].push(key);
            if buckets.iter().all(|bucket| bucket.len() == 8) {
                break;
            }
        }
    }
    buckets
}

fn head_size(dir: &Path, home: u32) -> io::Result<u64> {
    Ok(fs::metadata(dir.join(format!("h-{home}")))?.len())
}

struct Counts {
    member_writes: u64,
    published_bytes: u64,
    open_bytes: u64,
    point_bytes: u64,
    reads_verified: u32,
}

fn exercise(dir: &Path, keys: &[Vec<[u8; 8]>], cross: bool) -> io::Result<Counts> {
    let mut disk = Disk::create(dir, LEAVES, SCHEMA)?;
    let empty = head_size(dir, 1)?;
    // 16-byte store identity and a 4-byte checksum bound to the expected home.
    assert_eq!(empty, 20);
    let mut published_bytes = 0;
    let mut member_writes = 0;
    for t in 0..TXS {
        // Both orders insert exactly the same 512 distinct keys and 32-byte values.
        let (a, b) = if cross {
            (keys[t % 32][t / 32], keys[32 + t % 32][t / 32])
        } else {
            (keys[t % 64][2 * (t / 64)], keys[t % 64][2 * (t / 64) + 1])
        };
        let home = if cross { 1 } else { leaf_for(&a, LEAVES) };
        assert!(path_for(&a, LEAVES).any(|x| x == home));
        assert!(path_for(&b, LEAVES).any(|x| x == home));
        let changes: Changes = [a, b]
            .into_iter()
            .map(|k| (k.to_vec(), (Some(k.repeat(4)), None)))
            .collect();
        disk.commit(changes)?;
        let length = head_size(dir, home)?;
        // Each row contains revision, key length, key, tag, value length and value.
        let visits = if cross {
            t + 1
        } else {
            t / LEAVES as usize + 1
        };
        let rows = 2 * visits as u64;
        assert_eq!(length, empty + rows * 57);
        member_writes += rows;
        published_bytes += length;
    }
    drop(disk);
    let disk = Disk::open(dir, LEAVES, SCHEMA)?;
    // Derive bytes from the lengths of files the eager open / one cold Disk::get
    // actually read in this format; this does not count page-cache/block traffic.
    let mut open_bytes = fs::metadata(dir.join("FORMAT"))?.len();
    for h in 1..(2 * LEAVES) {
        open_bytes += head_size(dir, h)?;
    }
    let probe = &keys[0][0];
    let mut point_bytes = 0;
    for h in path_for(probe, LEAVES) {
        point_bytes += head_size(dir, h)?;
    }
    let mut reads_verified = 0;
    for key in keys.iter().flatten() {
        let record = disk.get(key)?.expect("missing written key");
        assert_eq!(record.revision, 1);
        assert_eq!(record.value, Some(key.repeat(4)));
        assert_eq!(record.expiry, None);
        reads_verified += 1;
    }
    assert_eq!(member_writes, if cross { 65_792 } else { 1_280 });
    assert_eq!(published_bytes, empty * TXS as u64 + 57 * member_writes);
    assert_eq!(open_bytes, 31_764);
    assert_eq!(point_bytes, if cross { 29_324 } else { 596 });
    Ok(Counts {
        member_writes,
        published_bytes,
        open_bytes,
        point_bytes,
        reads_verified,
    })
}

fn output(label: &str, counts: Counts, comma: &str) {
    println!("  \"{label}\": {{");
    println!("    \"published_member_writes\": {},", counts.member_writes);
    println!("    \"published_image_bytes\": {},", counts.published_bytes);
    println!(
        "    \"strict_open_canonical_bytes\": {},",
        counts.open_bytes
    );
    println!(
        "    \"one_touched_key_path_bytes\": {},",
        counts.point_bytes
    );
    println!(
        "    \"reopened_values_verified\": {}",
        counts.reads_verified
    );
    println!("  }}{comma}");
}

fn main() -> io::Result<()> {
    // Pass a new path on tmpfs, e.g. /dev/shm/my-empty-shape-run. Existing paths
    // are rejected; only this program's freshly created directory is cleaned up.
    let root = env::args_os().nth(1).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "pass a fresh scratch directory path",
        )
    })?;
    let root = Path::new(&root);
    fs::create_dir(root)?;
    let run = (|| {
        let keys = key_sets();
        let cross = exercise(&root.join("cross"), &keys, true)?;
        let local = exercise(&root.join("local"), &keys, false)?;
        println!("{{");
        println!("  \"commits_per_case\": {TXS},");
        println!("  \"leaves\": {LEAVES},");
        println!("  \"key_bytes\": 8,");
        println!("  \"value_bytes\": 32,");
        println!("  \"point_homes\": 7,");
        println!("  \"strict_open_homes\": 127,");
        output("cross_top_split", cross, ",");
        output("same_leaf_round_robin", local, "");
        println!("}}");
        Ok(())
    })();
    fs::remove_dir_all(root)?;
    run
}
