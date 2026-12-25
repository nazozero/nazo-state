//! One readiness turn, command budgets and slow-command continuation.
use super::wire::{DIRECT_BULK, WireReply, emit_wire_reply};
use super::*;
use session::dispatch::Command;

const SYNC_TURN: Duration = Duration::from_micros(250);

enum SlowOutcome {
    Continue,
    Break,
    #[cfg(feature = "replication")]
    Close,
    Executed {
        direct: Option<io::Result<()>>,
        borrowed_reply: bool,
        control: bool,
        quit: bool,
    },
}

impl<S: Channel> Connection<S>
where
    for<'a> &'a S: Write,
{
    pub(crate) fn step_with_session<E: Engine>(
        &mut self,
        db: &E,
        events: i16,
        delivery: &mut session::Delivery<'_>,
        slot: usize,
        turn: &mut TurnState<'_>,
        #[cfg(all(target_os = "linux", feature = "io-uring", feature = "replication"))]
        poller: Option<&native_io::Poller>,
    ) -> io::Result<bool> {
        if self
            .session
            .record
            .closed
            .load(std::sync::atomic::Ordering::Acquire)
        {
            self.closing = true;
            if self.tx.is_empty() {
                return Ok(false);
            }
        }
        delivery.waiters.clients.observe(&self.session.record);
        if events & native_io::ERROR != 0 {
            return Ok(false);
        }
        #[cfg(feature = "tls")]
        let events = if let Some(mut tls) = self.socket.tls() {
            if tls.wants_write() {
                match tls.flush() {
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(true),
                    result => result?,
                }
            }
            if self.closing && self.tx.is_empty() {
                return Ok(false);
            }
            if tls.buffered() {
                events | native_io::READ
            } else {
                events
            }
        } else {
            events
        };
        let continuation = std::mem::take(&mut self.coalescing);
        if !self.tx.is_empty() && !continuation {
            self.flush()?;
            if !self.tx.is_empty() || self.closing {
                return Ok(!self.tx.is_empty());
            }
        }
        if self.session.wait.is_some() {
            let record = self.session.record.clone();
            let _diagnostics = diagnostics::enter(
                &delivery.waiters.clients,
                &record,
                #[cfg(feature = "cluster")]
                &delivery.waiters.cluster,
            );
            if events & native_io::HUP != 0 {
                return Ok(false);
            }
            if events & native_io::READ != 0 {
                self.receive()?;
                if self.closing {
                    return Ok(false);
                }
            }
            self.unregister_wait_deadline(delivery, slot);
            let reply_start = self.tx.len();
            let paused = self
                .session
                .wait
                .as_deref()
                .is_some_and(session::Blocked::postponed);
            if !self.session.poll_wait(db, delivery.waiters, &mut self.tx)? {
                if let Some(at) = self.session.wait_deadline() {
                    delivery.deadlines.insert((at, slot));
                }
                return Ok(true);
            }
            if !paused {
                self.session.finish_command(&mut self.tx, reply_start);
            }
            self.session.wait = None;
            self.buffered = self.decoder.start < self.rx.len();
        }
        self.pushes = self.session.drain(&mut self.tx)?;
        if self.pushes
            && (self.session.ack_pending() || (!self.buffered && events & native_io::READ == 0))
        {
            if !E::MAY_BLOCK || !nazo_state::CommitPort::pending() {
                self.flush()?;
            }
            return Ok(true);
        }
        if events & (native_io::READ | native_io::HUP) != 0 && !self.buffered && !self.closing {
            if E::MAY_BLOCK {
                // Count actual bytes, not declared lengths. Leave headroom
                // for protocol headers beyond a full large-value pipeline.
                self.receive_durable(if E::NEEDS_SYNC {
                    512 * 1024
                } else {
                    256 * 1024
                })?;
            } else {
                self.receive()?;
            }
        }

        self.buffered = false;
        let eof = self.closing;
        // Yield only between complete commands. Memory mode skips the clock read.
        let turn_start = E::MAY_BLOCK.then(Instant::now);
        if self.decoder.start == self.rx.len() {
            if !eof {
                self.rx.clear();
                self.decoder.consumed(0);
            }
        } else {
            let request_start = self.decoder.start;
            let reply_budget = if E::MAY_BLOCK {
                DIRECT_BULK
            } else if continuation {
                2 * REPLY_BATCH
            } else {
                REPLY_BATCH
            };

            let mut remaining = COMMAND_BUDGET;
            while remaining > 0 {
                remaining -= 1;
                if self.decoder.start == self.rx.len() {
                    self.rx.clear();
                    self.decoder.consumed(0);
                    break;
                }
                #[cfg(test)]
                if self.decoder.start != request_start {
                    turn_admission_tests::before_next_frame_parse();
                }
                let mut alternate = None;
                let mut inline = false;
                let end = match self.decoder.parse(&self.rx) {
                    Ok(Some(resp::Frame::Command(end))) => end,
                    Ok(Some(resp::Frame::Inline(end))) => {
                        inline = true;
                        end
                    }
                    Ok(Some(resp::Frame::EmptyLine(end))) => {
                        // The official CLI puts a blank line before its ECHO sentinel.
                        self.decoder.consumed(end);
                        self.partial = None;
                        self.buffered = end < self.rx.len();
                        continue;
                    }
                    Ok(None) => {
                        if self.closing {
                            self.protocol_error("truncated request");
                            break;
                        }
                        if self.partial.is_none() {
                            self.partial = Some(Instant::now());
                        }
                        break;
                    }
                    Err(_) if self.session.version == resp_codec::RespVersion::Resp3 => {
                        let start = self.decoder.start;
                        let decoder = self.extended.get_or_insert_with(Default::default);
                        match decoder.normalize_request(&self.rx[start..], self.session.version) {
                            Ok(Some((wire, length))) => {
                                let mut normal = Decoder::default();
                                if !matches!(normal.parse(&wire), Ok(Some(resp::Frame::Command(_))))
                                {
                                    self.protocol_error("invalid RESP3 command");
                                    break;
                                }
                                alternate = Some((normal, wire));
                                self.extended = None;
                                start + length
                            }
                            Ok(None) => {
                                if self.closing {
                                    self.protocol_error("truncated request");
                                    break;
                                }
                                self.partial.get_or_insert_with(Instant::now);
                                break;
                            }
                            Err(why) => {
                                self.protocol_error(&why.to_string());
                                break;
                            }
                        }
                    }
                    Err(why) => {
                        self.protocol_error(why);
                        break;
                    }
                };
                self.partial = None;
                let response_start = self.tx.len();
                let trailing = end == self.rx.len();
                // Persistent-mode pipeline SET batching reusing Decoder::parse_fast_at
                // and Session::try_execute_set_batch (compile-time eliminated in memory mode).
                if E::MAY_BLOCK
                    && !trailing
                    && remaining > 0
                    && alternate.is_none()
                    && !inline
                    && let Some([verb0, k0, v0]) = self.decoder.fast_spans()
                    && engine::fast_cmd(&self.rx[verb0.0..verb0.1]) == Some(engine::FastCmd::Set)
                    && self.rx[v0.0..v0.1].first() != Some(&0xff)
                {
                    type SetSpan = ((usize, usize), (usize, usize), usize);
                    let mut spans: smallvec::SmallVec<[SetSpan; 16]> = smallvec::SmallVec::new();
                    spans.push((*k0, *v0, end));
                    let mut cursor = end;
                    let mut tmp = [(0usize, 0usize); 8];
                    for _ in 0..remaining.min(15) {
                        let Some((3, next_end)) =
                            Decoder::parse_fast_at(&self.rx, cursor, &mut tmp)
                        else {
                            break;
                        };
                        if engine::fast_cmd(&self.rx[tmp[0].0..tmp[0].1])
                            != Some(engine::FastCmd::Set)
                            || self.rx[tmp[2].0..tmp[2].1].first() == Some(&0xff)
                        {
                            break;
                        }
                        spans.push((tmp[1], tmp[2], next_end));
                        cursor = next_end;
                    }
                    if spans.len() >= 2 {
                        let pairs: smallvec::SmallVec<[(&[u8], &[u8]); 16]> = spans
                            .iter()
                            .map(|&((ks, ke), (vs, ve), _)| (&self.rx[ks..ke], &self.rx[vs..ve]))
                            .collect();
                        let mut ctx = session::unified::UnifiedCtx {
                            waiters: delivery.waiters,
                            cpu: None,
                            last_cmd_id: &mut self.last_cmd_id,
                            shard: turn.shard,
                            turn_cpu: turn.cpu,
                            tsc_ready: turn.tsc_ready,
                            ticks_2us: turn.ticks_2us,
                            membarrier: turn.membarrier,
                            embedded_tick: None,
                        };
                        let res =
                            self.session
                                .try_execute_set_batch(db, &pairs, &mut self.tx, &mut ctx);
                        turn.cpu = ctx.turn_cpu;
                        drop(pairs);
                        match res {
                            Ok(count) if count > 0 => {
                                let done_end = spans[count - 1].2;
                                self.decoder.consumed(done_end);
                                if self.rx.capacity() > RETAIN_BUFFER && done_end == self.rx.len() {
                                    discard_pages(std::mem::take(&mut self.rx));
                                    self.decoder.consumed(0);
                                }
                                remaining -= count - 1;
                                self.buffered = done_end < self.rx.len();
                                if self.tx.len() >= reply_budget
                                    && !(self.tx.len() < 512 * 1024
                                        && nazo_state::CommitPort::pending())
                                {
                                    break;
                                }
                                continue;
                            }
                            Ok(_) => {}
                            Err(error) => {
                                self.tx.truncate(response_start);
                                resp::error(&mut self.tx, "-MISCONF storage operation failed");
                                eprintln!("storage: {error}");
                                self.closing = true;
                                break;
                            }
                        }
                    }
                }
                let args = match &alternate {
                    Some((decoder, wire)) => decoder.command(wire),
                    None if inline => self.decoder.inline_command(),
                    None => self.decoder.command(&self.rx),
                };
                let mut direct: Option<io::Result<()>> = None;
                let mut borrowed_reply = false;
                let mut control = false;
                let mut quit = false;
                let direct_allowed = !E::MAY_BLOCK && trailing;
                let executed = {
                    let mut ctx = session::unified::UnifiedCtx {
                        waiters: delivery.waiters,
                        cpu: None,
                        last_cmd_id: &mut self.last_cmd_id,
                        shard: turn.shard,
                        turn_cpu: turn.cpu,
                        tsc_ready: turn.tsc_ready,
                        ticks_2us: turn.ticks_2us,
                        membarrier: turn.membarrier,
                        embedded_tick: None,
                    };
                    let res = self.session.try_execute_unified::<true, _>(
                        db,
                        args,
                        &mut self.tx,
                        &mut ctx,
                        |out, reply, version| {
                            emit_wire_reply(
                                &self.socket,
                                &mut self.release_tx,
                                direct_allowed,
                                &mut direct,
                                &mut borrowed_reply,
                                out,
                                reply,
                                version,
                            )
                        },
                    );
                    turn.cpu = ctx.turn_cpu;
                    match res {
                        Ok(done) => done,
                        Err(error) => {
                            self.tx.truncate(response_start);
                            resp::error(&mut self.tx, "-MISCONF storage operation failed");
                            eprintln!("storage: {error}");
                            quit = true;
                            true
                        }
                    }
                };
                if !executed {
                    self.last_cmd_id = u16::MAX;
                    match step_slow_command(
                        &self.socket,
                        &mut self.release_tx,
                        &mut self.tx,
                        &mut self.session,
                        &mut self.buffered,
                        db,
                        args,
                        trailing,
                        response_start,
                        delivery,
                        slot,
                        #[cfg(all(
                            target_os = "linux",
                            feature = "io-uring",
                            feature = "replication"
                        ))]
                        poller,
                    )? {
                        SlowOutcome::Continue => {
                            self.decoder.consumed(end);
                            self.buffered = end < self.rx.len();
                            continue;
                        }
                        SlowOutcome::Break => break,
                        #[cfg(feature = "replication")]
                        SlowOutcome::Close => return Ok(false),
                        SlowOutcome::Executed {
                            direct: slow_direct,
                            borrowed_reply: slow_borrowed,
                            control: slow_control,
                            quit: slow_quit,
                        } => {
                            if turn.cpu.is_some()
                                && let Some(fresh) = diagnostics::latest_cpu_sample()
                            {
                                turn.cpu = Some(fresh);
                            }
                            direct = slow_direct;
                            borrowed_reply = slow_borrowed;
                            control = slow_control;
                            quit = slow_quit;
                        }
                    }
                }
                #[cfg(all(
                    target_os = "linux",
                    target_env = "gnu",
                    not(feature = "server-jemalloc")
                ))]
                if E::MAY_BLOCK && self.decoder.wide_frame() {
                    self.wide_request = true;
                }
                self.decoder.consumed(end);
                if self.rx.capacity() > RETAIN_BUFFER && end == self.rx.len() {
                    discard_pages(std::mem::take(&mut self.rx));
                    self.decoder.consumed(0);
                }
                if let Some(result) = direct {
                    result?;
                    if !self.tx.is_empty() {
                        self.blocked = Some(Instant::now());
                        self.buffered = false;
                        return Ok(true);
                    }
                }
                if quit
                    || self
                        .session
                        .record
                        .closed
                        .load(std::sync::atomic::Ordering::Acquire)
                {
                    self.closing = true;
                    break;
                }
                self.buffered = end < self.rx.len();
                if self.session.wait.is_some() {
                    self.buffered = false;
                    break;
                }
                if E::MAY_BLOCK && !executed && nazo_state::CommitPort::control_pending() {
                    // Control ends the turn. CLIENT REPLY may suppress only this
                    // response, leaving an earlier pipelined +OK at the tail.
                    self.control_reply = self.tx.len() > response_start;
                    break;
                }
                if control {
                    self.pushes = self.session.drain(&mut self.tx)?;
                    if self.session.ack_pending() {
                        break;
                    }
                }
                // A large returning mutation (e.g. GETDEL) should not split
                // the durable prefix at the small read-only response limit.
                if self.tx.len() >= reply_budget
                    && !(E::MAY_BLOCK
                        && self.tx.len() < 512 * 1024
                        && nazo_state::CommitPort::pending())
                {
                    // A reply-heavy turn can amortize one more output quantum. The
                    // command cap is unchanged, including when more input is ready.
                    if borrowed_reply
                        && !E::MAY_BLOCK
                        && !continuation
                        && !self.closing
                        && self.buffered
                        && self.tx.len() < 2 * REPLY_BATCH
                        && end.saturating_sub(request_start) <= REPLY_BATCH / 16
                    {
                        // The first quantum is completely owned. Schedule one
                        // more ready turn without waiting for input or writability.
                        self.coalescing = true;
                        return Ok(true);
                    }
                    break;
                }
                if E::MAY_BLOCK
                    && turn_start.is_some_and(|start| {
                        // Give a byte-heavy Sync turn time to finish a pipeline.
                        // The command, reply and control boundaries still apply.
                        let bulk = E::NEEDS_SYNC
                            && (end.saturating_sub(request_start) >= REPLY_BATCH
                                || self.tx.len() >= REPLY_BATCH);
                        start.elapsed() >= if bulk { SYNC_TURN * 2 } else { SYNC_TURN }
                    })
                {
                    break;
                }
                #[cfg(test)]
                turn_admission_tests::before_next_command();
            }
            // An incomplete frame waits for input instead of spinning.
            self.buffered = self.buffered && self.partial.is_none() && !self.closing;
        }
        let replied = E::MAY_BLOCK
            && !E::NEEDS_SYNC
            && nazo_state::CommitPort::pending()
            && db.finish_buffered(|| {
                self.flush()?;
                Ok(delivery
                    .waiters
                    .clients
                    .active
                    .load(std::sync::atomic::Ordering::Relaxed)
                    == 1)
            })?;
        if !replied && (!E::MAY_BLOCK || !nazo_state::CommitPort::pending()) {
            #[cfg(all(target_os = "linux", feature = "io-uring"))]
            if events & native_io::DEFER_SEND != 0 && !self.closing {
                return Ok(true);
            }
            self.flush()?;
        }
        Ok(!self.closing || !self.tx.is_empty())
    }
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn step_slow_command<E: Engine, S: Channel>(
    socket: &S,
    release_tx: &mut bool,
    tx: &mut Vec<u8>,
    session: &mut session::Session,
    buffered: &mut bool,
    db: &E,
    args: resp::Args<'_>,
    trailing: bool,
    response_start: usize,
    delivery: &mut session::Delivery<'_>,
    slot: usize,
    #[cfg(all(target_os = "linux", feature = "io-uring", feature = "replication"))] poller: Option<
        &native_io::Poller,
    >,
) -> io::Result<SlowOutcome>
where
    for<'a> &'a S: Write,
{
    let record = session.record.clone();
    let _diagnostics = diagnostics::enter(
        &delivery.waiters.clients,
        &record,
        #[cfg(feature = "cluster")]
        &delivery.waiters.cluster,
    );
    let _clock = command_clock::CommandClock::enter();
    if !session.accept(delivery.waiters, args, tx) {
        session.finish_command(tx, response_start);
        return Ok(SlowOutcome::Continue);
    }
    let _authority = session.authority_scope();
    #[cfg(feature = "cluster")]
    let asking = session.asking();
    let waiters = delivery.waiters;

    let admission = session.admit(waiters, &record, args);
    let _admission = match admission {
        client::pause::Admission::Blocked(pause) => {
            #[cfg(feature = "cluster")]
            {
                session.restore_asking(asking);
            }
            if let Some(at) = pause.deadline() {
                delivery.deadlines.insert((at, slot));
            }
            session.wait = Some(Box::new(session::Blocked::ClientPause(pause)));
            session.register_wait(args, delivery, slot)?;
            *buffered = false;
            return Ok(SlowOutcome::Break);
        }
        admitted => admitted,
    };

    #[cfg(feature = "cluster")]
    if let Some(cluster) = delivery.waiters.cluster.as_ref() {
        let before = tx.len();
        let route = cluster.route(
            args,
            session.asking(),
            session.readonly(),
            session.route_keys(args),
            tx,
        );
        session.restore_asking(false);
        match route {
            cluster::Route::Local => {}
            cluster::Route::Migration(migration) => {
                let at = Instant::now();
                migration.resolve(|key| db.routing_entry(key, at, |entry| entry.is_some()), tx)?;
            }
        }
        if tx.len() != before {
            session.reject_routing(args.at(0).eq_ignore_ascii_case(b"EXEC"));
            diagnostics::rejected(args, tx.get(response_start..).unwrap_or_default());
            session.finish_command(tx, response_start);
            return Ok(SlowOutcome::Continue);
        }
    }

    #[cfg(feature = "replication")]
    if !session.replica_permits(waiters, args, tx) {
        session.finish_command(tx, response_start);
        return Ok(SlowOutcome::Continue);
    }
    #[cfg(feature = "replication")]
    if (args.at(0).eq_ignore_ascii_case(b"PSYNC") || args.at(0).eq_ignore_ascii_case(b"SYNC"))
        && session.can_sync()
    {
        let required = if args.at(0).eq_ignore_ascii_case(b"SYNC") {
            1
        } else {
            3
        };
        let handoff = args.at(0).eq_ignore_ascii_case(b"PSYNC")
            && args.len() == 4
            && args.at(3).eq_ignore_ascii_case(b"FAILOVER");
        if args.len() != required && !handoff {
            resp::wrong_arity(tx, args.at(0));
            diagnostics::rejected(args, tx.get(response_start..).unwrap_or_default());
            session.finish_command(tx, response_start);
            return Ok(SlowOutcome::Continue);
        }
        if !tx.is_empty() {
            *buffered = true;
            return Ok(SlowOutcome::Break);
        }
        let failure = if waiters.failover.active() {
            Some("-NOMASTERLINK Can't SYNC while failing over".to_owned())
        } else if handoff {
            waiters
                .follower
                .promote_failover(args.at(1))
                .err()
                .map(|e| format!("-ERR {e}"))
        } else {
            None
        };
        if let Some(error) = failure {
            resp::error(tx, &error);
            session.finish_command(tx, response_start);
            return Ok(SlowOutcome::Continue);
        }
        // A replica takes over the socket; no receive may race its reader.
        #[cfg(all(target_os = "linux", feature = "io-uring", feature = "replication"))]
        if let Some(poller) = poller {
            poller.handoff(slot)?;
        }
        let (port, options, ip) = session.replica_handshake();
        match delivery.waiters.primary.attach(
            db,
            socket,
            port,
            args,
            options,
            ip,
            session.record.clone(),
        ) {
            Ok(()) => {
                session.detach_replica(waiters);
                return Ok(SlowOutcome::Close);
            }
            Err(e) => {
                tx.extend_from_slice(b"-ERR ");
                resp::error(tx, &e.to_string());
                session.finish_command(tx, response_start);
                return Ok(SlowOutcome::Continue);
            }
        }
    }

    if !session.memory_permits(db, waiters, args, tx)? {
        session.finish_command(tx, response_start);
        return Ok(SlowOutcome::Continue);
    }
    let _access = nazo_state::AccessNoTouch::client(
        record.no_touch.load(std::sync::atomic::Ordering::Relaxed),
    );
    #[cfg(feature = "replication")]
    let history = waiters.history(db, args);
    #[cfg(feature = "cluster")]
    if let Some(cluster) = delivery.waiters.cluster.as_ref()
        && cluster.paused()
        && session.may_write(args)
    {
        let pause = cluster.wait();
        delivery.deadlines.insert((pause.deadline(), slot));
        session.wait = Some(Box::new(session::Blocked::Pause(pause)));
        session.restore_asking(asking);
        session.register_wait(args, delivery, slot)?;
        *buffered = false;
        return Ok(SlowOutcome::Break);
    }
    let mut wire = WireReply {
        socket,
        release_tx,
        direct_allowed: !E::MAY_BLOCK && trailing,
        enabled: session.replies.enabled(),
        direct: None,
        borrowed_reply: false,
    };
    let (control, quit) = session.run_command(
        Command { db, args, slot },
        delivery,
        tx,
        #[cfg(feature = "replication")]
        history,
        &mut wire,
    )?;
    let WireReply {
        direct,
        borrowed_reply,
        ..
    } = wire;
    if session.wait.is_some() {
        session.register_wait(args, delivery, slot)?;
    } else {
        session.finish_command(tx, response_start);
    }
    Ok(SlowOutcome::Executed {
        direct,
        borrowed_reply,
        control,
        quit,
    })
}

#[cfg(test)]
#[path = "../../tests/unit/turn.rs"]
mod tests;
