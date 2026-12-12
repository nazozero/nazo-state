//! Per-owner event loop, level-triggered readiness, bounded local work.
use super::*;
use native_io::{Poller, READ, accept_retry, raw_socket, resource_pressure};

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

pub(super) fn serve(
    listener: TcpListener,
    db: impl EngineSource + Send + Sync + 'static,
    limit: usize,
) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    let address = listener.local_addr()?;
    let broker = nazo_state::pubsub::PubSub::default();
    let (db, waiters) = crate::runtime::bind(db, address, broker.clone())?;
    let owner = crate::runtime::Owner::new(waiters.clone());
    #[cfg(feature = "lua")]
    let start_script = || script::work::ensure(&db, &waiters);
    let result = db.with_engine(|db| {
        run(
            admission::Source::Listener(listener),
            db,
            &broker,
            &waiters,
            limit,
            true,
            #[cfg(feature = "lua")]
            &start_script,
            || {
                println!("{address}");
                io::stdout().flush()
            },
        )
    });
    owner.finish(result)
}

// Keep admission, storage, wakeup and startup ownership explicit at this boundary.
#[allow(clippy::too_many_arguments)]
pub(super) fn run<E: Engine>(
    mut source: admission::Source,
    db: &E,
    broker: &nazo_state::pubsub::PubSub,
    waiters: &session::Waiters,
    limit: usize,
    sweep: bool,
    #[cfg(feature = "lua")] start_script: &dyn Fn() -> io::Result<()>,
    ready_to_accept: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    // Tokens 0 and 1 belong to admission and notifications. Peer tokens remain
    // stable as CONFIG SET maxclients grows the table.
    let initial = limit.clamp(1, 256) + 2;
    let mut peers: Vec<Option<(Connection, Option<admission::Permit>)>> =
        (0..initial).map(|_| None).collect();
    let mut free: Vec<_> = (2..initial).rev().collect();
    let mut ready = Vec::with_capacity(initial);
    let mut running = Vec::with_capacity(initial);
    let mut queued = vec![false; initial];
    let mut pending = vec![0; initial];
    // Drop registrations before their sockets, including on an early error.
    let mut pubsub = session::Delivery::new(broker, waiters);
    let mut poller = Poller::new(initial)?;
    let mut registered = false;
    let mut retry_wake_at = None;
    poller.add(source.fd(), 0, READ)?;
    let mut next_sweep = Instant::now() + MAINTENANCE;
    let mut maintenance_failed = false;
    let mut accept_resume: Option<Instant> = None;
    // A lone Memory reactor can receive the next request before parking.
    // Probe the whole readiness set so accepts and unrelated peers remain eligible.
    let poll_after_io = !E::MAY_BLOCK && matches!(source, admission::Source::Listener(_));
    let mut had_io = false;
    let mut resume_replies = false;
    let mut previous_turn = Instant::now();
    let mut input = Vec::new();
    #[cfg(feature = "lua")]
    let script_completions = std::sync::Arc::<script::work::Completions>::default();
    ready_to_accept()?;
    loop {
        if waiters.shutdown.stopped() {
            return Ok(());
        }
        let now = Instant::now();
        #[cfg(feature = "lua")]
        for completion in script_completions.take() {
            let finished = match completion {
                script::work::Completion::Finished(finished) => finished,
                script::work::Completion::Cancelled { slot } => {
                    debug_assert!(peers[slot].is_none());
                    free.push(slot);
                    waiters.clients.wake_waiting();
                    continue;
                }
            };
            let index = finished.slot;
            let peer = finished.connection;
            debug_assert!(peers[index].is_none());
            if !matches!(finished.result, Ok(true)) {
                free.push(index);
                continue;
            }
            if let Err(error) = poller.add(raw_socket(&peer.socket), index, peer.interests()) {
                free.push(index);
                if !resource_pressure(&error) {
                    return Err(error);
                }
                continue;
            }
            if let Some(at) = peer.session.wait_deadline() {
                pubsub.deadlines.insert((at, index));
            }
            if peer.ready_work() {
                schedule(index, 0, &mut pending, &mut queued, &mut ready);
            }
            peers[index] = Some((peer, finished.permit));
        }
        waiters.clients.tick(now);
        #[cfg(feature = "replication")]
        waiters.primary.flush_getack(&waiters.clients);
        if accept_resume.is_some_and(|at| now >= at) {
            match poller.add(source.fd(), 0, READ) {
                Ok(()) => accept_resume = None,
                Err(e) if resource_pressure(&e) => accept_resume = Some(now + MAINTENANCE),
                Err(e) => return Err(e),
            }
        }
        if now >= next_sweep {
            if sweep
                && !maintenance_failed
                && let Some(Err(e)) = waiters
                    .clients
                    .with_maintenance(|| crate::runtime::sweep(db, waiters))
            {
                eprintln!("maintenance: {e}");
                maintenance_failed = true;
            }
            // Idle peers are visited on the maintenance tick, never per request.
            for (index, peer) in peers.iter_mut().enumerate() {
                if let Some((p, _)) = peer
                    && (p.pending_timed_out(now)
                        || waiters
                            .clients
                            .idle_expired(&p.session.record, waiters.config.timeout()))
                {
                    poller.closing(raw_socket(&p.socket), index)?;
                    p.unregister_wait_deadline(&mut pubsub, index);
                    *peer = None;
                    free.push(index);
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
            // An empty worker can only receive a socket or dispatcher EOF through its source.
            -1
        } else {
            accept_resume
                .map_or(next_sweep, |at| at.min(next_sweep))
                .min(pubsub.deadlines.first().map_or(next_sweep, |&(at, _)| at))
                .saturating_duration_since(Instant::now())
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
        let mut accepting = false;
        #[cfg(all(target_os = "linux", feature = "research-uring"))]
        let mut registration_pressure = false;
        for (index, mask) in poller.events().take(count) {
            #[cfg(all(target_os = "linux", feature = "research-uring"))]
            if mask == native_io::REGISTER_PRESSURE {
                if index == 1 {
                    registered = false;
                    retry_wake_at = Some(now + MAINTENANCE);
                    for slot in pubsub.take_ready()? {
                        #[cfg(all(test, feature = "lua"))]
                        script::work::ownership_tests::current_join_ready_slot(slot);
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
                    #[cfg(all(test, feature = "lua"))]
                    script::work::ownership_tests::current_join_ready_slot(slot);
                    schedule(slot, 0, &mut pending, &mut queued, &mut ready);
                }
            } else if index == 0 {
                accepting = true;
            } else {
                had_io = true;
                schedule(index, mask, &mut pending, &mut queued, &mut ready);
            }
        }
        #[cfg(all(target_os = "linux", feature = "research-uring"))]
        if registration_pressure && accept_resume.is_none() {
            poller.delete(source.fd(), 0)?;
            accept_resume = Some(Instant::now() + MAINTENANCE);
        }
        std::mem::swap(&mut running, &mut ready);
        let mut owned_replies = 0;
        for index in running.drain(..) {
            queued[index] = false;
            let mask = std::mem::take(&mut pending[index]);
            let exclusive = free.len() + 3 == peers.len();
            let Some((peer, _)) = peers[index].as_mut() else {
                continue;
            };
            let before = peer.interests();
            // A completed receive quantum may serve another peer on this owner.
            // A fragmented frame or unexecuted pipeline keeps its bytes.
            if peer.rx.capacity() == 0 {
                peer.rx = std::mem::take(&mut input);
            }
            let result = peer.step_with_session(db, mask, exclusive, &mut pubsub, index);
            if peer.rx.capacity() == RECEIVE && peer.rx.is_empty() {
                input = std::mem::take(&mut peer.rx);
            }
            if !matches!(result, Ok(true)) {
                #[cfg(feature = "lua")]
                if peer.script_offload {
                    waiters.scripts.executor.release(&waiters.clients);
                }
                poller.closing(raw_socket(&peer.socket), index)?;
                peer.unregister_wait_deadline(&mut pubsub, index);
                peers[index] = None;
                free.push(index);
                continue;
            }
            #[cfg(feature = "lua")]
            if peer.script_offload {
                peer.unregister_wait_deadline(&mut pubsub, index);
                if let Err(error) = poller.delete(raw_socket(&peer.socket), index) {
                    waiters.scripts.executor.release(&waiters.clients);
                    return Err(error);
                }
                let wake = pubsub.notifier()?;
                let (peer, permit) = peers[index].take().unwrap();
                if waiters
                    .scripts
                    .executor
                    .dispatch(
                        &waiters.clients,
                        peer,
                        permit,
                        index,
                        script_completions.clone(),
                        wake,
                        start_script,
                    )
                    .is_err()
                {
                    // Dispatch returns the rejected socket, permit and claim.
                    // Keep unrelated peers alive and reuse the vacated slot.
                    free.push(index);
                }
                continue;
            }
            if peer.interests() != before
                && let Err(e) = poller.modify(raw_socket(&peer.socket), index, peer.interests())
            {
                if !resource_pressure(&e) {
                    return Err(e);
                }
                poller.closing(raw_socket(&peer.socket), index)?;
                peer.unregister_wait_deadline(&mut pubsub, index);
                peers[index] = None;
                free.push(index);
                continue;
            }
            if peer.ready_work() {
                owned_replies += usize::from(peer.coalescing);
                schedule(index, 0, &mut pending, &mut queued, &mut ready);
            }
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
                        if free.is_empty() {
                            free.push(peers.len());
                            peers.push(None);
                            queued.push(false);
                            pending.push(0);
                        }
                        if let Some(index) = free.pop() {
                            match Connection::new(socket) {
                                Ok(mut peer) => {
                                    peer.session.bind_authority(&waiters.acl);
                                    waiters.clients.register(&peer.session.record);
                                    peer.session.record.attach_tracking(&waiters.tracking);
                                    peer.session
                                        .record
                                        .bind_notification(&pubsub.notifier()?, index);
                                    if let Err(e) = poller.add(
                                        raw_socket(&peer.socket),
                                        index,
                                        peer.interests(),
                                    ) {
                                        free.push(index);
                                        if !resource_pressure(&e) {
                                            return Err(e);
                                        }
                                        poller.delete(source.fd(), 0)?;
                                        accept_resume = Some(Instant::now() + MAINTENANCE);
                                        break;
                                    }
                                    peers[index] = Some((peer, permit));
                                }
                                Err(_) => free.push(index),
                            }
                        }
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
                    #[cfg(all(test, feature = "lua"))]
                    script::work::ownership_tests::current_join_ready_slot(slot);
                    schedule(slot, 0, &mut pending, &mut queued, &mut ready);
                }
            }
        }
    }
}
