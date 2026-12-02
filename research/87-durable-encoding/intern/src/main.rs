use std::path::Path;
use std::time::Instant;
use std::{
    borrow::Cow,
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    hint::black_box,
};
const N: usize = 64;
const WIDTH: usize = 4096;
const STRIDE: usize = 4101;
const OLD_SIZE: usize = 29 + N * STRIDE;
const OLD: &[u8; 8] = b"NZSTATE1";
const NEW: &[u8; 8] = b"EIN00001";
const NONE: u8 = 255;
type Checked<T> = Result<T, &'static str>;
#[derive(Clone, Copy, Debug)]
enum Mode {
    Full,
    Sample,
    Collision,
}
#[derive(Default, Debug)]
struct Stats {
    hash_bytes: usize,
    comparisons: usize,
    matches: usize,
    table_probes: usize,
}
struct Index {
    heads: [u8; 128],
    next: [u8; N],
    hash: [u64; N],
    refs: [u8; N],
}
fn value(raw: &[u8], idx: usize) -> &[u8] {
    let p = 29 + idx * STRIDE + 4;
    &raw[p..p + WIDTH]
}
fn old_frame(raw: &[u8]) -> Checked<()> {
    let body = header(raw, OLD)?;
    if raw.len() != OLD_SIZE || body[0] != 64 {
        return Err("unsupported snapshot size");
    }
    let mut mask = 0u64;
    for rec in body[1..].chunks_exact(STRIDE) {
        if rec[0] != 0 || rec[1] >= 64 || rec[2..4] != [128, 32] || rec[4100] != 0 {
            return Err("unsupported put");
        }
        let b = 1u64 << rec[1];
        if mask & b != 0 {
            return Err("duplicate key");
        }
        mask |= b;
    }
    Ok(())
}
fn header<'a>(raw: &'a [u8], magic: &[u8; 8]) -> Checked<&'a [u8]> {
    if raw.len() < 28 || &raw[..8] != magic {
        return Err("magic/length");
    }
    let len = u64::from_le_bytes(raw[8..16].try_into().unwrap());
    let inv = u64::from_le_bytes(raw[16..24].try_into().unwrap());
    if len != !inv
        || len != raw.len() as u64 - 28
        || crc32fast::hash(&raw[28..]) != u32::from_le_bytes(raw[24..28].try_into().unwrap())
    {
        return Err("header/CRC");
    }
    Ok(&raw[28..])
}
fn seal(out: &mut [u8], magic: &[u8; 8]) {
    let n = out.len() as u64 - 28;
    let crc = crc32fast::hash(&out[28..]);
    out[..8].copy_from_slice(magic);
    out[8..16].copy_from_slice(&n.to_le_bytes());
    out[16..24].copy_from_slice(&(!n).to_le_bytes());
    out[24..28].copy_from_slice(&crc.to_le_bytes());
}
fn encode(raw: &[u8], mode: Mode) -> Checked<(Cow<'_, [u8]>, Stats)> {
    old_frame(raw)?;
    let mut ix = Index {
        heads: [NONE; 128],
        next: [NONE; N],
        hash: [0; N],
        refs: [NONE; N],
    };
    let mut stats = Stats::default();
    let seed = RandomState::new();
    let mut mask = 0u64;
    for i in 0..N {
        let bytes = value(raw, i);
        let h = match mode {
            Mode::Collision => 0,
            Mode::Full => {
                stats.hash_bytes += WIDTH;
                let mut s = seed.build_hasher();
                s.write(bytes);
                s.finish()
            }
            Mode::Sample => {
                stats.hash_bytes += 24;
                let mut s = seed.build_hasher();
                for start in [0, WIDTH / 2 - 4, WIDTH - 8] {
                    s.write(&bytes[start..start + 8]);
                }
                s.finish()
            }
        };
        let slot = h as usize & 127;
        let mut candidate = ix.heads[slot];
        while candidate != NONE {
            stats.table_probes += 1;
            let j = candidate as usize;
            if ix.hash[j] == h {
                stats.comparisons += 1;
                if value(raw, j) == bytes {
                    ix.refs[i] = candidate;
                    mask |= 1 << i;
                    stats.matches += 1;
                    break;
                }
            }
            candidate = ix.next[j];
        }
        if ix.refs[i] == NONE {
            ix.hash[i] = h;
            ix.next[i] = ix.heads[slot];
            ix.heads[slot] = i as u8;
        }
    }
    if mask == 0 {
        return Ok((Cow::Borrowed(raw), stats));
    }
    let mut out = Vec::with_capacity(28 + 12 + N + (N - stats.matches) * WIDTH + stats.matches);
    out.resize(28, 0);
    out.extend_from_slice(&raw[24..28]);
    out.extend_from_slice(&mask.to_le_bytes());
    for i in 0..N {
        out.push(raw[29 + i * STRIDE + 1]);
        if ix.refs[i] == NONE {
            out.extend_from_slice(value(raw, i));
        } else {
            out.push(ix.refs[i]);
        }
    }
    seal(&mut out, NEW);
    Ok((Cow::Owned(out), stats))
}
fn decode(archive: &[u8]) -> Checked<Cow<'_, [u8]>> {
    if archive.starts_with(OLD) {
        old_frame(archive)?;
        return Ok(Cow::Borrowed(archive));
    }
    let body = header(archive, NEW)?;
    if body.len() < 12 {
        return Err("short map");
    }
    let expected = &body[..4];
    let mask = u64::from_le_bytes(body[4..12].try_into().unwrap());
    let refs = mask.count_ones() as usize;
    if mask & 1 != 0 || refs == 0 || body.len() != 12 + N + (N - refs) * WIDTH + refs {
        return Err("bad literal/ref census");
    }
    let mut out = Vec::with_capacity(OLD_SIZE);
    out.resize(28, 0);
    out.push(64);
    let mut cursor = 12;
    let mut seen = 0u64;
    for i in 0..N {
        let key = *body.get(cursor).ok_or("missing key")?;
        cursor += 1;
        if key >= 64 || seen & (1 << key) != 0 {
            return Err("bad key");
        }
        seen |= 1 << key;
        out.extend_from_slice(&[0, key, 128, 32]);
        if mask & (1 << i) == 0 {
            let bytes = body.get(cursor..cursor + WIDTH).ok_or("short literal")?;
            cursor += WIDTH;
            out.extend_from_slice(bytes);
        } else {
            let j = *body.get(cursor).ok_or("missing ref")? as usize;
            cursor += 1;
            if j >= i || mask & (1 << j) != 0 {
                return Err("nonliteral or forward ref");
            }
            let p = 29 + j * STRIDE + 4;
            out.extend_from_within(p..p + WIDTH);
        }
        out.push(0);
    }
    if cursor != body.len() {
        return Err("trailing bytes");
    }
    seal(&mut out, OLD);
    if &out[24..28] != expected {
        return Err("reconstructed original CRC");
    }
    Ok(Cow::Owned(out))
}
#[repr(C)]
struct Time {
    s: i64,
    ns: i64,
}
unsafe extern "C" {
    fn clock_gettime(clk: i32, t: *mut Time) -> i32;
}
fn cpu() -> u64 {
    let mut t = Time { s: 0, ns: 0 };
    assert_eq!(unsafe { clock_gettime(3, &mut t) }, 0);
    t.s as u64 * 1_000_000_000 + t.ns as u64
}
fn run<F: FnMut()>(mut action: F) -> (u64, u128) {
    let w = Instant::now();
    let t = cpu();
    for _ in 0..100 {
        action();
    }
    ((cpu() - t) / 100, w.elapsed().as_nanos() / 100)
}
fn rechecksummed_negatives(archive: &[u8]) {
    if archive.starts_with(OLD) {
        return;
    }
    let mut a = archive.to_vec();
    a[28] ^= 1;
    seal(&mut a, NEW);
    assert!(decode(&a).is_err());
    let mut a = archive.to_vec();
    a[36] ^= 1;
    assert!(decode(&a).is_err());
    for n in [0, 7, 27, 39, archive.len() - 1] {
        assert!(decode(&archive[..n]).is_err());
    }
    let mask = u64::from_le_bytes(archive[32..40].try_into().unwrap());
    let mut p = 40;
    let mut first = None;
    for i in 0..N {
        p += 1;
        if mask & (1 << i) != 0 {
            let mut fwd = archive.to_vec();
            fwd[p] = i as u8;
            seal(&mut fwd, NEW);
            assert!(decode(&fwd).is_err());
            if let Some(previous) = first {
                let mut chain = archive.to_vec();
                chain[p] = previous;
                seal(&mut chain, NEW);
                assert!(decode(&chain).is_err());
                break;
            }
            first = Some(i as u8);
            p += 1;
        } else {
            p += WIDTH;
        }
    }
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let raw = std::fs::read(&args[1]).unwrap();
    let root = Path::new(&args[2]);
    for mode in [Mode::Full, Mode::Sample, Mode::Collision] {
        let (a, st) = encode(&raw, mode).unwrap();
        assert_eq!(decode(&a).unwrap().as_ref(), raw);
        rechecksummed_negatives(&a);
        let (enc, ew) = run(|| {
            black_box(encode(black_box(&raw), mode).unwrap());
        });
        let (dec, dw) = run(|| {
            black_box(decode(black_box(&a)).unwrap());
        });
        if matches!(mode, Mode::Sample) {
            std::fs::create_dir_all(root).unwrap();
            std::fs::write(root.join("state.wal"), decode(&a).unwrap()).unwrap();
        }
        println!(
            "{mode:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            raw.len(),
            a.len(),
            st.matches,
            st.hash_bytes,
            st.comparisons,
            st.table_probes,
            enc,
            dec,
            ew,
            dw,
            std::mem::size_of::<Index>()
        );
    }
}
