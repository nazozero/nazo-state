use super::*;
use std::hint::black_box;
use std::os::fd::{FromRawFd, OwnedFd};
use std::sync::{Arc, Barrier, mpsc};

fn stamp() -> (u64, u64, u64) {
    let mut ts: libc::timespec = unsafe { std::mem::zeroed() };
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe {
        assert_eq!(
            libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut ts),
            0
        );
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, &mut ru), 0);
    }
    (
        ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64,
        ru.ru_nvcsw as u64,
        ru.ru_nivcsw as u64,
    )
}
fn measure<T: Send + 'static>(payload: T, n: usize, mode: &str) {
    let (tx, rx) = mpsc::sync_channel(1);
    let (done, back) = mpsc::sync_channel(1);
    let gate = Arc::new(Barrier::new(2));
    let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC) };
    assert!(fd >= 0);
    let wake = Arc::new(unsafe { OwnedFd::from_raw_fd(fd) });
    let ep = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
    assert!(ep >= 0);
    let ep = unsafe { OwnedFd::from_raw_fd(ep) };
    let mut event = libc::epoll_event {
        events: libc::EPOLLIN as u32,
        u64: 0,
    };
    assert_eq!(
        unsafe {
            libc::epoll_ctl(
                ep.as_raw_fd(),
                libc::EPOLL_CTL_ADD,
                wake.as_raw_fd(),
                &mut event,
            )
        },
        0
    );
    let cross = mode == "thread" || mode == "event";
    let event_mode = mode == "event";
    let worker = if cross {
        let g = gate.clone();
        let w = wake.clone();
        Some(std::thread::spawn(move || {
            g.wait();
            for _ in 0..n {
                let item = black_box(rx.recv().unwrap());
                done.send(item).unwrap();
                if event_mode {
                    let one = 1u64;
                    assert_eq!(
                        unsafe { libc::write(w.as_raw_fd(), (&one as *const u64).cast(), 8) },
                        8
                    );
                }
            }
        }))
    } else {
        None
    };
    let mut payload = Some(payload);
    let before = stamp();
    let start = Instant::now();
    if cross {
        gate.wait();
        for _ in 0..n {
            tx.send(payload.take().unwrap()).unwrap();
            if event_mode {
                assert_eq!(
                    unsafe { libc::epoll_wait(ep.as_raw_fd(), &mut event, 1, -1) },
                    1
                );
                let mut count = 0u64;
                assert_eq!(
                    unsafe { libc::read(wake.as_raw_fd(), (&mut count as *mut u64).cast(), 8) },
                    8
                );
            }
            payload = Some(black_box(back.recv().unwrap()));
        }
    } else if mode == "channel" {
        // Same thread, same bounded channel, no thread handoff or kernel wake.
        let (local, receive) = mpsc::sync_channel(1);
        for _ in 0..n {
            local.send(payload.take().unwrap()).unwrap();
            payload = Some(black_box(receive.recv().unwrap()));
            local.send(payload.take().unwrap()).unwrap();
            payload = Some(black_box(receive.recv().unwrap()));
        }
    } else {
        assert_eq!(mode, "move");
        for _ in 0..n {
            let item = black_box(payload.take().unwrap());
            payload = Some(black_box(item));
        }
    }
    let wall = start.elapsed().as_nanos();
    let after = stamp();
    if let Some(worker) = worker {
        worker.join().unwrap();
    }
    black_box(payload);
    println!(
        "{{\"mode\":\"{mode}\",\"payload_bytes\":{},\"roundtrips\":{n},\"cpu_ns\":{},\"wall_ns\":{wall},\"voluntary\":{},\"involuntary\":{}}}",
        std::mem::size_of::<T>(),
        after.0 - before.0,
        after.1 - before.1,
        after.2 - before.2
    );
}
pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = std::env::args().collect();
    assert_eq!(a.len(), 5);
    let n: usize = a[4].parse()?;
    assert!(n > 0);
    if a[3] == "token" {
        measure(black_box(7usize), n, &a[2]);
    } else {
        assert_eq!(a[3], "connection");
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let socket = TcpStream::connect(listener.local_addr()?)?;
        let (_remote, _) = listener.accept()?;
        let mut c = Connection::new(socket)?;
        c.rx = vec![1; RECEIVE];
        c.tx = Vec::with_capacity(REPLY_BATCH);
        measure(c, n, &a[2]);
    }
    Ok(())
}
