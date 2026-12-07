//! Per-owner event loop, level-triggered readiness, bounded local work.
use super::*;
use std::os::fd::{FromRawFd, OwnedFd};

/// Linux may return a pending connection's network error from accept.
pub(super) fn accept_retry(e: &io::Error) -> bool {
    matches!(
        e.raw_os_error(),
        Some(
            libc::EINTR
                | libc::ECONNABORTED
                | libc::ECONNRESET
                | libc::ETIMEDOUT
                | libc::EPERM
                | libc::ESOCKTNOSUPPORT
                | libc::EPROTONOSUPPORT
                | libc::ENETDOWN
                | libc::EPROTO
                | libc::ENOPROTOOPT
                | libc::EHOSTDOWN
                | libc::ENONET
                | libc::EHOSTUNREACH
                | libc::EOPNOTSUPP
                | libc::ENETUNREACH
        )
    )
}

pub(super) fn resource_pressure(e: &io::Error) -> bool {
    matches!(
        e.raw_os_error(),
        Some(
            libc::EMFILE | libc::ENFILE | libc::ENOBUFS | libc::ENOMEM | libc::ENOSPC | libc::ENOSR
        )
    )
}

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
    let address = listener.local_addr()?;
    run(
        admission::Source::Listener(listener),
        &db,
        limit,
        true,
        || {
            println!("{address}");
            io::stdout().flush()
        },
    )
}

pub(super) fn run<E: Engine>(
    mut source: admission::Source,
    db: &E,
    limit: usize,
    sweep: bool,
    ready_to_accept: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let fd = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // Successful creation transfers exclusive fd ownership to this scope.
    let epoll = unsafe { OwnedFd::from_raw_fd(fd) };
    interest(
        &epoll,
        libc::EPOLL_CTL_ADD,
        source.fd(),
        limit,
        libc::POLLIN,
    )?;
    let mut peers: Vec<Option<(Connection, Option<admission::Permit>, Instant)>> =
        (0..limit).map(|_| None).collect();
    let mut free: Vec<_> = (0..limit).rev().collect();
    let mut ready = Vec::with_capacity(limit);
    let mut running = Vec::with_capacity(limit);
    let mut queued = vec![false; limit];
    let mut pending = vec![0; limit];
    let mut events = vec![libc::epoll_event { events: 0, u64: 0 }; limit + 1];
    let mut reclaim_slot = 0;
    let mut next_sweep = Instant::now() + MAINTENANCE;
    let mut maintenance_failed = false;
    let mut accept_resume: Option<Instant> = None;
    // A lone Memory reactor can receive the next request before parking.
    // Probe the whole epoll set so accepts and unrelated peers remain eligible.
    let poll_after_io = !E::MAY_BLOCK && matches!(source, admission::Source::Listener(_));
    let mut had_io = false;
    let mut previous_turn = Instant::now();
    ready_to_accept()?;
    loop {
        let now = Instant::now();
        if accept_resume.is_some_and(|at| now >= at) {
            match interest(
                &epoll,
                libc::EPOLL_CTL_ADD,
                source.fd(),
                limit,
                libc::POLLIN,
            ) {
                Ok(()) => accept_resume = None,
                Err(e) if resource_pressure(&e) => accept_resume = Some(now + MAINTENANCE),
                Err(e) => return Err(e),
            }
        }
        if now >= next_sweep {
            if sweep
                && !maintenance_failed
                && let Err(e) = db.sweep()
            {
                eprintln!("maintenance: {e}");
                maintenance_failed = true;
            }
            // Idle peers are visited on the maintenance tick, never per request.
            for (index, peer) in peers.iter_mut().enumerate() {
                let Some((p, _, _)) = peer else {
                    continue;
                };
                if p.pending_timed_out(now) {
                    *peer = None; // closing the socket removes its epoll interest
                    free.push(index);
                }
            }
            // Bound allocator work on the reactor even when a whole pool goes idle.
            if let Some((p, _, last_turn)) = &mut peers[reclaim_slot]
                && now.duration_since(*last_turn) >= WAIT_LIMIT
            {
                p.release_idle_buffers();
            }
            reclaim_slot = (reclaim_slot + 1) % peers.len();
            next_sweep = now + MAINTENANCE;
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
        let mut wait = |ms| unsafe {
            libc::epoll_wait(
                epoll.as_raw_fd(),
                events.as_mut_ptr(),
                events.len() as i32,
                ms,
            )
        };
        let count = if poll_after_io && had_io && timeout > 0 {
            // Bound the cost of predicting another request. After a miss the
            // ordinary timed wait handles idle connections and maintenance.
            // Keep the short probe after an idle gap. An active client may
            // still be consuming its last reply before it sends the next one.
            let probes = if now.duration_since(previous_turn) <= Duration::from_micros(32) {
                128
            } else {
                32
            };
            (0..probes)
                .map(|_| wait(0))
                .find(|&n| n != 0)
                .unwrap_or_else(|| wait(timeout))
        } else {
            wait(timeout)
        };
        previous_turn = now;
        had_io = false;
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
                had_io = true;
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
            let Some((peer, _, last_turn)) = peers[index].as_mut() else {
                continue;
            };
            *last_turn = now;
            let before = peer.interests();
            if !matches!(peer.step(db, mask), Ok(true)) {
                peers[index] = None;
                free.push(index);
                continue;
            }
            if peer.interests() != before
                && let Err(e) = interest(
                    &epoll,
                    libc::EPOLL_CTL_MOD,
                    peer.socket.as_raw_fd(),
                    index,
                    peer.interests(),
                )
            {
                if !resource_pressure(&e) {
                    return Err(e);
                }
                peers[index] = None;
                free.push(index);
                continue;
            }
            if peer.ready_work() {
                schedule(index, 0, &mut pending, &mut queued, &mut ready);
            }
        }
        // All old event tokens and locally queued entries for closed peers have
        // been consumed before a slot is reused. No fd/slot ABA in this loop.
        if accepting && accept_resume.is_none() {
            for _ in 0..16 {
                match source.accept() {
                    Ok(None) => return Ok(()),
                    Ok(Some((socket, permit))) => {
                        if let Some(index) = free.pop() {
                            match Connection::new(socket) {
                                Ok(peer) => {
                                    if let Err(e) = interest(
                                        &epoll,
                                        libc::EPOLL_CTL_ADD,
                                        peer.socket.as_raw_fd(),
                                        index,
                                        peer.interests(),
                                    ) {
                                        free.push(index);
                                        if !resource_pressure(&e) {
                                            return Err(e);
                                        }
                                        interest(
                                            &epoll,
                                            libc::EPOLL_CTL_DEL,
                                            source.fd(),
                                            limit,
                                            0,
                                        )?;
                                        accept_resume = Some(Instant::now() + MAINTENANCE);
                                        break;
                                    }
                                    peers[index] = Some((peer, permit, now));
                                }
                                Err(_) => free.push(index),
                            }
                        }
                    }
                    Err(e) if accept_retry(&e) => continue,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) if resource_pressure(&e) => {
                        interest(&epoll, libc::EPOLL_CTL_DEL, source.fd(), limit, 0)?;
                        accept_resume = Some(Instant::now() + MAINTENANCE);
                        break;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
    }
}
