//! Per-owner event loop, level-triggered readiness, bounded local work.
use super::*;
#[cfg(all(target_os = "linux", feature = "io-uring"))]
mod completion;
use connection::Channel;
use native_io::{Poller, READ, accept_retry, raw_socket, resource_pressure};

pub(super) const MAINTENANCE: Duration = Duration::from_millis(50);

struct PeerSlot<'a, T> {
    index: usize,
    entry: &'a mut Option<T>,
    free: &'a mut Vec<usize>,
}

impl<'a, T> PeerSlot<'a, T> {
    fn reserve(
        free: &'a mut Vec<usize>,
        peers: &'a mut Vec<Option<T>>,
        queued: &mut Vec<bool>,
        pending: &mut Vec<i16>,
    ) -> Self {
        let index = free.pop().unwrap_or_else(|| {
            let index = peers.len();
            peers.push(None);
            queued.push(false);
            pending.push(0);
            index
        });
        Self {
            index,
            entry: &mut peers[index],
            free,
        }
    }

    fn install(self, peer: T) {
        *self.entry = Some(peer);
    }
}

impl<T> Drop for PeerSlot<'_, T> {
    fn drop(&mut self) {
        if self.entry.is_none() {
            self.free.push(self.index);
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/reactor_slot.rs"]
mod slot_tests;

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

#[cold]
pub(super) fn serve(
    listener: TcpListener,
    db: impl EngineSource + Send + Sync + 'static,
    limit: usize,
) -> io::Result<()> {
    client::pause::init_membarrier();
    listener.set_nonblocking(true)?;
    let address = listener.local_addr()?;
    let broker = nazo_state::pubsub::PubSub::default();
    let (db, waiters) = crate::runtime::bind(db, address, broker.clone())?;
    db.with_engine(|db| {
        run(
            admission::Source::Listener(listener),
            db,
            &broker,
            &waiters,
            limit,
            true,
            || {
                println!("{address}");
                io::stdout().flush()
            },
        )
    })
}

pub(super) fn run<E: Engine>(
    source: admission::Source,
    db: &E,
    broker: &nazo_state::pubsub::PubSub,
    waiters: &session::Waiters,
    limit: usize,
    sweep: bool,
    ready_to_accept: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    #[cfg(feature = "tls")]
    if crate::tls::enabled() {
        return run_worker::<E, crate::tls::Stream>(
            source,
            db,
            broker,
            waiters,
            limit,
            sweep,
            ready_to_accept,
        );
    }
    run_worker::<E, TcpStream>(source, db, broker, waiters, limit, sweep, ready_to_accept)
}

fn run_worker<E: Engine, S: Channel>(
    mut source: admission::Source,
    db: &E,
    broker: &nazo_state::pubsub::PubSub,
    waiters: &session::Waiters,
    limit: usize,
    sweep: bool,
    ready_to_accept: impl FnOnce() -> io::Result<()>,
) -> io::Result<()>
where
    for<'a> &'a S: Write,
{
    // Tokens 0 and 1 belong to admission and notifications. Peer tokens remain
    // stable as CONFIG SET maxclients grows the table.
    if let Some(port) = db.commit_port() {
        port.prepare_worker();
    }
    let initial = limit.clamp(1, 256) + 2;
    // Keep the readiness batch independent of the number of allocated sessions.
    let slots = initial.min(6);
    let mut peers: Vec<Option<(Connection<S>, Option<admission::Permit>)>> =
        (0..slots).map(|_| None).collect();
    let mut free: Vec<_> = (2..slots).rev().collect();
    let mut ready = Vec::with_capacity(initial);
    let mut running = Vec::with_capacity(initial);
    let mut queued = vec![false; slots];
    let mut pending = vec![0; slots];
    // Drop registrations before their sockets, including on an early error.
    let mut pubsub = session::Delivery::new(broker, waiters);
    let mut poller = Poller::new(initial)?;
    #[cfg(all(target_os = "linux", feature = "io-uring"))]
    let batch_tcp = poller.ring().is_some() && {
        #[cfg(feature = "tls")]
        {
            !crate::tls::enabled()
        }
        #[cfg(not(feature = "tls"))]
        {
            true
        }
    };
    #[cfg(all(target_os = "linux", feature = "io-uring"))]
    if let Some(ring) = poller.ring() {
        ring.plain = batch_tcp;
    }
    let mut registered = false;
    let mut retry_wake_at = None;
    poller.add(source.fd(), 0, READ)?;
    #[cfg(target_os = "linux")]
    nazo_state::ByteStore::maintain_buffers(false);
    let mut next_sweep = Instant::now() + MAINTENANCE;
    let mut maintenance_failed = false;
    let mut accept_resume: Option<Instant> = None;
    // A lone Memory reactor can receive the next request before parking.
    // Probe the whole readiness set so accepts and unrelated peers remain eligible.
    let poll_after_io = !E::MAY_BLOCK && matches!(source, admission::Source::Listener(_));
    let mut had_io = false;
    #[cfg(all(target_os = "linux", feature = "io-uring"))]
    let poll_after_io = poll_after_io && !batch_tcp;
    let mut resume_replies = false;
    let mut previous_turn = Instant::now();
    let mut input = Vec::new();
    let mut cpu = diagnostics::Window::default();

    ready_to_accept()?;
    loop {
        if waiters.shutdown.stopped() {
            return Ok(());
        }
        let now = Instant::now();

        waiters.clients.tick(now);
        #[cfg(feature = "replication")]
        if (waiters.modes.raw() & crate::modes::PRIMARY) != 0 {
            waiters.primary.flush_getack(&waiters.clients);
        }
        if accept_resume.is_some_and(|at| now >= at) {
            match poller.add(source.fd(), 0, READ) {
                Ok(()) => accept_resume = None,
                Err(e) if resource_pressure(&e) => accept_resume = Some(now + MAINTENANCE),
                Err(e) => return Err(e),
            }
        }
        if now >= next_sweep {
            #[cfg(target_os = "linux")]
            nazo_state::ByteStore::maintain_buffers(false);
            if sweep
                && !maintenance_failed
                && let Some(Err(e)) = waiters.clients.with_maintenance(|| {
                    // A deferred native turn can hold rows needed by a sweep.
                    // Check inside the control lock shared with its transition:
                    // a newly queued turn cannot acquire rows until we release it.
                    #[cfg(feature = "lua")]
                    if waiters.modes.raw() & crate::modes::DEFERRED_COMMAND != 0 {
                        return Ok(());
                    }
                    match db.commit_port() {
                        Some(port) => {
                            port.turn(
                                &mut (),
                                || 0,
                                |_| crate::runtime::sweep(db, waiters),
                                |_, _| None,
                            )
                            .0
                        }
                        None => crate::runtime::sweep(db, waiters),
                    }
                })
            {
                eprintln!("maintenance: {e}");
                maintenance_failed = true;
            }
            // Idle peers are visited on the maintenance tick, never per request.
            for (index, peer) in peers.iter_mut().enumerate() {
                if let Some((p, _)) = peer {
                    if p.pending_timed_out(now)
                        || waiters
                            .clients
                            .idle_expired(&p.session.record, waiters.config.timeout())
                    {
                        poller.closing(raw_socket(p.socket.tcp()), index)?;
                        p.unregister(&mut pubsub, index);
                        p.discard_oversized_buffers();
                        *peer = None;
                        free.push(index);
                    } else {
                        #[cfg(all(target_os = "linux", feature = "io-uring"))]
                        let sending = batch_tcp && poller.ring().unwrap().sending(index);
                        #[cfg(not(all(target_os = "linux", feature = "io-uring")))]
                        let sending = false;
                        if !sending {
                            p.reclaim_idle_buffers(waiters.clients.idle_millis(&p.session.record));
                        }
                    }
                }
            }
            next_sweep = now + MAINTENANCE;
        }
        while pubsub.deadlines.first().is_some_and(|&(at, _)| at <= now) {
            let (_, index) = pubsub.deadlines.pop_first().unwrap();
            schedule(index, 0, &mut pending, &mut queued, &mut ready);
        }
        let timeout = if !ready.is_empty() {
            0
        } else if !sweep && free.len() + 2 == peers.len() && accept_resume.is_none() {
            #[cfg(target_os = "linux")]
            nazo_state::ByteStore::maintain_buffers(true);
            if input.capacity() > connection::IDLE_RETAIN_BUFFER {
                discard_pages(std::mem::take(&mut input));
            } else if E::MAY_BLOCK {
                input = Vec::new();
            }
            // An empty worker can only receive a socket or dispatcher EOF through its source.
            -1
        } else {
            accept_resume
                .map_or(next_sweep, |at| at.min(next_sweep))
                .min(pubsub.deadlines.first().map_or(next_sweep, |&(at, _)| at))
                .saturating_duration_since(now)
                .as_nanos()
                .div_ceil(1_000_000)
                .max(1) as i32
        };
        // When multiple peers already own a reply quantum, give each its
        // scheduled continuation before polling again. Never skip two polls.
        let resumed = std::mem::take(&mut resume_replies);
        let count = if resumed {
            Ok(0)
        } else if poll_after_io && had_io && timeout > 0 {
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
                .map(|_| poller.wait(0))
                .find(|n| !matches!(n, Ok(0)))
                .unwrap_or_else(|| poller.wait(timeout))
        } else {
            poller.wait(timeout)
        };
        previous_turn = now;
        had_io = false;
        let count = match count {
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        #[cfg(all(target_os = "linux", feature = "io-uring"))]
        if batch_tcp && count != 0 {
            completion::collect(&mut poller, &mut peers, &mut pending, &mut input);
        }
        let mut accepting = false;
        #[cfg(all(target_os = "linux", feature = "io-uring"))]
        let mut registration_pressure = false;
        for (index, mask) in poller.events().take(count) {
            #[cfg(all(target_os = "linux", feature = "io-uring"))]
            if mask == native_io::REGISTER_PRESSURE {
                if index == 1 {
                    registered = false;
                    retry_wake_at = Some(now + MAINTENANCE);
                    for slot in pubsub.take_ready()? {
                        schedule(slot, 0, &mut pending, &mut queued, &mut ready);
                    }
                    continue;
                }
                registration_pressure = true;
                if index >= 2 {
                    schedule(
                        index,
                        native_io::ERROR,
                        &mut pending,
                        &mut queued,
                        &mut ready,
                    );
                }
                continue;
            }
            if index == 1 {
                for slot in pubsub.take_ready()? {
                    schedule(slot, 0, &mut pending, &mut queued, &mut ready);
                }
            } else if index == 0 {
                accepting = true;
            } else {
                had_io = true;
                schedule(index, mask, &mut pending, &mut queued, &mut ready);
            }
        }
        #[cfg(all(target_os = "linux", feature = "io-uring"))]
        if registration_pressure && accept_resume.is_none() {
            poller.delete(source.fd(), 0)?;
            accept_resume = Some(Instant::now() + MAINTENANCE);
        }
        std::mem::swap(&mut running, &mut ready);
        let mut owned_replies = 0;
        let _access_clock = if !running.is_empty() {
            Some(nazo_state::AccessConfig::enter_live_clock())
        } else {
            None
        };
        let mut turn = if !running.is_empty() {
            let stats = &waiters.clients.diagnostics;
            let shard = stats.current_thread_shard();
            let tsc_ready = diagnostics::clock::ready();
            let ticks_2us = if tsc_ready {
                diagnostics::clock::ticks_2us()
            } else {
                0
            };
            let turn_cpu = if (stats.obs_flags() & diagnostics::OBS_CPU_TRACKING) != 0 {
                if tsc_ready {
                    let mut now_tsc = diagnostics::clock::read_tsc();
                    cpu.start_ticks(true, &mut now_tsc, diagnostics::clock::ticks_250us())
                } else {
                    cpu.start(true, now)
                }
            } else {
                cpu.clear();
                None
            };
            TurnState {
                shard,
                cpu: turn_cpu,
                tsc_ready,
                ticks_2us,
                membarrier: client::pause::membarrier_enabled(),
            }
        } else {
            TurnState::default()
        };
        let initial_turn_cpu = turn.cpu;
        let clients = if E::NEEDS_SYNC {
            waiters
                .clients
                .active
                .load(std::sync::atomic::Ordering::Relaxed)
        } else {
            0
        };
        let use_group_flush = E::MAY_BLOCK
            && (!E::NEEDS_SYNC || clients > 1)
            && db.commit_port().is_some_and(|p| p.is_ack_after_write());
        let mut group_peers: smallvec::SmallVec<[usize; 64]> = smallvec::SmallVec::new();
        let mut group_max_ticket: u64 = 0;
        for index in running.drain(..) {
            queued[index] = false;
            #[cfg(all(target_os = "linux", feature = "io-uring"))]
            if batch_tcp && poller.ring().unwrap().sending(index) {
                // Preserve wakeups until the preceding reply has completed.
                if let Some((peer, _)) = &peers[index]
                    && peer.rx.len() >= RECEIVE * 8
                {
                    poller
                        .ring()
                        .unwrap()
                        .change(index, Some((raw_socket(peer.socket.tcp()), 0)));
                }
                continue;
            }
            let mask = std::mem::take(&mut pending[index]);
            #[cfg(all(target_os = "linux", feature = "io-uring"))]
            let mask = if batch_tcp {
                mask | native_io::DEFER_SEND
            } else {
                mask
            };
            let exclusive = free.len() + 3 == peers.len();
            let Some((peer, permit)) = peers[index].as_mut() else {
                continue;
            };
            let before = peer.interests();
            // A completed receive quantum may serve another peer on this owner.
            // A fragmented frame or unexecuted pipeline keeps its bytes.
            if peer.rx.capacity() == 0 {
                peer.rx = std::mem::take(&mut input);
            }
            let result = if let Some(port) = db.commit_port() {
                let record = &peer.session.record;
                let status = if peer.wal_wait {
                    record.wal.swap(0, std::sync::atomic::Ordering::Acquire)
                } else {
                    1
                };
                match status {
                    0 | client::WAL_ARMED => {
                        peer.wal_readable = false;
                        peer.wal_spurious = true;
                        Ok(true)
                    }
                    client::WAL_FAILED => Ok(false),
                    sent => {
                        if sent == client::CHECKPOINT_BUSY {
                            if peer.control_reply {
                                debug_assert!(peer.tx.ends_with(b"+OK\r\n"));
                                peer.tx.truncate(peer.tx.len() - b"+OK\r\n".len());
                                crate::resp::error(
                                    &mut peer.tx,
                                    "-TRYAGAIN checkpoint disk reserve unavailable",
                                );
                            }
                        } else if peer.wal_wait && sent > 1 {
                            peer.sent += usize::from(sent - 1);
                            if peer.sent == peer.tx.len() {
                                peer.tx.clear();
                                peer.sent = 0;
                            }
                        }
                        peer.wal_readable = false;
                        peer.wal_spurious = false;
                        peer.wal_wait = false;
                        let (result, pending) = if use_group_flush {
                            let (res, ticket, async_parked) = db.turn_group(
                                peer,
                                |peer| {
                                    let live = peer.step_with_session(
                                        db,
                                        mask,
                                        &mut pubsub,
                                        index,
                                        &mut turn,
                                        #[cfg(all(
                                            target_os = "linux",
                                            feature = "io-uring",
                                            feature = "replication"
                                        ))]
                                        Some(&poller),
                                    )?;
                                    Ok(live && (!peer.closing || !peer.tx.is_empty()))
                                },
                                |peer, _result| {
                                    let record = peer.session.record.clone();
                                    Some(Box::new(move |ok| record.finish_wal(ok, &[])))
                                },
                            );
                            // A disconnected sync peer can still leave a ticket to drain.
                            if !async_parked
                                && ticket != 0
                                && (E::NEEDS_SYNC || matches!(res, Ok(true)))
                            {
                                group_max_ticket = group_max_ticket.max(ticket);
                                group_peers.push(index);
                                peer.wal_wait = true;
                            }
                            (res, async_parked)
                        } else {
                            port.turn(
                                peer,
                                || clients,
                                |peer| {
                                    let live = peer.step_with_session(
                                        db,
                                        mask,
                                        &mut pubsub,
                                        index,
                                        &mut turn,
                                        #[cfg(all(
                                            target_os = "linux",
                                            feature = "io-uring",
                                            feature = "replication"
                                        ))]
                                        Some(&poller),
                                    )?;
                                    if E::NEEDS_SYNC
                                        && exclusive
                                        && nazo_state::CommitPort::pending()
                                        && let Some(guard) =
                                            permit.as_ref().and_then(admission::Permit::reserve)
                                    {
                                        db.finish_local()?;
                                        drop(guard);
                                        if !nazo_state::CommitPort::pending() {
                                            peer.flush()?;
                                        }
                                    }
                                    Ok(live && (!peer.closing || !peer.tx.is_empty()))
                                },
                                |peer, result| {
                                    let record = peer.session.record.clone();
                                    // One nonblocking send after commit avoids a second
                                    // reactor round trip for small, complete responses.
                                    let mut ack = [0u8; 32];
                                    let mut len = 0;
                                    // The WAL thread owns only a raw shutdown handle.
                                    // TLS records always leave through the reactor.
                                    #[cfg(feature = "tls")]
                                    let exclusive = exclusive && peer.socket.tls().is_none();
                                    if exclusive
                                        && matches!(result, Ok(true))
                                        && !peer.closing
                                        && !peer.buffered
                                        && !peer.pushes
                                        && peer.session.wait.is_none()
                                        && peer.sent == 0
                                        && !peer.tx.is_empty()
                                        && peer.tx.len() <= ack.len()
                                    {
                                        len = peer.tx.len();
                                        ack[..len].copy_from_slice(&peer.tx);
                                        peer.wal_readable = true;
                                        record.wal.store(
                                            client::WAL_ARMED,
                                            std::sync::atomic::Ordering::Release,
                                        );
                                    }
                                    Some(Box::new(move |ok| record.finish_wal(ok, &ack[..len])))
                                },
                            )
                        };
                        if !use_group_flush || pending {
                            peer.wal_wait = pending;
                        }
                        result
                    }
                }
            } else {
                peer.step_with_session(
                    db,
                    mask,
                    &mut pubsub,
                    index,
                    &mut turn,
                    #[cfg(all(
                        target_os = "linux",
                        feature = "io-uring",
                        feature = "replication"
                    ))]
                    Some(&poller),
                )
            };
            // Only a wide command can leave large edit directories in
            // several arenas. Its WAL frame must have left the pipeline
            // before reclamation. Ordinary disconnects never initiate it.
            #[cfg(all(
                target_os = "linux",
                target_env = "gnu",
                not(feature = "server-jemalloc")
            ))]
            if E::MAY_BLOCK && peer.wide_request && !peer.wal_wait {
                peer.wide_request = false;
                // SAFETY: glibc releases free pages without changing policy.
                unsafe {
                    libc::malloc_trim(0);
                }
            }
            if peer.rx.is_empty()
                && (peer.rx.capacity() == RECEIVE
                    || (E::MAY_BLOCK
                        && peer.rx.capacity() > input.capacity()
                        && peer.rx.capacity() <= RETAIN_BUFFER / 2))
            {
                input = std::mem::take(&mut peer.rx);
            }
            #[cfg(feature = "tls")]
            let result = result.and_then(|live| peer.finish_tls_turn(live));
            if !matches!(result, Ok(true)) {
                poller.closing(raw_socket(peer.socket.tcp()), index)?;
                peer.unregister(&mut pubsub, index);
                peer.discard_oversized_buffers();
                peers[index] = None;
                free.push(index);
                continue;
            }

            #[cfg(all(target_os = "linux", feature = "io-uring"))]
            if batch_tcp {
                let ring = poller.ring().unwrap();
                let fd = raw_socket(peer.socket.tcp());
                if !peer.buffered && peer.rx.len() >= 4 * RECEIVE {
                    ring.use_large_reads(index);
                }
                if !peer.wal_wait
                    && !peer.coalescing
                    && !peer.closing
                    && !peer.tx.is_empty()
                    && peer.sent == 0
                {
                    if peer.rx.len() >= RECEIVE * 8 && peer.buffered {
                        ring.change(index, Some((fd, 0)));
                    }
                    ring.send(index, fd, std::mem::take(&mut peer.tx))?;
                    continue;
                }
                ring.change(index, Some((fd, peer.interests())));
            }
            if peer.interests() != before
                && let Err(e) =
                    poller.modify(raw_socket(peer.socket.tcp()), index, peer.interests())
            {
                if !resource_pressure(&e) {
                    return Err(e);
                }
                poller.closing(raw_socket(peer.socket.tcp()), index)?;
                peer.unregister(&mut pubsub, index);
                peer.discard_oversized_buffers();
                peers[index] = None;
                free.push(index);
                continue;
            }
            if peer.ready_work() {
                owned_replies += usize::from(peer.coalescing);
                schedule(index, 0, &mut pending, &mut queued, &mut ready);
            }
        }
        if !group_peers.is_empty() {
            match db.try_commit_group(group_max_ticket) {
                Ok(true) => {
                    for index in group_peers.drain(..) {
                        let Some((peer, _)) = peers[index].as_mut() else {
                            continue;
                        };
                        let before = peer.interests();
                        peer.wal_wait = false;
                        let flush_res = peer.flush();
                        #[cfg(feature = "tls")]
                        let flush_res = flush_res.and_then(|()| {
                            peer.finish_tls_turn(!peer.closing || !peer.tx.is_empty())
                                .map(|_| ())
                        });
                        let live = flush_res.is_ok() && (!peer.closing || !peer.tx.is_empty());
                        if !live {
                            poller.closing(raw_socket(peer.socket.tcp()), index)?;
                            peer.unregister(&mut pubsub, index);
                            peer.discard_oversized_buffers();
                            peers[index] = None;
                            free.push(index);
                            continue;
                        }
                        if peer.interests() != before
                            && let Err(e) = poller.modify(
                                raw_socket(peer.socket.tcp()),
                                index,
                                peer.interests(),
                            )
                        {
                            if !resource_pressure(&e) {
                                return Err(e);
                            }
                            poller.closing(raw_socket(peer.socket.tcp()), index)?;
                            peer.unregister(&mut pubsub, index);
                            peer.discard_oversized_buffers();
                            peers[index] = None;
                            free.push(index);
                            continue;
                        }
                        if peer.ready_work() {
                            owned_replies += usize::from(peer.coalescing);
                            schedule(index, 0, &mut pending, &mut queued, &mut ready);
                        }
                    }
                }
                Ok(false) => {
                    let mut pending_peers = Vec::with_capacity(group_peers.len());
                    for index in group_peers.drain(..) {
                        if let Some((peer, _)) = peers[index].as_mut() {
                            peer.wal_wait = true;
                            pending_peers.push((peer.session.record.clone(), index));
                        }
                    }
                    if E::NEEDS_SYNC || !pending_peers.is_empty() {
                        let wake = (!pending_peers.is_empty())
                            .then(|| pubsub.notifier().ok())
                            .flatten();
                        let _ = db.submit_group_async(
                            group_max_ticket,
                            pending_peers.len(),
                            clients,
                            Box::new(move |ok| {
                                if let Some(wake) = wake {
                                    // Transition atomic WAL state and drop Arc<Record>
                                    // outside Wake's mutex so lock hold time stays minimal.
                                    let mut n = 0;
                                    for i in 0..pending_peers.len() {
                                        if pending_peers[i].0.finish_wal_batch(ok) {
                                            pending_peers.swap(n, i);
                                            n += 1;
                                        }
                                    }
                                    if n > 0 {
                                        wake.ready_iter(
                                            pending_peers[..n].iter().map(|&(_, slot)| slot),
                                        );
                                    }
                                    drop(pending_peers);
                                } else {
                                    for (rec, _) in pending_peers {
                                        rec.finish_wal(ok, &[]);
                                    }
                                }
                            }),
                        );
                    }
                }
                Err(_) => {
                    for index in group_peers.drain(..) {
                        if let Some((peer, _)) = peers[index].as_mut() {
                            peer.wal_wait = false;
                            poller.closing(raw_socket(peer.socket.tcp()), index)?;
                            peer.unregister(&mut pubsub, index);
                            peer.discard_oversized_buffers();
                            peers[index] = None;
                            free.push(index);
                        }
                    }
                }
            }
        }
        if E::MAY_BLOCK && !E::NEEDS_SYNC && !use_group_flush {
            let _ = db.drain_no_ack();
        }
        if turn.cpu != initial_turn_cpu {
            cpu.clear();
        }
        resume_replies = !resumed && owned_replies > 1 && owned_replies == ready.len();
        // All old event tokens and locally queued entries for closed peers have
        // been consumed before a slot is reused. No fd/slot ABA in this loop.
        if accepting && accept_resume.is_none() {
            for _ in 0..16 {
                match source.accept() {
                    Ok(None) => return Ok(()),
                    Ok(Some((socket, permit))) => {
                        let permit = permit.or_else(|| admission::Permit::acquire(waiters));
                        if permit.is_none() {
                            admission::reject(socket);
                            continue;
                        }
                        let slot =
                            PeerSlot::reserve(&mut free, &mut peers, &mut queued, &mut pending);
                        let index = slot.index;
                        let Ok(mut peer) = Connection::<S>::new(socket) else {
                            continue;
                        };
                        peer.session.bind_authority(&waiters.acl);
                        peer.session.record.attach_tracking(&waiters.tracking);
                        peer.session
                            .record
                            .bind_notification(&pubsub.notifier()?, index);
                        if let Err(e) =
                            poller.add(raw_socket(peer.socket.tcp()), index, peer.interests())
                        {
                            if !resource_pressure(&e) {
                                return Err(e);
                            }
                            poller.delete(source.fd(), 0)?;
                            accept_resume = Some(Instant::now() + MAINTENANCE);
                            break;
                        }
                        waiters.clients.register(&peer.session.record);
                        slot.install((peer, permit));
                    }
                    Err(e) if accept_retry(&e) => continue,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) if resource_pressure(&e) => {
                        poller.delete(source.fd(), 0)?;
                        accept_resume = Some(Instant::now() + MAINTENANCE);
                        break;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        if !registered
            && let Some(fd) = pubsub.fd()
            && retry_wake_at.is_none_or(|at| at <= now)
        {
            // If registration is temporarily unavailable, deliver pending pushes
            // on the maintenance tick and retry without stopping sibling peers.
            match poller.add(fd, 1, READ) {
                Ok(()) => {
                    registered = true;
                    retry_wake_at = None;
                }
                Err(error) if resource_pressure(&error) => {
                    retry_wake_at = Some(now + MAINTENANCE);
                }
                Err(error) => return Err(error),
            }
            if !registered {
                for slot in pubsub.take_ready()? {
                    schedule(slot, 0, &mut pending, &mut queued, &mut ready);
                }
            }
        }
    }
}
