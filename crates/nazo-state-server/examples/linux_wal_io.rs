//! Compare the file operations for the same single-writer acknowledgement.
//! Prepare real frames with the production encoder outside the timed region,
//! then check every byte and reopen the result with the production reader.
#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    use io_uring::{IoUring, opcode, squeue, types};
    use nazo_state::PersistentStore;
    use std::{
        fs::{self, OpenOptions},
        io::{self, Seek, SeekFrom, Write},
        os::fd::AsRawFd,
        path::Path,
        time::Instant,
    };

    fn complete(ring: &mut IoUring, entry: squeue::Entry) -> io::Result<usize> {
        // SAFETY: called with a pointer-free fsync or a write borrowing
        // immutable fixture bytes. The caller retains those bytes and the file
        // until the terminal CQE; a fatal enter failure terminates the process.
        unsafe { ring.submission().push(&entry) }.unwrap();
        loop {
            match ring.submit_and_wait(1) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    eprintln!("io_uring_enter: {e}");
                    std::process::abort();
                }
                Ok(_) => {}
            }
            if let Some(cqe) = ring.completion().next() {
                let n = cqe.result();
                return if n < 0 {
                    Err(io::Error::from_raw_os_error(-n))
                } else {
                    Ok(n as usize)
                };
            }
        }
    }

    let args: Vec<_> = std::env::args().skip(1).collect();
    assert_eq!(
        args.len(),
        5,
        "direct|uring write|sync NEW_DIRECTORY VALUE_BYTES FRAMES"
    );
    let mut ring = match args[0].as_str() {
        "direct" => None,
        "uring" => Some(IoUring::new(2)?),
        _ => panic!("expected direct or uring"),
    };
    let sync = match args[1].as_str() {
        "sync" => true,
        "write" => false,
        _ => panic!("expected write or sync"),
    };
    let dir = Path::new(&args[2]);
    let bytes: usize = args[3].parse().unwrap();
    let frames: usize = args[4].parse().unwrap();
    assert!((1..=65536).contains(&bytes) && (1..=65536).contains(&frames));
    fs::create_dir(dir)?;
    let fixture = dir.join("fixture");
    let subject = dir.join("subject");
    let fixture_wal = fixture.join("state.wal");
    let wal = subject.join("state.wal");
    let store = PersistentStore::<false>::open(&fixture)?;
    let mut boundaries = vec![fixture_wal.metadata()?.len() as usize];
    for i in 0..frames {
        store.insert((i as u64).to_le_bytes().to_vec(), vec![i as u8; bytes])?;
        boundaries.push(fixture_wal.metadata()?.len() as usize);
    }
    drop(store);
    let source = fs::read(fixture_wal)?;
    drop(PersistentStore::<false>::open(&subject)?);
    let mut file = OpenOptions::new().write(true).open(&wal)?;
    assert_eq!(file.seek(SeekFrom::End(0))?, boundaries[0] as u64);
    let fd = types::Fd(file.as_raw_fd());
    let mut nanos = Vec::with_capacity(frames);
    let start = Instant::now();
    for pair in boundaries.windows(2) {
        let now = Instant::now();
        let mut frame = &source[pair[0]..pair[1]];
        assert!(!frame.is_empty());
        if let Some(ring) = &mut ring {
            while !frame.is_empty() {
                let entry = opcode::Write::new(fd, frame.as_ptr(), frame.len() as u32)
                    .offset(u64::MAX) // shared current file position, like write(2)
                    .build();
                match complete(ring, entry) {
                    Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                    Ok(written) => frame = &frame[written..],
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                }
            }
            if sync {
                loop {
                    let op = opcode::Fsync::new(fd)
                        .flags(types::FsyncFlags::DATASYNC)
                        .build();
                    match complete(ring, op) {
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        status => {
                            assert_eq!(status?, 0);
                            break;
                        }
                    }
                }
            }
        } else {
            file.write_all(frame)?;
            if sync {
                file.sync_data()?;
            }
        }
        nanos.push(now.elapsed().as_nanos());
    }
    let wall = start.elapsed().as_secs_f64();
    drop(file);
    assert_eq!(fs::read(&wal)?, source);
    let recovered = PersistentStore::<false>::open(subject)?;
    for i in 0..frames {
        recovered.read(&(i as u64).to_le_bytes(), |v| {
            let value = v.unwrap();
            assert_eq!(value.len(), bytes);
            assert!(value.iter().all(|b| *b == i as u8));
        })?;
    }
    nanos.sort_unstable();
    println!("backend,mode,value_bytes,frames,wal_bytes,frames_per_s,p99_us");
    println!(
        "{},{},{bytes},{frames},{},{:.0},{:.1}",
        args[0],
        args[1],
        source.len(),
        frames as f64 / wall,
        nanos[(frames * 99).div_ceil(100) - 1] as f64 / 1000.
    );
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This experiment requires a native Linux filesystem.");
}
