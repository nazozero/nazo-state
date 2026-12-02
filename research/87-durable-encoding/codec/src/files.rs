// File-footprint experiment. Common append framing; no devices or barriers timed here.
use super::*;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::SystemTime;

type State = BTreeMap<Vec<u8>, (Vec<u8>, Option<SystemTime>)>;
fn apply(state: &mut State, row: Row) {
    for op in row {
        match op {
            Op::Delete { key } => {
                state.remove(&key.0);
            }
            Op::Put {
                key,
                value,
                expires_at,
            } => {
                state.insert(key.0, (value.0, expires_at));
            }
        }
    }
}
fn magic(m: Method) -> &'static [u8; 8] {
    match m {
        Method::Generic | Method::Bulk | Method::BulkReserved => b"NZSTATE1",
        Method::Literal => b"EZLIT001",
        Method::Front => b"EZFRN001",
        Method::Lz4 => b"EZLZ4001",
        Method::Zstd => b"EZZST001",
    }
}
fn expected(c: &Case) -> State {
    let mut state = State::new();
    for row in &c.bulk {
        for op in row {
            match op {
                Op::Delete { key } => {
                    state.remove(&key.0);
                }
                Op::Put {
                    key,
                    value,
                    expires_at,
                } => {
                    state.insert(key.0.clone(), (value.0.clone(), *expires_at));
                }
            }
        }
    }
    state
}
fn row_for(m: Method, f: &Frame, ctx: &mut Context) -> Row {
    let bytes = verify(f).unwrap();
    match m {
        Method::Generic | Method::Bulk | Method::BulkReserved => parse(bytes).unwrap(), // byte-aware wire-compatible reader for both
        Method::Front | Method::Literal => format::expand(bytes).unwrap(),
        Method::Lz4 | Method::Zstd => {
            parse(&ctx.unpack(bytes, m == Method::Zstd).unwrap()).unwrap()
        }
    }
}
fn hwm() -> usize {
    let status = fs::read_to_string("/proc/self/status").unwrap();
    status
        .lines()
        .find(|l| l.starts_with("VmHWM:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}
fn reader(path: &Path, m: Method) -> (State, usize, u64, u128, usize, usize) {
    let mut ctx = Context::new();
    let pre = hwm();
    let cpu0 = cpu();
    let start = Instant::now();
    let mut rd = BufReader::new(File::open(path).unwrap());
    let mut id = [0; 8];
    rd.read_exact(&mut id).unwrap();
    assert_eq!(&id, magic(m));
    let mut state = State::new();
    let mut n = 0;
    while !rd.fill_buf().unwrap().is_empty() {
        let mut header = [0; 20];
        rd.read_exact(&mut header).unwrap();
        let len = u64::from_le_bytes(header[..8].try_into().unwrap());
        assert_eq!(len, !u64::from_le_bytes(header[8..16].try_into().unwrap()));
        assert!(len <= 64 * 1024 * 1024); // lab corpus limit, not an engine limit
        let mut payload = vec![0; len as usize];
        rd.read_exact(&mut payload).unwrap();
        let row = row_for(m, &Frame { header, payload }, &mut ctx);
        apply(&mut state, row);
        n += 1;
    }
    (
        state,
        n,
        cpu() - cpu0,
        start.elapsed().as_nanos(),
        pre,
        hwm(),
    )
}
pub fn read_run(args: &[String]) {
    let m = METHODS
        .into_iter()
        .find(|m| format!("{m:?}") == args[4])
        .unwrap();
    let name = *CASES.iter().find(|&&n| n == args[3]).unwrap();
    let (actual, n, ns, wall, pre, peak) = reader(Path::new(&args[2]), m);
    // Fresh-process recovery measured above. Reconstruct typed expected state only afterwards.
    let data = fs::read(&args[5]).unwrap();
    let c = build(name, &data);
    assert_eq!(n, c.native.len());
    assert_eq!(actual, expected(&c));
    println!("{ns}\t{wall}\t{pre}\t{peak}\t{}", actual.len());
}
pub fn write_run(args: &[String]) {
    let data = fs::read(&args[2]).unwrap();
    let dir = Path::new(&args[3]);
    fs::create_dir(dir).unwrap();
    let mut ctx = Context::new();
    println!(
        "case\tmethod\tframes\tfile_B\tst_blocks_512\tprojection_file_B\trebuild_thread_cpu_ns\trebuild_wall_ns\tpre_read_VmHWM_KiB\tpost_read_VmHWM_KiB\tfinal_live_keys"
    );
    for name in [
        "random4096",
        "repeat4096",
        "random65536",
        "repeat65536",
        "ttl_renew4096",
        "mix_shared_keys",
        "mix_random_keys",
        "hotcold",
    ] {
        let c = build(name, &data);
        // Deterministic last-appearance order, no lexical sort to manufacture prefix runs.
        let mut seq = BTreeMap::new();
        let mut id = 0;
        for row in &c.native {
            for op in row {
                id += 1;
                match op {
                    Op::Put {
                        key,
                        value,
                        expires_at,
                    } => {
                        seq.insert(
                            key.clone(),
                            (
                                id,
                                Op::Put {
                                    key: key.clone(),
                                    value: value.clone(),
                                    expires_at: *expires_at,
                                },
                            ),
                        );
                    }
                    Op::Delete { key } => {
                        seq.remove(key);
                    }
                }
            }
        }
        let mut ordered = seq.into_values().collect::<Vec<_>>();
        ordered.sort_unstable_by_key(|x| x.0);
        let projection = case(name, vec![ordered.into_iter().map(|x| x.1).collect()]);
        for m in METHODS {
            let path = dir.join(format!("{name}-{m:?}"));
            let mut output = File::create_new(&path).unwrap();
            output.write_all(magic(m)).unwrap();
            for i in 0..c.native.len() {
                let f = encode(m, &c, i, &mut ctx);
                output.write_all(&f.header).unwrap();
                output.write_all(&f.payload).unwrap();
            }
            drop(output);
            let meta = fs::metadata(&path).unwrap();
            let base = encode(m, &projection, 0, &mut ctx);
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "read-file",
                    path.to_str().unwrap(),
                    name,
                    &format!("{m:?}"),
                    &args[2],
                ])
                .output()
                .unwrap();
            assert!(
                child.status.success(),
                "{:?}",
                std::str::from_utf8(&child.stderr)
            );
            let receipt = std::str::from_utf8(&child.stdout).unwrap().trim();
            println!(
                "{name}\t{m:?}\t{}\t{}\t{}\t{}\t{receipt}",
                c.native.len(),
                meta.len(),
                meta.blocks(),
                8 + 20 + base.payload.len()
            );
            fs::remove_file(path).unwrap();
        }
    }
    fs::remove_dir(dir).unwrap();
}
