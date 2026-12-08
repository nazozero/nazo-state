use nazo_state::PersistentStore;
use std::{
    fs::{self, File},
    io::{self, IoSlice, Write},
    path::Path,
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn clock() -> std::os::raw::c_long;
}
fn cpu_ticks() -> i64 {
    unsafe { clock() as i64 }
}
fn check<const S: bool>(dir: &Path, count: usize, bytes: usize) -> io::Result<()> {
    let st = PersistentStore::<S>::open(dir)?;
    for i in 0..count {
        st.read(&(i as u64).to_le_bytes(), |v| {
            let v = v.unwrap();
            assert_eq!(v.len(), bytes);
            assert!(v.iter().all(|&b| b == i as u8));
        })?;
    }
    Ok(())
}
fn main() -> io::Result<()> {
    let a: Vec<_> = std::env::args().skip(1).collect();
    let root = Path::new(&a[0]);
    let mode = a[1].as_str();
    let policy = a[2].as_str();
    let n = a[3].parse::<usize>().unwrap();
    let bytes = a[4].parse::<usize>().unwrap();
    if mode == "fixture" {
        let st = PersistentStore::<false>::open(root)?;
        for i in 0..n {
            st.insert((i as u64).to_le_bytes().to_vec(), vec![i as u8; bytes])?;
        }
        return Ok(());
    }
    if matches!(mode, "api" | "ttl" | "ordinary") {
        if mode == "ordinary" {
            drop(PersistentStore::<false>::open(root)?);
        }
        fn work<const S: bool>(root: &Path, ttl: bool, n: usize, bytes: usize) -> io::Result<()> {
            let store = PersistentStore::<S>::open(root)?;
            let end = Instant::now() + Duration::from_secs(86400);
            let mut samples = Vec::with_capacity(n);
            eprintln!("PANEL_BEGIN");
            let cpu = cpu_ticks();
            let start = Instant::now();
            for i in 0..n {
                let t = Instant::now();
                let k = (i as u64).to_le_bytes().to_vec();
                let v = vec![i as u8; bytes];
                if ttl {
                    store.insert_until(k, v, end)?;
                } else {
                    store.insert(k, v)?;
                }
                samples.push(t.elapsed().as_nanos());
            }
            measure(start, cpu, &mut samples);
            drop(store);
            check::<S>(root, n, bytes)?;
            let reopened = PersistentStore::<S>::open(root)?;
            for i in 0..n {
                let t = reopened.ttl(&(i as u64).to_le_bytes())?.unwrap();
                if ttl {
                    assert!(t.unwrap() > Duration::from_secs(86000));
                } else {
                    assert!(t.is_none());
                }
            }
            Ok(())
        }
        return match policy {
            "sync" => work::<true>(root, mode == "ttl", n, bytes),
            "write" => work::<false>(root, mode == "ttl", n, bytes),
            _ => unreachable!(),
        };
    }
    let data = fs::read(&a[5])?;
    let mut frames = vec![];
    let mut pos = 8;
    while pos < data.len() {
        let len = u64::from_le_bytes(data[pos..pos + 8].try_into().unwrap()) as usize;
        let end = pos + 20 + len;
        frames.push((&data[pos..pos + 20], &data[pos + 20..end]));
        pos = end;
    }
    assert_eq!(frames.len(), n);
    fs::create_dir(root)?;
    let mut file = File::create(root.join("state.wal"))?;
    file.write_all(&data[..8])?;
    file.sync_all()?;
    let mut samples = Vec::with_capacity(n);
    eprintln!("PANEL_BEGIN");
    let cpu = cpu_ticks();
    let t0 = Instant::now();
    for (header, payload) in frames {
        let t = Instant::now();
        match mode {
            "split" => {
                file.write_all(header)?;
                file.write_all(payload)?;
            }
            "vec" => {
                let mut slices = [IoSlice::new(header), IoSlice::new(payload)];
                let mut rest = slices.as_mut_slice();
                while !rest.is_empty() {
                    match file.write_vectored(rest) {
                        Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                        Ok(sent) => IoSlice::advance_slices(&mut rest, sent),
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(e) => return Err(e),
                    }
                }
            }
            _ => panic!("unknown file mode"),
        }
        match policy {
            "sync" => file.sync_data()?,
            "write" => {}
            _ => unreachable!(),
        }
        samples.push(t.elapsed().as_nanos());
    }
    measure(t0, cpu, &mut samples);
    drop(file);
    assert_eq!(fs::read(root.join("state.wal"))?, data);
    check::<false>(root, n, bytes)
}
fn measure(t: Instant, cpu: i64, samples: &mut [u128]) {
    let elapsed = t.elapsed().as_nanos();
    let used = cpu_ticks() - cpu;
    eprintln!("PANEL_END");
    samples.sort_unstable();
    println!(
        "{} {} {} {}",
        elapsed,
        samples[(samples.len() * 99).div_ceil(100) - 1],
        samples.len(),
        used
    );
}
