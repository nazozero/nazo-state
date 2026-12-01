//! One serial durable lane; bounded connections own all pending input/output.
//! The reactor only enters nonblocking single-key reads and storage-free verbs.
use super::*;
use std::collections::VecDeque;
use std::os::fd::{FromRawFd, OwnedFd};
use std::sync::{Arc, mpsc};

enum Work {
    Command(usize, Connection),
    Sweep,
}
enum Done {
    Command(usize, Connection, bool),
    Sweep(bool),
}

fn interest(epoll: &OwnedFd, op: i32, fd: i32, index: usize, mask: u32) -> io::Result<()> {
    let mut event = libc::epoll_event {
        events: mask,
        u64: index as u64,
    };
    if unsafe { libc::epoll_ctl(epoll.as_raw_fd(), op, fd, &mut event) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn enqueue(index: usize, ready: &mut VecDeque<usize>, queued: &mut [bool]) {
    if !queued[index] {
        queued[index] = true;
        ready.push_back(index);
    }
}

// No optimistic lock probes followed by blocking reads: callback, TTL and
// journal health all run inside the successful try_read guard.
fn inline(
    db: &Sync,
    args: resp::Args<'_>,
    out: &mut Vec<u8>,
    lock_busy: &mut bool,
) -> Option<io::Result<bool>> {
    let verb = args.at(0);
    let is = |s: &[u8]| verb.eq_ignore_ascii_case(s);
    if args.len() == 2 && (is(b"GET") || is(b"STRLEN") || is(b"EXISTS")) {
        return match db.prepare_read(args.at(1)).try_read(|value| {
            if is(b"GET") {
                resp::bulk(out, value.map(Vec::as_slice));
            } else if is(b"STRLEN") {
                resp::int(out, value.map_or(0, |v| v.len() as i64));
            } else {
                resp::int(out, i64::from(value.is_some()));
            }
            false
        }) {
            Ok(Some(result)) => Some(Ok(result)),
            Ok(None) => {
                *lock_busy = true;
                #[cfg(feature = "study")]
                if std::env::var_os("NAZO81_TRACE_BUSY").is_some() {
                    let mut now = libc::timespec {
                        tv_sec: 0,
                        tv_nsec: 0,
                    };
                    unsafe {
                        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now);
                    }
                    eprintln!(
                        "try_read_busy,{},{}",
                        now.tv_sec as u64 * 1_000_000_000 + now.tv_nsec as u64,
                        String::from_utf8_lossy(args.at(1))
                    );
                }
                None
            }
            Err(e) => Some(Err(e)),
        };
    }
    if [
        b"PING".as_slice(),
        b"ECHO",
        b"CLIENT",
        b"SELECT",
        b"QUIT",
        b"MULTI",
        b"WATCH",
    ]
    .iter()
    .any(|v| is(v))
    {
        return Some(execute(db, args, out));
    }
    // Includes unknown verbs, errors, TTL inspections and multi-key EXISTS.
    // The original interpreter remains the authority; no fallback can block
    // the reactor. These commands need no extra request/response allocation.
    None
}

pub(super) fn serve(listener: TcpListener, db: Sync, limit: usize) -> io::Result<()> {
    let oneshot = false;
    #[cfg(feature = "study")]
    let oneshot = oneshot || std::env::var("NAZO81_ONESHOT").as_deref() == Ok("1");
    let shot_flag = if oneshot {
        libc::EPOLLONESHOT as u32
    } else {
        0
    };
    listener.set_nonblocking(true)?;
    let fd = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let epoll = unsafe { OwnedFd::from_raw_fd(fd) };
    let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let wake = Arc::new(unsafe { OwnedFd::from_raw_fd(fd) });
    interest(
        &epoll,
        libc::EPOLL_CTL_ADD,
        listener.as_raw_fd(),
        limit,
        libc::EPOLLIN as u32,
    )?;
    interest(
        &epoll,
        libc::EPOLL_CTL_ADD,
        wake.as_raw_fd(),
        limit + 1,
        libc::EPOLLIN as u32,
    )?;
    let db = Arc::new(db);
    let (work_tx, work_rx) = mpsc::sync_channel::<Work>(1);
    let (done_tx, done_rx) = mpsc::sync_channel::<Done>(1);
    let worker_db = Arc::clone(&db);
    let worker_wake = Arc::clone(&wake);
    // Study-only hypothesis: notify only if the reactor might block.
    // SeqCst + recheck after arming closes send-before-arm / arm-before-send.
    #[cfg(feature = "study")]
    let quiet = std::env::var("NAZO82_QUIET").as_deref() == Ok("1");
    #[cfg(feature = "study")]
    let sleeping = Arc::new(std::sync::atomic::AtomicBool::new(false));
    #[cfg(feature = "study")]
    let worker_sleeping = Arc::clone(&sleeping);
    std::thread::Builder::new()
        .name("durable-serial".into())
        .spawn(move || {
            while let Ok(work) = work_rx.recv() {
                let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match work {
                    Work::Command(index, mut peer) => {
                        // Already parsed, one command only. No socket receive or
                        // following-command execution while this slot is admitted.
                        let alive =
                            matches!(peer.step(&*worker_db, 0, Some(Duration::ZERO)), Ok(true));
                        Done::Command(index, peer, alive)
                    }
                    Work::Sweep => Done::Sweep(worker_db.sweep(8).is_err()),
                }))
                .unwrap_or_else(|_| std::process::abort());
                if done_tx.send(done).is_err() {
                    return;
                }
                #[cfg(feature = "study")]
                if quiet && !worker_sleeping.load(std::sync::atomic::Ordering::SeqCst) {
                    continue;
                }
                let value = 1u64;
                loop {
                    let n = unsafe {
                        libc::write(worker_wake.as_raw_fd(), (&value as *const u64).cast(), 8)
                    };
                    if n == 8 {
                        break;
                    }
                    match io::Error::last_os_error().kind() {
                        io::ErrorKind::Interrupted => continue,
                        io::ErrorKind::WouldBlock => break,
                        _ => std::process::abort(),
                    }
                }
            }
        })?;

    let mut busy = false;
    let mut peers: Vec<Option<Connection>> = (0..limit).map(|_| None).collect();
    let mut free: Vec<_> = (0..limit).rev().collect();
    let mut ready = VecDeque::with_capacity(limit);
    let mut queued = vec![false; limit];
    let mut masks = vec![0i16; limit];
    let mut waiting = VecDeque::with_capacity(limit);
    let mut parked = vec![false; limit];
    let mut registered = vec![false; limit];
    let mut events = vec![libc::epoll_event { events: 0, u64: 0 }; limit + 2];
    let mut next_sweep = Instant::now() + MAINTENANCE;
    let mut sweep_due = false;
    let mut maintenance_failed = false;
    let mut accept_resume = None;
    println!("{}", listener.local_addr()?);
    io::stdout().flush()?;
    loop {
        let now = Instant::now();
        if accept_resume.is_some_and(|at| now >= at) {
            match interest(
                &epoll,
                libc::EPOLL_CTL_ADD,
                listener.as_raw_fd(),
                limit,
                libc::EPOLLIN as u32,
            ) {
                Ok(()) => accept_resume = None,
                Err(e) if reactor::resource_pressure(&e) => accept_resume = Some(now + MAINTENANCE),
                Err(e) => return Err(e),
            }
        }
        if now >= next_sweep {
            sweep_due = !maintenance_failed;
            for (index, slot) in peers.iter_mut().enumerate() {
                if slot.as_ref().is_some_and(|p| p.pending_timed_out(now)) {
                    *slot = None;
                    free.push(index);
                }
            }
            next_sweep = now + MAINTENANCE;
        }
        if sweep_due && !busy {
            work_tx
                .send(Work::Sweep)
                .map_err(|_| io::Error::other("durable lane stopped"))?;
            busy = true;
            sweep_due = false;
        }
        let timeout = if ready.is_empty() {
            accept_resume
                .map_or(next_sweep, |at| at.min(next_sweep))
                .saturating_duration_since(Instant::now())
                .as_millis()
                .max(1) as i32
        } else {
            0
        };
        #[cfg(feature = "study")]
        let mut completion = Err(mpsc::TryRecvError::Empty);
        #[cfg(feature = "study")]
        let timeout = if quiet && timeout != 0 {
            sleeping.store(true, std::sync::atomic::Ordering::SeqCst);
            completion = done_rx.try_recv();
            if completion.is_ok() { 0 } else { timeout }
        } else {
            timeout
        };
        #[cfg(feature = "study")]
        let completed = completion.is_ok();
        #[cfg(not(feature = "study"))]
        let completed = false;
        // Once try_recv owns a Done, never discard it on an interrupted poll.
        let count = if completed {
            0
        } else {
            unsafe {
                libc::epoll_wait(
                    epoll.as_raw_fd(),
                    events.as_mut_ptr(),
                    events.len() as i32,
                    timeout,
                )
            }
        };
        #[cfg(feature = "study")]
        sleeping.store(false, std::sync::atomic::Ordering::SeqCst);
        if count < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        let mut accepting = false;
        for event in &events[..count as usize] {
            let index = event.u64 as usize;
            if index == limit {
                accepting = true;
            } else if index == limit + 1 {
                let mut value = 0u64;
                unsafe {
                    libc::read(wake.as_raw_fd(), (&mut value as *mut u64).cast(), 8);
                }
            } else {
                masks[index] |= event.events as i16;
                enqueue(index, &mut ready, &mut queued);
            }
        }
        #[cfg(feature = "study")]
        let completion = if matches!(completion, Err(mpsc::TryRecvError::Empty)) {
            done_rx.try_recv()
        } else {
            completion
        };
        #[cfg(not(feature = "study"))]
        let completion = done_rx.try_recv();
        match completion {
            Ok(done) => {
                busy = false;
                // Older waiting connections precede the completed pipeline.
                for index in waiting.drain(..) {
                    parked[index] = false;
                    enqueue(index, &mut ready, &mut queued);
                }
                match done {
                    Done::Command(index, peer, alive) => {
                        if alive {
                            peers[index] = Some(peer);
                            enqueue(index, &mut ready, &mut queued);
                        } else {
                            free.push(index);
                        }
                    }
                    Done::Sweep(failed) => maintenance_failed |= failed,
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err(io::Error::other("durable lane stopped"));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        // Coalesced maintenance precedes the next mutation; reads still run.
        if sweep_due && !busy {
            work_tx
                .send(Work::Sweep)
                .map_err(|_| io::Error::other("durable lane stopped"))?;
            busy = true;
            sweep_due = false;
        }
        for _ in 0..ready.len() {
            let index = ready.pop_front().unwrap();
            queued[index] = false;
            let mask = std::mem::take(&mut masks[index]);
            let Some(peer) = peers[index].as_mut() else {
                continue;
            };
            if parked[index] {
                continue;
            }
            let before = peer.interests();
            let mut deferred = false;
            let mut lock_busy = false;
            let result = peer.step_with(mask, None, |args, out| {
                let result = inline(&db, args, out, &mut lock_busy);
                deferred |= result.is_none();
                result
            });
            if !matches!(result, Ok(true)) {
                peers[index] = None;
                free.push(index);
                continue;
            }
            // Pending output always wins over further command admission.
            if deferred && peer.tx.is_empty() {
                if !oneshot && registered[index] {
                    interest(
                        &epoll,
                        libc::EPOLL_CTL_DEL,
                        peer.socket.as_raw_fd(),
                        index,
                        0,
                    )?;
                    registered[index] = false;
                }
                if !lock_busy && !busy {
                    let peer = peers[index].take().unwrap();
                    work_tx
                        .send(Work::Command(index, peer))
                        .map_err(|_| io::Error::other("durable lane stopped"))?;
                    busy = true;
                } else {
                    parked[index] = true;
                    waiting.push_back(index);
                }
                // Parked/in-flight sockets cannot generate HUP/input spin.
                continue;
            }
            if peer.ready_work() {
                enqueue(index, &mut ready, &mut queued);
            }
            if ((!registered[index] || oneshot) && !peer.ready_work())
                || (registered[index] && !oneshot && before != peer.interests())
            {
                if let Err(e) = interest(
                    &epoll,
                    if registered[index] {
                        libc::EPOLL_CTL_MOD
                    } else {
                        libc::EPOLL_CTL_ADD
                    },
                    peer.socket.as_raw_fd(),
                    index,
                    peer.interests() as u32 | shot_flag,
                ) {
                    if !reactor::resource_pressure(&e) {
                        return Err(e);
                    }
                    peers[index] = None;
                    free.push(index);
                } else {
                    registered[index] = true;
                }
            }
        }
        // Consume stale ready/wait tokens before reusing a closed slot. The
        // active lane owns its Connection and its index is never on free.
        if accepting && accept_resume.is_none() {
            for _ in 0..16 {
                match listener.accept() {
                    Ok((socket, _)) => {
                        if let Some(index) = free.pop() {
                            ready.retain(|&i| i != index);
                            waiting.retain(|&i| i != index);
                            queued[index] = false;
                            parked[index] = false;
                            masks[index] = 0;
                            registered[index] = false;
                            match Connection::new(socket) {
                                Ok(peer) => {
                                    if let Err(e) = interest(
                                        &epoll,
                                        libc::EPOLL_CTL_ADD,
                                        peer.socket.as_raw_fd(),
                                        index,
                                        peer.interests() as u32 | shot_flag,
                                    ) {
                                        free.push(index);
                                        if !reactor::resource_pressure(&e) {
                                            return Err(e);
                                        }
                                        interest(
                                            &epoll,
                                            libc::EPOLL_CTL_DEL,
                                            listener.as_raw_fd(),
                                            limit,
                                            0,
                                        )?;
                                        accept_resume = Some(Instant::now() + MAINTENANCE);
                                        break;
                                    }
                                    peers[index] = Some(peer);
                                    registered[index] = true;
                                }
                                Err(_) => free.push(index),
                            }
                        }
                    }
                    Err(e) if reactor::accept_retry(&e) => continue,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) if reactor::resource_pressure(&e) => {
                        interest(&epoll, libc::EPOLL_CTL_DEL, listener.as_raw_fd(), limit, 0)?;
                        accept_resume = Some(Instant::now() + MAINTENANCE);
                        break;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
    }
}
