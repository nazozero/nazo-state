//! One executing thread, level-triggered readiness, bounded local work.
use super::*;
use std::os::fd::{FromRawFd, OwnedFd};

fn interest(epoll: &OwnedFd, operation: i32, fd: i32, index: usize, mask: i16) -> io::Result<()> {
    let mut event = libc::epoll_event {
        events: mask as u32,
        u64: index as u64,
    };
    if unsafe { libc::epoll_ctl(epoll.as_raw_fd(), operation, fd, &mut event) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn schedule(
    index: usize,
    mask: i16,
    pending: &mut [i16],
    queued: &mut [bool],
    ready: &mut Vec<usize>,
) {
    pending[index] |= mask;
    if !queued[index] {
        queued[index] = true;
        ready.push(index);
    }
}

pub(super) fn serve(listener: TcpListener, db: impl Engine, limit: usize) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    let fd = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // Successful creation transfers exclusive fd ownership to this scope.
    let epoll = unsafe { OwnedFd::from_raw_fd(fd) };
    interest(
        &epoll,
        libc::EPOLL_CTL_ADD,
        listener.as_raw_fd(),
        limit,
        libc::POLLIN,
    )?;
    let mut peers: Vec<Option<Connection>> = (0..limit).map(|_| None).collect();
    let mut free: Vec<_> = (0..limit).rev().collect();
    let mut ready = Vec::with_capacity(limit);
    let mut running = Vec::with_capacity(limit);
    let mut queued = vec![false; limit];
    let mut pending = vec![0; limit];
    let mut events = vec![libc::epoll_event { events: 0, u64: 0 }; limit + 1];
    let turn = sync_turn();
    let mut next_sweep = Instant::now() + MAINTENANCE;
    let mut maintenance_failed = false;
    println!("{}", listener.local_addr()?);
    io::stdout().flush()?;
    loop {
        let now = Instant::now();
        if now >= next_sweep {
            #[cfg(feature = "study")]
            let sweep_start = Instant::now();
            if !maintenance_failed && let Err(e) = db.sweep() {
                eprintln!("maintenance: {e}");
                maintenance_failed = true;
            }
            #[cfg(feature = "study")]
            observe("sweep", sweep_start);
            // Idle peers are visited on the maintenance tick, never per request.
            for (index, peer) in peers.iter_mut().enumerate() {
                if peer.as_ref().is_some_and(|p| p.pending_timed_out(now)) {
                    *peer = None; // closing the socket removes its epoll interest
                    free.push(index);
                }
            }
            next_sweep = now + MAINTENANCE;
        }
        let timeout = if ready.is_empty() {
            next_sweep
                .saturating_duration_since(Instant::now())
                .as_millis()
                .max(1) as i32
        } else {
            0
        };
        let count = unsafe {
            libc::epoll_wait(
                epoll.as_raw_fd(),
                events.as_mut_ptr(),
                events.len() as i32,
                timeout,
            )
        };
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
            } else {
                schedule(
                    index,
                    event.events as i16,
                    &mut pending,
                    &mut queued,
                    &mut ready,
                );
            }
        }
        std::mem::swap(&mut running, &mut ready);
        for index in running.drain(..) {
            queued[index] = false;
            let mask = std::mem::take(&mut pending[index]);
            let Some(peer) = peers[index].as_mut() else {
                continue;
            };
            let before = peer.interests();
            if !matches!(peer.step(&db, mask, turn), Ok(true)) {
                peers[index] = None;
                free.push(index);
                continue;
            }
            if peer.interests() != before {
                interest(
                    &epoll,
                    libc::EPOLL_CTL_MOD,
                    peer.socket.as_raw_fd(),
                    index,
                    peer.interests(),
                )?;
            }
            if peer.ready_work() {
                schedule(index, 0, &mut pending, &mut queued, &mut ready);
            }
        }
        // All old event tokens and locally queued entries for closed peers have
        // been consumed before a slot is reused. No fd/slot ABA in this loop.
        if accepting {
            for _ in 0..16 {
                match listener.accept() {
                    Ok((socket, _)) => {
                        if let Some(index) = free.pop() {
                            match Connection::new(socket) {
                                Ok(peer) => {
                                    interest(
                                        &epoll,
                                        libc::EPOLL_CTL_ADD,
                                        peer.socket.as_raw_fd(),
                                        index,
                                        peer.interests(),
                                    )?;
                                    peers[index] = Some(peer);
                                }
                                Err(_) => free.push(index),
                            }
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) => return Err(e),
                }
            }
        }
    }
}
