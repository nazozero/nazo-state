//! A session owns the command. Its caller owns waiting, transport and delivery.
use super::{Delivery, Session, Waiters};
use crate::{
    client::{Record, pause::Admission},
    database::Database,
    diagnostics,
    engine::{self, Engine, ReadReply},
    resp::Args,
    resp_codec::RespVersion,
};
use std::io;

pub(crate) trait Reply {
    /// Return bytes delivered outside the output buffer.
    fn emit(&mut self, out: &mut Vec<u8>, reply: ReadReply<'_>, version: RespVersion) -> usize {
        reply.append(out, version);
        0
    }
    fn failed(&mut self, _out: &mut Vec<u8>, _start: usize, error: io::Error) -> io::Result<bool> {
        Err(error)
    }
}

pub(crate) struct Command<'a, E> {
    pub db: &'a E,
    pub args: Args<'a>,
    pub slot: usize,
    /// True only for a TCP command after the configured cluster router admitted it.
    pub cluster_routed: bool,
}

#[cfg(feature = "replication")]
type History<'a> = (
    std::sync::MutexGuard<'a, crate::replication::primary::State>,
    i64,
);

#[cfg(feature = "replication")]
impl Waiters {
    /// Role and history controls must remain reachable while a writer owns history.
    pub(crate) fn history(&self, db: &impl Engine, args: Args<'_>) -> Option<History<'_>> {
        let mut history = self.primary.lock_if_active_unless(|| {
            self.search_unlocked(args)
                || crate::persistence::unlocked(args)
                || crate::acknowledgement::is_wait(args.at(0))
                || [
                    b"ROLE".as_slice(),
                    b"INFO",
                    b"REPLICAOF",
                    b"SLAVEOF",
                    b"CLUSTER",
                ]
                .iter()
                .any(|s| s.eq_ignore_ascii_case(args.at(0)))
        })?;
        self.primary.preflight(&mut history, db);
        let offset = history.offset();
        Some((history, offset))
    }
}

impl Session {
    #[inline]
    pub(crate) fn accept(&mut self, waiters: &Waiters, args: Args<'_>, out: &mut Vec<u8>) -> bool {
        let start = out.len();
        if self.authorize(&waiters.acl, args, out) {
            return true;
        }
        self.poison();
        diagnostics::rejected(args, &out[start..]);
        false
    }

    #[inline]
    pub(crate) fn admit<'a>(
        &self,
        waiters: &'a Waiters,
        record: &'a Record,
        args: Args<'_>,
    ) -> Admission<'a> {
        waiters
            .clients
            .admit_command(record, self.pause_barrier(args), || {
                self.pause_classification(args)
            })
    }

    #[cfg(feature = "replication")]
    #[inline]
    pub(crate) fn replica_permits(
        &mut self,
        #[cfg_attr(not(feature = "lua"), allow(unused_variables))] db: &impl Engine,
        waiters: &Waiters,
        args: Args<'_>,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        let start = out.len();
        #[cfg(feature = "lua")]
        if waiters.follower.active() && crate::scripting::is_invocation(args.at(0)) {
            if let Some(reason) = crate::scripting::replica_script_rejection(db, waiters, args)? {
                self.poison();
                crate::resp::error(out, reason);
                diagnostics::rejected(args, &out[start..]);
                return Ok(false);
            }
            return Ok(true);
        }
        if waiters.follower.active() && crate::commands::replica_write(args) {
            self.reject_replica_write(out);
        } else if !waiters.follower.permits(args) {
            self.poison();
            crate::resp::error(out, crate::replication::follower::STALE_ERROR);
        } else {
            return Ok(true);
        }
        diagnostics::rejected(args, &out[start..]);
        Ok(false)
    }

    #[inline]
    pub(crate) fn memory_permits(
        &mut self,
        db: &impl Engine,
        waiters: &Waiters,
        args: Args<'_>,
        out: &mut Vec<u8>,
    ) -> io::Result<Option<crate::memory_controls::Pressure>> {
        let pressure = waiters.memory.preflight(db, waiters)?;
        if pressure.oom() && self.deny_oom(db, waiters, args)? {
            let start = out.len();
            self.reject_oom(args, out);
            diagnostics::rejected(args, &out[start..]);
            return Ok(None);
        }
        Ok(Some(pressure))
    }

    /// Admission stays live in the caller until it registers a wait or finishes the reply.
    /// The caller must release admission before blocking or returning to the reactor.
    pub(crate) fn run_command<E: Engine>(
        &mut self,
        command: Command<'_, E>,
        delivery: &mut Delivery<'_>,
        out: &mut Vec<u8>,
        #[cfg(feature = "replication")] history: Option<History<'_>>,
        reply: &mut impl Reply,
    ) -> io::Result<(bool, bool)> {
        let _access = self.record.access_scope();
        let Command {
            db,
            args,
            slot,
            cluster_routed,
        } = command;
        let mut scratch = [0; 32];
        let word = engine::command_word(args.at(0), &mut scratch);
        let plain = self.transaction.is_none()
            && self.sub.is_none()
            && self.shard_sub.is_none()
            && word.is_none_or(|name| {
                super::route::classify_word(name) == super::route::Route::Native
            });
        let waiters = delivery.waiters;
        let start = out.len();
        let named = Database::new(db, self.db).with_waiters(waiters);
        #[cfg(feature = "replication")]
        let effect_db = self.db;
        #[cfg(feature = "replication")]
        let effects = crate::replication::effects::Command::capture(&named, effect_db, args);
        let tracking = waiters.tracking.enter(&self.record, !plain);
        let observation = diagnostics::Probe::start(args);
        let mut direct = 0;
        let mut control = false;
        let mut reply_start = start;
        let mut result = Ok(false);
        if !plain {
            if let Some(transaction) =
                self.transaction(db, args, out, delivery, slot, cluster_routed)
            {
                control = true;
                result = transaction.map(|()| false);
                if result.is_err() {
                    reply_start = out.len();
                }
            } else {
                control = self.control(db, args, out, delivery, slot, cluster_routed)?;
            }
        }
        #[cfg(feature = "disk")]
        if !control && E::DISK && word == Some(b"NZCHECKPOINT") && args.len() == 1 {
            control = true;
            let done = std::sync::Arc::new(std::sync::OnceLock::new());
            let pending = done.clone();
            let client = std::sync::Arc::downgrade(&self.record);
            match db.submit_checkpoint(Box::new(move |result| {
                let _ = done.set(result);
                if let Some(client) = client.upgrade() {
                    client.wake();
                }
            })) {
                Ok(()) => self.wait = Some(super::Blocked::Checkpoint(pending).into_wait()),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    crate::resp::error(out, "-TRYAGAIN checkpoint already queued");
                }
                Err(e) => result = Err(e),
            }
        }
        if !control {
            let version = self.version;
            result = engine::execute_observed::<false, _>(
                &named,
                args,
                word,
                out,
                version,
                |out, value| {
                    direct = reply.emit(out, value, version);
                },
            );
        }
        let result = result.or_else(|error| reply.failed(out, reply_start, error));
        #[cfg(feature = "replication")]
        if let Some(command) = effects {
            command.finish(
                &named,
                effect_db,
                args,
                out.get(reply_start..).unwrap_or_default(),
            );
        }
        #[cfg(feature = "replication")]
        if let Some((mut history, before)) = history {
            let offset = waiters.primary.capture(&mut history, db);
            if before != offset {
                self.settings.get_or_insert_default().write_offset = offset;
            }
        }
        drop(tracking);
        let quit = result?;
        if out.get(start..) == Some(b"+QUEUED\r\n")
            || match self.blocked() {
                #[cfg(feature = "timeseries")]
                Some(super::Blocked::Timeseries(_)) => true,
                #[cfg(all(feature = "search", feature = "cluster"))]
                Some(super::Blocked::Search(_)) => true,
                _ => false,
            }
        {
            observation.cancel();
        } else if let Some(state) = self.wait.as_mut() {
            state.stats = observation.park(args);
        } else if direct != 0 {
            observation.finish(args, &[], direct);
        } else {
            observation.finish(args, out.get(start..).unwrap_or_default(), 0);
        }
        if self.wait.is_some() {
            self.register_wait(delivery, slot)?;
        }
        Ok((control, quit))
    }
}
