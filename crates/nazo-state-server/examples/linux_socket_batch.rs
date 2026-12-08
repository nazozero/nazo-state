//! Isolate batched TCP RECV/SEND from RESP execution. The client sends one
//! fixed-length message per socket and checks every echoed byte before the
//! next round. A round measures the slowest socket in that batch.
#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    use io_uring::{IoUring, opcode, types::Fd};
    use std::{
        io::{self, Read, Write},
        net::{TcpListener, TcpStream},
        os::fd::AsRawFd,
        thread,
        time::Instant,
    };

    fn cpu_ns() -> u64 {
        let mut time = std::mem::MaybeUninit::uninit();
        // SAFETY: clock_gettime initializes the caller's timespec on success.
        if unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, time.as_mut_ptr()) } < 0 {
            panic!("{}", io::Error::last_os_error());
        }
        let time = unsafe { time.assume_init() };
        time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
    }

    struct Peer {
        socket: TcpStream,
        bytes: Box<[u8]>,
    }

    fn transfer(ring: &mut IoUring, peers: &mut [Peer], offsets: &mut [usize], sending: bool) {
        offsets.fill(0);
        loop {
            let mut pending = 0;
            {
                let mut sq = ring.submission();
                for (index, peer) in peers.iter_mut().enumerate() {
                    if offsets[index] == peer.bytes.len() {
                        continue;
                    }
                    let fd = Fd(peer.socket.as_raw_fd());
                    let rest = &mut peer.bytes[offsets[index]..];
                    let len = rest.len() as u32;
                    let op = if sending {
                        opcode::Send::new(fd, rest.as_ptr(), len)
                            .flags(libc::MSG_NOSIGNAL)
                            .build()
                    } else {
                        opcode::Recv::new(fd, rest.as_mut_ptr(), len)
                            .flags(libc::MSG_WAITALL)
                            .build()
                    };
                    // SAFETY: each SQE references a distinct boxed allocation,
                    // kept live and untouched until all terminal CQEs arrive.
                    // The diagnostic aborts on unrecoverable driver errors.
                    unsafe { sq.push(&op.user_data(index as u64)) }.unwrap();
                    pending += 1;
                }
            }
            if pending == 0 {
                return;
            }
            while pending > 0 {
                match ring.submit_and_wait(1) {
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    result => {
                        result.unwrap();
                    }
                }
                for entry in ring.completion() {
                    let n = entry.result();
                    if n < 0 && matches!(-n, libc::EINTR | libc::EAGAIN) {
                        pending -= 1;
                        continue;
                    }
                    assert!(n > 0, "socket completion {n}");
                    // Touch metadata only. Keep the byte buffers borrowed by
                    // outstanding operations valid until the whole batch ends.
                    offsets[entry.user_data() as usize] += n as usize;
                    pending -= 1;
                }
            }
        }
    }

    let args: Vec<_> = std::env::args().skip(1).collect();
    assert_eq!(args.len(), 4, "usage: direct|uring SOCKETS BYTES ROUNDS");
    let count: usize = args[1].parse().unwrap();
    let bytes: usize = args[2].parse().unwrap();
    let rounds: usize = args[3].parse().unwrap();
    assert!((1..=256).contains(&count) && (1..=65_536).contains(&bytes) && rounds > 0);
    let mut ring = match args[0].as_str() {
        "uring" => Some(IoUring::new(count.next_power_of_two() as u32)?),
        "direct" => None,
        _ => panic!("expected direct or uring"),
    };
    // Fail stop if a diagnostic assertion fires with published buffer pointers.
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        std::process::abort();
    }));
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    let client = thread::spawn(move || -> io::Result<Vec<u128>> {
        let mut sockets = Vec::with_capacity(count);
        for _ in 0..count {
            let s = TcpStream::connect(address)?;
            s.set_nodelay(true)?;
            sockets.push(s);
        }
        let mut payload = vec![0u8; bytes];
        let mut received = vec![0; bytes];
        let mut times = Vec::with_capacity(rounds);
        for i in 0..rounds + 32 {
            let start = Instant::now();
            for (slot, socket) in sockets.iter_mut().enumerate() {
                payload[0] = (i + slot) as u8;
                socket.write_all(&payload)?;
            }
            for (slot, socket) in sockets.iter_mut().enumerate() {
                payload[0] = (i + slot) as u8;
                socket.read_exact(&mut received)?;
                assert_eq!(received, payload);
            }
            if i >= 32 {
                times.push(start.elapsed().as_nanos());
            }
        }
        Ok(times)
    });
    let mut peers = Vec::with_capacity(count);
    for _ in 0..count {
        let (socket, _) = listener.accept()?;
        socket.set_nodelay(true)?;
        peers.push(Peer {
            socket,
            bytes: vec![0; bytes].into_boxed_slice(),
        });
    }
    let mut offsets = vec![0; count];
    let mut start_cpu = 0;
    for i in 0..rounds + 32 {
        if i == 32 {
            start_cpu = cpu_ns();
        }
        if let Some(ring) = &mut ring {
            transfer(ring, &mut peers, &mut offsets, false);
            transfer(ring, &mut peers, &mut offsets, true);
        } else {
            for peer in &mut peers {
                peer.socket.read_exact(&mut peer.bytes)?;
            }
            for peer in &mut peers {
                peer.socket.write_all(&peer.bytes)?;
            }
        }
    }
    let server_cpu = cpu_ns() - start_cpu;
    let mut times = client.join().unwrap()?;
    times.sort_unstable();
    let commands = (count * rounds) as f64;
    let wall_ns = times.iter().sum::<u128>() as f64;
    println!(
        "backend,sockets,bytes,rounds,messages_per_s,server_thread_cpu_ns_per_message,batch_p99_us"
    );
    println!(
        "{},{count},{bytes},{rounds},{:.0},{:.1},{:.1}",
        args[0],
        commands * 1e9 / wall_ns,
        server_cpu as f64 / commands,
        times[(rounds * 99).div_ceil(100) - 1] as f64 / 1000.
    );
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This experiment requires native Linux sockets.");
}
