// Copy next to physical_alias.rs under examples/ in an af3f425 checkout.
// Run: cargo run --locked --features persistence --example alias_real_fixture -- <new-output-dir>
use nazo_state::DurableStore;
use std::{env, fs, path::Path, time::{Duration, Instant}};

#[allow(dead_code)]
mod codec {
    include!("physical_alias.rs");

    pub(super) fn roundtrip(inputs: &[Vec<u8>], seed: usize) -> (Vec<Vec<u8>>, [usize; 6]) {
        let (mut encoder, mut decoder) = (Anchor::default(), Anchor::default());
        let mut counts = [0; 6]; // seed + sample: old bytes, candidate bytes, ref count
        let mut outputs = vec![];
        for (i, raw) in inputs.iter().enumerate() {
            let record = encoder.encode(raw);
            let reproduced = decoder.decode(&record).unwrap();
            assert_eq!(raw.as_slice(), reproduced.as_slice());
            outputs.push(reproduced);
            let group = usize::from(i >= seed) * 3;
            counts[group] += OUTER_HEADER + raw.len();
            counts[group + 1] += OUTER_HEADER + record.len();
            counts[group + 2] += usize::from(record[0] == 1);
        }
        (outputs, counts)
    }
}

fn key(i: usize) -> Vec<u8> {
    let mut k = b"nazo-ttl-fixture".to_vec();
    k[0] = i as u8;
    k
}

fn bytes(id: usize) -> Vec<u8> {
    let mut x = 0x6a09e667u32.wrapping_add(id as u32);
    let mut v: Vec<u8> = (0..4096).map(|_| {
        x ^= x << 13; x ^= x >> 17; x ^= x << 5; (x >> 8) as u8
    }).collect();
    v[0] = id as u8;
    v
}

fn parse(bytes: &[u8]) -> Vec<Vec<u8>> {
    assert_eq!(&bytes[..8], b"NZSTATE1");
    let mut cursor = 8;
    let mut payloads = vec![];
    while cursor < bytes.len() {
        let h = &bytes[cursor..cursor + 20];
        let n = u64::from_le_bytes(h[..8].try_into().unwrap());
        assert_eq!(n, !u64::from_le_bytes(h[8..16].try_into().unwrap()));
        let data = &bytes[cursor + 20..cursor + 20 + n as usize];
        assert_eq!(crc32fast::hash(data), u32::from_le_bytes(h[16..].try_into().unwrap()));
        payloads.push(data.to_vec());
        cursor += 20 + n as usize;
    }
    payloads
}

fn baseline_format(payloads: &[Vec<u8>]) -> Vec<u8> {
    let mut wal = b"NZSTATE1".to_vec();
    for p in payloads {
        let n = p.len() as u64;
        wal.extend_from_slice(&n.to_le_bytes());
        wal.extend_from_slice(&(!n).to_le_bytes());
        wal.extend_from_slice(&crc32fast::hash(p).to_le_bytes());
        wal.extend_from_slice(p);
    }
    wal
}

fn run(root: &Path, name: &str, keys: usize, renewal: bool) {
    let dir = root.join(name);
    let t = Instant::now();
    let db = DurableStore::<Vec<u8>, Vec<u8>>::open(&dir).unwrap();
    let mut expected = vec![];
    for k in 0..keys {
        let v = bytes(k);
        assert!(db.insert(key(k), v.clone()).unwrap().is_none());
        expected.push(v);
    }
    for i in 0..24 {
        let k = i % keys;
        if renewal {
            let expires = t + Duration::from_secs(3600 + i as u64);
            assert!(db.set_expiration(&key(k), Some(expires)).unwrap());
        } else {
            let next = bytes(1 + i);
            let old = db.insert(key(k), next.clone()).unwrap().unwrap();
            assert_eq!(old, expected[k]);
            expected[k] = next;
        }
    }
    drop(db);
    let wal = fs::read(dir.join("state.wal")).unwrap();
    let inputs = parse(&wal);
    assert_eq!(inputs.len(), keys + 24);
    let (out, c) = codec::roundtrip(&inputs, keys);
    let restored = baseline_format(&out);
    assert_eq!(restored, wal);
    let reopendir = root.join(format!("restored-{name}"));
    fs::create_dir(&reopendir).unwrap();
    fs::write(reopendir.join("state.wal"), restored).unwrap();
    let reopened = DurableStore::<Vec<u8>, Vec<u8>>::open(&reopendir).unwrap();
    for (k, v) in expected.iter().enumerate() {
        assert!(reopened.read(&key(k), |observed| observed == Some(v)).unwrap());
    }
    println!("{name}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", keys, c[0], c[1], c[2], 24, c[3], c[4], c[5], wal.len(), inputs.len());
}

fn main() {
    let target = env::args().nth(1).expect("pass a new output directory");
    let root = Path::new(&target);
    fs::create_dir(root).expect("use an unused directory");
    println!("workload\tseed_ops\tseed_raw_B\tseed_model_B\tseed_refs\toperations\tactual_frames_B\tencoded_frames_B\trefs\tactual_file_B\tverified_frames");
    run(root, "renew-1key", 1, true);
    run(root, "renew-4keys-rotate", 4, true);
    run(root, "overwrite-distinct-values-same-key", 1, false);
}
