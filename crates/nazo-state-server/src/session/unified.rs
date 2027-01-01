//! Unified command execution for Embedded and TCP entry points.
//!
//! All 25 core commands execute through `engine::execute_core_reply`, and all
//! remaining non-blocking `Route::Native` commands execute through the single
//! authoritative `engine::execute_native_unified` implementation — sharing
//! fine-grained capability isolation (`modes::SLOW_MODES` vs inline
//! `ACL_RESTRICTED`, `MEMORY_LIMIT`, `TRACKING`, `MONITOR`), unified command
//! completion (including Tracking one-shot `CACHING` consumption on inline
//! rejections), exact per-command TSC timing boundaries, Linux `SYS_membarrier`
//! pause admission, and thread-owned lazy `ThreadShard` diagnostics.
use super::{Session, Waiters};
use crate::client::tracking::TrackingCompletion;
use crate::{
    database::Database,
    diagnostics::{OBS_CPU_TRACKING, Sample as CpuSample, ThreadShard, Window, clock},
    engine::{self, Engine, FastCmd, ReadReply},
    modes,
    resp::Args,
};
use std::{io, sync::atomic::Ordering};

pub(crate) struct EmbeddedClock {
    pub last_ms_tsc: u64,
    pub ticks_1ms: u32,
    pub ticks_2us: u32,
    pub last_access_sec: u32,
}

pub(crate) struct UnifiedCtx<'a> {
    pub waiters: &'a Waiters,
    pub cpu: Option<&'a mut Window>,
    pub last_cmd_id: &'a mut u16,
    /// Pre-resolved thread-local diagnostics shard for TCP turns (avoids TLS
    /// lookup per pipelined command); `None` for single-shot embedded calls.
    pub shard: Option<&'a ThreadShard>,
    /// Pre-sampled per-turn CPU checkpoint for TCP turns (`Some(sample)` when
    /// `IS_TCP` and CPU tracking was sampled at turn entry).
    pub turn_cpu: Option<CpuSample>,
    /// Cached `clock::ready()` for TCP turns.
    pub tsc_ready: bool,
    /// Cached `clock::ticks_2us()` for TCP turns.
    pub ticks_2us: u64,
    /// Cached `pause::membarrier_enabled()` for this turn/call.
    pub membarrier: bool,
    /// Optional 1 ms TSC tick/sweep gate and cached access second for embedded
    /// connections (TCP reactors tick and refresh the access clock per poll turn).
    pub embedded_tick: Option<&'a mut EmbeddedClock>,
}

// Fields drop in declaration order: release monitor ownership before ending activity.
struct UnifiedAdmission<'a> {
    _monitor: Option<crate::client::pause::MonitorToken<'a>>,
    _activity: crate::client::pause::FastActivity<'a>,
    active: u32,
}

#[inline(always)]
fn admit_unified<'a>(
    db: &impl Engine,
    waiters: &'a Waiters,
    record: &'a crate::client::Record,
    membarrier: bool,
    touches_storage: impl FnOnce() -> bool,
) -> io::Result<Option<UnifiedAdmission<'a>>> {
    let activity = waiters.clients.fast_activity_with(record, membarrier);
    let mut active = waiters.modes.raw();
    let mut monitor = None;
    if active != 0 {
        if active & modes::MEM_UNINIT != 0 {
            init_memory_cold(db, waiters)?;
            active = waiters.modes.raw();
        }
        if active & modes::SLOW_MODES != 0 {
            return Ok(None);
        }
        if active & modes::MONITOR != 0 && touches_storage() {
            let Some(token) = waiters.clients.try_acquire_monitor() else {
                return Ok(None);
            };
            monitor = Some(token);
        }
    }
    Ok(Some(UnifiedAdmission {
        _monitor: monitor,
        _activity: activity,
        active,
    }))
}

impl Session {
    /// Attempt to execute `args` through the unified low-overhead execution path.
    ///
    /// Covers both the 25 core `FastCmd` commands and all non-blocking,
    /// single-command `Route::Native` data commands via the single authoritative
    /// engine implementation.
    ///
    /// Returns:
    /// - `Ok(true)`: command completely executed (or rejected inline by ACL/OOM),
    ///   reply written to `out` (or emitted via `emit`), tracking state finalized,
    ///   and diagnostics recorded.
    /// - `Ok(false)`: command or active instance mode requires the full slow
    ///   session path (`MULTI`/`EXEC`, `SUBSCRIBE`, control/blocking/MIGRATE/unknown
    ///   command, pause, shutdown, replication, cluster, or sentinel). The frame
    ///   is unconsumed and a postponed TCP frame can carry a retry barrier.
    #[inline(always)]
    pub(crate) fn try_execute_unified<const IS_TCP: bool, E: Engine>(
        &mut self,
        db: &E,
        args: Args<'_>,
        out: &mut Vec<u8>,
        ctx: &mut UnifiedCtx<'_>,
        emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>, crate::resp_codec::RespVersion) -> usize,
    ) -> io::Result<bool> {
        if !self.is_fast_plain() {
            return Ok(false);
        }
        let Some(cmd) = engine::fast_cmd(args.at(0)) else {
            return self.try_execute_unified_native::<IS_TCP, E>(db, args, out, ctx, emit);
        };
        let waiters = ctx.waiters;
        let Self {
            record,
            auth,
            last_client,
            db: db_id,
            version,
            id: client_id,
            ..
        } = self;
        let admission = admit_unified(db, waiters, record, ctx.membarrier, || {
            cmd.touches_storage()
        })?;
        #[cfg(feature = "lua")]
        let (_activity, _guard);
        let active = match &admission {
            Some(admission) => admission.active,
            #[cfg(feature = "lua")]
            None if IS_TCP => {
                _activity = waiters.clients.fast_activity_with(record, ctx.membarrier);
                let revision = waiters.deferred.revision();
                let active = waiters.modes.raw();
                if active & !(modes::ACL_RESTRICTED | modes::TRACKING) != modes::DEFERRED_COMMAND {
                    return Ok(false);
                }
                if cmd.touches_storage() {
                    let Some(guard) = waiters.deferred.independent(db, *db_id, cmd, args) else {
                        self.wait = Some(Box::new(super::Blocked::DeferredBarrier(
                            waiters.deferred.since(revision),
                        )));
                        return Ok(false);
                    };
                    _guard = guard;
                }
                active & !modes::DEFERRED_COMMAND
            }
            None => return Ok(false),
        };
        execute_unified_admitted::<IS_TCP, E>(
            record,
            auth,
            last_client,
            *db_id,
            *version,
            *client_id,
            db,
            cmd,
            args,
            out,
            ctx,
            active,
            emit,
        )
    }

    /// Execute a pipelined batch of plain 3-arg `SET key val` commands through the
    /// authoritative unified admission, access-control, and diagnostics boundary.
    /// Returns `Ok(committed_count)` (`0` when any non-trivial mode/observability is
    /// active or storage declines batching so the caller falls back to single-command execution).
    #[inline]
    pub(crate) fn try_execute_set_batch<E: Engine>(
        &mut self,
        db: &E,
        pairs: &[(&[u8], &[u8])],
        out: &mut Vec<u8>,
        ctx: &mut UnifiedCtx<'_>,
    ) -> io::Result<usize> {
        let waiters = ctx.waiters;
        if pairs.len() < 2
            || !self.is_fast_plain()
            || self.db != 0
            || waiters.modes.raw() != 0
            || !waiters.clients.diagnostics.allows_fast_batch()
        {
            return Ok(0);
        }
        let Some(admission) = admit_unified(db, waiters, &self.record, ctx.membarrier, || true)?
        else {
            return Ok(0);
        };
        if admission.active != 0 {
            return Ok(0);
        }
        let cmd = FastCmd::Set;
        let cmd_id = cmd.id();
        if *ctx.last_cmd_id != cmd_id {
            *ctx.last_cmd_id = cmd_id;
            self.record.note_command_id(usize::from(cmd_id));
        }
        let no_touch = self.record.no_touch.load(Ordering::Relaxed);
        let _access = no_touch.then(|| nazo_state::AccessNoTouch::client(true));
        let stats = &waiters.clients.diagnostics;
        let obs_flags = stats.obs_flags();
        let cpu_start = ctx.turn_cpu;
        let count = if ctx.tsc_ready {
            let t0 = clock::read_tsc();
            let count = db.put_many_borrowed_prefix(pairs)?;
            if count != 0 {
                let delta = clock::elapsed_ticks(t0, clock::read_tsc());
                out.reserve(count * 5);
                for _ in 0..count {
                    out.extend_from_slice(crate::resp::OK);
                }
                if let Some(fresh) = stats.record_fast_batch_ticks(
                    cmd,
                    &pairs[..count],
                    delta,
                    obs_flags,
                    ctx.ticks_2us,
                    &self.record,
                    cpu_start,
                    ctx.shard,
                ) {
                    ctx.turn_cpu = Some(fresh);
                }
            }
            count
        } else {
            let t0 = std::time::Instant::now();
            let count = db.put_many_borrowed_prefix(pairs)?;
            if count != 0 {
                let nanos = t0.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64;
                out.reserve(count * 5);
                for _ in 0..count {
                    out.extend_from_slice(crate::resp::OK);
                }
                if let Some(fresh) = stats.record_fast_batch_nanos(
                    cmd,
                    &pairs[..count],
                    nanos,
                    &self.record,
                    cpu_start,
                    ctx.shard,
                ) {
                    ctx.turn_cpu = Some(fresh);
                }
            }
            count
        };
        drop(admission);
        Ok(count)
    }

    /// Out-of-line unified path for all remaining non-blocking `Route::Native`
    /// commands (Hash, List, Set, ZSet, Stream, Bitmap, HLL, Geo, JSON, Vector,
    /// TimeSeries, probabilistic, string/key extensions). Keeps zero instruction
    /// and register overhead on the 25 core `FastCmd` hot path.
    #[inline(never)]
    fn try_execute_unified_native<const IS_TCP: bool, E: Engine>(
        &mut self,
        db: &E,
        args: Args<'_>,
        out: &mut Vec<u8>,
        ctx: &mut UnifiedCtx<'_>,
        emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>, crate::resp_codec::RespVersion) -> usize,
    ) -> io::Result<bool> {
        let mut scratch = [0_u8; 32];
        let Some(name) = engine::command_word(args.at(0), &mut scratch) else {
            return Ok(false);
        };
        // The previous ID comes from a core or native command. Slow-path
        // handoffs clear it. Only reuse the route for the same complete verb
        // in the same catalog. Admission and execution still run on every call.
        #[cfg(feature = "sentinel")]
        if crate::sentinel::enabled() {
            return Ok(false);
        }
        // Check eviction metadata support after authorization. The session
        // also parks the client while the maintenance thread checkpoints.
        #[cfg(feature = "disk")]
        if E::DISK && matches!(name, b"BLESS" | b"OBJECT" | b"NZCHECKPOINT") {
            return Ok(false);
        }
        let last = *ctx.last_cmd_id;
        let previous = crate::commands::metadata::names()
            .get(usize::from(last))
            .filter(|m| !m.family && m.lookup.as_bytes().eq_ignore_ascii_case(name));
        let (cmd_id, metadata) = if let Some(row) = previous {
            (last, row)
        } else {
            if super::route::classify_word(name) != super::route::Route::Native
                || matches!(name, b"MIGRATE" | b"PSYNC" | b"SYNC")
            {
                return Ok(false);
            }
            let Some((id, row)) = crate::commands::metadata::resolve(args) else {
                return Ok(false);
            };
            // Unknown family subcommands use the slow path's error and stats rules.
            if row.family && !row.lookup.contains('|') {
                return Ok(false);
            }
            (id, row)
        };
        let waiters = ctx.waiters;
        let Self {
            record,
            auth,
            last_client,
            db: db_id,
            version,
            id: client_id,
            ..
        } = self;
        let Some(admission) = admit_unified(db, waiters, record, ctx.membarrier, || true)? else {
            return Ok(false);
        };
        let mut emit_once = Some(emit);
        let direct = std::cell::Cell::new(0_usize);
        let ver = *version;
        let mut dyn_emit = |out: &mut Vec<u8>, reply: ReadReply<'_>| {
            if let Some(f) = emit_once.take() {
                direct.set(f(out, reply, ver));
            }
        };
        let result = execute_native_admitted::<IS_TCP, E>(
            record,
            auth,
            last_client,
            *db_id,
            ver,
            *client_id,
            db,
            name,
            cmd_id,
            metadata.writes,
            metadata.deny_oom,
            args,
            out,
            ctx,
            admission.active,
            &mut dyn_emit,
            &direct,
        );
        drop(admission);
        result
    }
}

#[inline(always)]
fn measured_reply(out: &[u8], start: usize, direct: usize) -> (&[u8], usize) {
    if direct != 0 {
        (&[], direct)
    } else {
        (out.get(start..).unwrap_or_default(), 0)
    }
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn execute_unified_admitted<const IS_TCP: bool, E: Engine>(
    record: &std::sync::Arc<crate::client::Record>,
    auth: &mut crate::acl::Auth,
    last_client: &mut bool,
    db_id: u64,
    version: crate::resp_codec::RespVersion,
    client_id: i64,
    db: &E,
    cmd: FastCmd,
    args: Args<'_>,
    out: &mut Vec<u8>,
    ctx: &mut UnifiedCtx<'_>,
    active: u32,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>, crate::resp_codec::RespVersion) -> usize,
) -> io::Result<bool> {
    let waiters = ctx.waiters;
    let Some(CommandStart {
        start,
        tracking,
        ticks,
    }) = ctx.begin_command::<IS_TCP>(
        record,
        auth,
        last_client,
        client_id,
        db,
        cmd.id(),
        out,
        active,
        || InlineCommand {
            args,
            is_write: cmd.is_write(),
            deny_oom: cmd.deny_oom(),
        },
    )?
    else {
        return Ok(true);
    };
    let named = ctx.database(db, db_id);
    let stats = &waiters.clients.diagnostics;
    if let Some(CommandTicks {
        t0,
        embedded_sec,
        ticks_2us,
        obs_flags,
        cpu_start,
    }) = ticks
    {
        let direct = execute_scoped::<IS_TCP, E>(
            &named,
            cmd,
            args,
            out,
            version,
            waiters,
            record,
            tracking,
            embedded_sec,
            emit,
        )?;
        let t1 = clock::read_tsc();
        if (active & modes::MONITOR) != 0 {
            feed_monitor_cold(waiters, record, args, db_id);
        }
        let delta = clock::elapsed_ticks(t0, t1);
        let (reply_slice, extra_bytes) =
            measured_reply(out, start, if IS_TCP { direct } else { 0 });
        if let Some(fresh) = stats.record_fast_ticks(
            cmd,
            delta,
            obs_flags,
            ticks_2us,
            args,
            reply_slice,
            extra_bytes,
            record,
            cpu_start,
            if IS_TCP { ctx.shard } else { None },
        ) && IS_TCP
        {
            ctx.turn_cpu = Some(fresh);
        }
        Ok(true)
    } else {
        execute_unified_instant::<IS_TCP, E>(
            waiters, record, ctx, &named, db, cmd, args, version, start, out, tracking, active,
            db_id, emit,
        )?;
        Ok(true)
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_native_admitted<const IS_TCP: bool, E: Engine>(
    record: &std::sync::Arc<crate::client::Record>,
    auth: &mut crate::acl::Auth,
    last_client: &mut bool,
    db_id: u64,
    version: crate::resp_codec::RespVersion,
    client_id: i64,
    db: &E,
    name: &[u8],
    cmd_id: u16,
    is_write: bool,
    deny_oom: bool,
    args: Args<'_>,
    out: &mut Vec<u8>,
    ctx: &mut UnifiedCtx<'_>,
    active: u32,
    emit: &mut dyn FnMut(&mut Vec<u8>, ReadReply<'_>),
    direct: &std::cell::Cell<usize>,
) -> io::Result<bool> {
    let waiters = ctx.waiters;
    let Some(CommandStart {
        start,
        tracking,
        ticks,
    }) = ctx.begin_command::<IS_TCP>(
        record,
        auth,
        last_client,
        client_id,
        db,
        cmd_id,
        out,
        active,
        || InlineCommand {
            args,
            is_write,
            deny_oom,
        },
    )?
    else {
        return Ok(true);
    };
    let named = ctx.database(db, db_id);
    let stats = &waiters.clients.diagnostics;
    if let Some(CommandTicks {
        t0,
        embedded_sec,
        ticks_2us,
        obs_flags,
        cpu_start,
    }) = ticks
    {
        execute_native_scoped::<IS_TCP, E>(
            &named,
            name,
            args,
            out,
            version,
            waiters,
            record,
            tracking,
            embedded_sec,
            emit,
        )?;
        let t1 = clock::read_tsc();
        if (active & modes::MONITOR) != 0 {
            feed_monitor_cold(waiters, record, args, db_id);
        }
        let delta = clock::elapsed_ticks(t0, t1);
        let (reply_slice, extra_bytes) =
            measured_reply(out, start, if IS_TCP { direct.get() } else { 0 });
        if let Some(fresh) = stats.record_extra_ticks(
            cmd_id,
            delta,
            obs_flags,
            ticks_2us,
            args,
            reply_slice,
            extra_bytes,
            record,
            cpu_start,
            if IS_TCP { ctx.shard } else { None },
        ) && IS_TCP
        {
            ctx.turn_cpu = Some(fresh);
        }
        Ok(true)
    } else {
        let (now, cpu_start) = ctx.begin_instant::<IS_TCP>(db, record)?;
        execute_native_scoped::<IS_TCP, E>(
            &named, name, args, out, version, waiters, record, tracking, None, emit,
        )?;
        let nanos = clock::duration_nanos(now.elapsed());
        if (active & modes::MONITOR) != 0 {
            feed_monitor_cold(waiters, record, args, db_id);
        }
        let (reply_slice, extra_bytes) = measured_reply(out, start, direct.get());
        if let Some(fresh) = stats.record_extra_nanos(
            cmd_id,
            nanos,
            args,
            reply_slice,
            extra_bytes,
            record,
            cpu_start,
        ) && IS_TCP
        {
            ctx.turn_cpu = Some(fresh);
        }
        Ok(true)
    }
}

struct CommandStart {
    start: usize,
    tracking: InlineTracking,
    ticks: Option<CommandTicks>,
}

struct CommandTicks {
    t0: u64,
    embedded_sec: Option<u32>,
    ticks_2us: u64,
    obs_flags: u8,
    cpu_start: Option<CpuSample>,
}

struct InlineCommand<'a> {
    args: Args<'a>,
    is_write: bool,
    deny_oom: bool,
}

enum InlineTracking {
    Off,
    Write,
    Client,
}

#[cold]
#[allow(clippy::too_many_arguments)]
fn check_inline_modes<E: Engine>(
    record: &std::sync::Arc<crate::client::Record>,
    auth: &mut crate::acl::Auth,
    client_id: i64,
    db: &E,
    command: InlineCommand<'_>,
    out: &mut Vec<u8>,
    start: usize,
    waiters: &Waiters,
    active: u32,
) -> io::Result<Option<InlineTracking>> {
    let InlineCommand {
        args,
        is_write,
        deny_oom,
    } = command;
    let client_tracks = (active & modes::TRACKING) != 0 && record.tracking.load(Ordering::Relaxed);
    let acl_denied = (active & modes::ACL_RESTRICTED) != 0 && !auth.unrestricted() && {
        auth.set_client_id(client_id);
        !auth.authorize(&waiters.acl, args, out)
    };
    let oom_denied = !acl_denied
        && (active & modes::MEMORY_LIMIT) != 0
        && waiters.memory.preflight(db, waiters)?.oom()
        && deny_oom;
    if oom_denied {
        crate::resp::error(
            out,
            "-OOM command not allowed when used memory > 'maxmemory'.",
        );
    }
    if acl_denied || oom_denied {
        waiters
            .clients
            .diagnostics
            .reject(args, out.get(start..).unwrap_or_default());
        if client_tracks {
            record.complete_tracking(TrackingCompletion::ORDINARY);
        }
        return Ok(None);
    }
    Ok(Some(if client_tracks {
        InlineTracking::Client
    } else if active & modes::TRACKING != 0 && is_write {
        InlineTracking::Write
    } else {
        InlineTracking::Off
    }))
}

#[cold]
fn feed_monitor_cold(waiters: &Waiters, record: &crate::client::Record, args: Args<'_>, db: u64) {
    waiters
        .clients
        .diagnostics
        .monitors
        .feed(record, args, Some(db));
}

#[cold]
fn init_memory_cold(db: &impl Engine, waiters: &Waiters) -> io::Result<()> {
    waiters.memory.initialize(db)
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn execute_scoped<const IS_TCP: bool, E: Engine>(
    named: &Database<'_, E>,
    cmd: FastCmd,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: crate::resp_codec::RespVersion,
    waiters: &Waiters,
    record: &std::sync::Arc<crate::client::Record>,
    tracking: InlineTracking,
    embedded_sec: Option<u32>,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>, crate::resp_codec::RespVersion) -> usize,
) -> io::Result<usize> {
    if !cmd.touches_storage() && matches!(tracking, InlineTracking::Off) {
        return engine::execute_core_reply(named, cmd, args, out, version, emit);
    }
    let _clock = cmd
        .needs_command_clock(args.len())
        .then(crate::command_clock::CommandClock::enter);
    let _access = enter_access::<IS_TCP>(record, embedded_sec);
    // Only capture the command arguments when tracking needs them.
    if matches!(tracking, InlineTracking::Off) {
        return engine::execute_core_reply(named, cmd, args, out, version, emit);
    }
    with_tracking::<E, _>(waiters, record, args, tracking, || {
        engine::execute_core_reply(named, cmd, args, out, version, emit)
    })
}

#[inline(always)]
fn enter_access<const IS_TCP: bool>(
    record: &crate::client::Record,
    embedded_sec: Option<u32>,
) -> (Option<impl Drop>, Option<impl Drop>) {
    let clock = if !IS_TCP {
        embedded_sec.map(nazo_state::AccessConfig::enter_clock)
    } else {
        None
    };
    let no_touch = record.no_touch.load(Ordering::Relaxed);
    let access = (no_touch || (!IS_TCP && nazo_state::AccessNoTouch::is_active()))
        .then(|| nazo_state::AccessNoTouch::client(no_touch));
    // Tuple fields drop in order, restoring the clock last.
    (access, clock)
}

#[cold]
fn with_tracking<E: Engine, T>(
    waiters: &Waiters,
    record: &std::sync::Arc<crate::client::Record>,
    args: Args<'_>,
    tracking: InlineTracking,
    execute: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    let _scope = waiters.tracking.enter(record, false);
    let read = matches!(tracking, InlineTracking::Client)
        .then(|| crate::client::tracking::read(args, E::STAGED));
    let result = execute();
    if let Some(read) = read {
        read.finish(result.is_ok());
        record.complete_tracking(TrackingCompletion::ORDINARY);
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn execute_native_scoped<const IS_TCP: bool, E: Engine>(
    named: &Database<'_, E>,
    name: &[u8],
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: crate::resp_codec::RespVersion,
    waiters: &Waiters,
    record: &std::sync::Arc<crate::client::Record>,
    tracking: InlineTracking,
    embedded_sec: Option<u32>,
    emit: &mut dyn FnMut(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<()> {
    let _clock = crate::command_clock::CommandClock::enter();
    let _access = enter_access::<IS_TCP>(record, embedded_sec);
    if matches!(tracking, InlineTracking::Off) {
        return engine::execute_native_unified(named, name, args, out, version, emit);
    }
    with_tracking::<E, _>(waiters, record, args, tracking, || {
        engine::execute_native_unified(named, name, args, out, version, emit)
    })
}

impl<'a> UnifiedCtx<'a> {
    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn begin_command<'cmd, const IS_TCP: bool>(
        &mut self,
        record: &std::sync::Arc<crate::client::Record>,
        auth: &mut crate::acl::Auth,
        last_client: &mut bool,
        client_id: i64,
        db: &impl Engine,
        cmd_id: u16,
        out: &mut Vec<u8>,
        active: u32,
        command: impl FnOnce() -> InlineCommand<'cmd>,
    ) -> io::Result<Option<CommandStart>> {
        let start = if IS_TCP { out.len() } else { 0 };
        if *self.last_cmd_id != cmd_id {
            *self.last_cmd_id = cmd_id;
            record.note_command_id(usize::from(cmd_id));
        }
        *last_client = false;
        let tracking = if active & !modes::MONITOR == 0 {
            InlineTracking::Off
        } else {
            let Some(tracking) = check_inline_modes(
                record,
                auth,
                client_id,
                db,
                command(),
                out,
                start,
                self.waiters,
                active,
            )?
            else {
                return Ok(None);
            };
            tracking
        };
        let ticks =
            self.begin_ticks::<IS_TCP>(db, record)?
                .map(|(mut t0, embedded_sec, ticks_2us)| {
                    let obs_flags = self.waiters.clients.diagnostics.obs_flags();
                    let cpu_start = self.sample_cpu::<IS_TCP>(obs_flags, &mut t0);
                    CommandTicks {
                        t0,
                        embedded_sec,
                        ticks_2us,
                        obs_flags,
                        cpu_start,
                    }
                });
        Ok(Some(CommandStart {
            start,
            tracking,
            ticks,
        }))
    }

    fn begin_instant<const IS_TCP: bool>(
        &mut self,
        db: &impl Engine,
        record: &crate::client::Record,
    ) -> io::Result<(std::time::Instant, Option<CpuSample>)> {
        let mut now = std::time::Instant::now();
        if !IS_TCP
            && self.embedded_tick.is_some()
            && observe_and_sweep(db, self.waiters, record, now)?
        {
            now = std::time::Instant::now();
        }
        let sample = if IS_TCP {
            self.turn_cpu
        } else if let Some(cpu) = self.cpu.as_deref_mut() {
            cpu.start(self.waiters.clients.diagnostics.cpu_tracking_enabled(), now)
        } else {
            None
        };
        Ok((now, sample))
    }

    fn database<'db, E: Engine>(&self, db: &'db E, db_id: u64) -> Database<'db, E>
    where
        'a: 'db,
    {
        Database::new(db, db_id).with_waiters(self.waiters)
    }

    #[inline(always)]
    fn sample_cpu<const IS_TCP: bool>(&mut self, obs_flags: u8, t0: &mut u64) -> Option<CpuSample> {
        if IS_TCP {
            self.turn_cpu
        } else if (obs_flags & OBS_CPU_TRACKING) != 0
            && let Some(cpu) = self.cpu.as_deref_mut()
        {
            cpu.start_ticks(true, t0, clock::ticks_8us())
        } else {
            None
        }
    }

    #[inline(always)]
    fn begin_ticks<const IS_TCP: bool>(
        &mut self,
        db: &impl Engine,
        record: &crate::client::Record,
    ) -> io::Result<Option<(u64, Option<u32>, u64)>> {
        let tsc_ready = if IS_TCP {
            self.tsc_ready
        } else if let Some(emb) = self.embedded_tick.as_deref()
            && emb.ticks_2us != 0
        {
            true
        } else {
            clock::ready()
        };
        if tsc_ready {
            let mut t0 = clock::read_tsc();
            let (embedded_sec, ticks_2us) =
                if !IS_TCP && let Some(emb) = self.embedded_tick.as_deref_mut() {
                    if emb.ticks_2us == 0
                        || clock::elapsed_ticks(emb.last_ms_tsc, t0) >= u64::from(emb.ticks_1ms)
                    {
                        tick_and_sweep_tsc(emb, db, self.waiters, record, &mut t0)?;
                    }
                    (Some(emb.last_access_sec), u64::from(emb.ticks_2us))
                } else {
                    (
                        None,
                        if IS_TCP {
                            self.ticks_2us
                        } else {
                            clock::ticks_2us()
                        },
                    )
                };
            Ok(Some((t0, embedded_sec, ticks_2us)))
        } else {
            Ok(None)
        }
    }
}

fn observe_and_sweep(
    db: &impl Engine,
    waiters: &Waiters,
    record: &crate::client::Record,
    now: std::time::Instant,
) -> io::Result<bool> {
    let elapsed = waiters.clients.tick(now);
    waiters.clients.observe(record);
    sweep_if_due(db, waiters, elapsed)
}

// Embedded runtimes have no background worker. One connection performs
// bounded maintenance on behalf of the runtime each second.
pub(crate) fn sweep_if_due(db: &impl Engine, waiters: &Waiters, elapsed: u64) -> io::Result<bool> {
    let next = waiters.embedded_sweep.load(Ordering::Relaxed);
    if elapsed >= next
        && waiters
            .embedded_sweep
            .compare_exchange(
                next,
                elapsed.saturating_add(1000),
                Ordering::Relaxed,
                Ordering::Relaxed,
            )
            .is_ok()
    {
        crate::runtime::sweep(db, waiters)?;
        return Ok(true);
    }
    Ok(false)
}

#[cold]
fn tick_and_sweep_tsc(
    emb: &mut EmbeddedClock,
    db: &impl Engine,
    waiters: &Waiters,
    record: &crate::client::Record,
    t0: &mut u64,
) -> io::Result<()> {
    let now = std::time::Instant::now();
    emb.ticks_1ms = u32::try_from(clock::ticks_1ms()).unwrap_or(u32::MAX).max(1);
    emb.ticks_2us = u32::try_from(clock::ticks_2us()).unwrap_or(u32::MAX).max(1);
    emb.last_access_sec = nazo_state::AccessConfig::sample_clock();
    observe_and_sweep(db, waiters, record, now)?;
    *t0 = clock::read_tsc();
    emb.last_ms_tsc = *t0;
    Ok(())
}

#[cold]
#[allow(clippy::too_many_arguments)]
fn execute_unified_instant<const IS_TCP: bool, E: Engine>(
    waiters: &Waiters,
    record: &std::sync::Arc<crate::client::Record>,
    ctx: &mut UnifiedCtx<'_>,
    named: &Database<'_, E>,
    db: &E,
    cmd: FastCmd,
    args: Args<'_>,
    version: crate::resp_codec::RespVersion,
    start: usize,
    out: &mut Vec<u8>,
    tracking: InlineTracking,
    active: u32,
    db_id: u64,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>, crate::resp_codec::RespVersion) -> usize,
) -> io::Result<()> {
    let stats = &waiters.clients.diagnostics;
    let (now, cpu_start) = ctx.begin_instant::<IS_TCP>(db, record)?;
    let direct = execute_scoped::<IS_TCP, E>(
        named, cmd, args, out, version, waiters, record, tracking, None, emit,
    )?;
    let nanos = clock::duration_nanos(now.elapsed());
    if (active & modes::MONITOR) != 0 {
        feed_monitor_cold(waiters, record, args, db_id);
    }
    let (reply_slice, direct) = measured_reply(out, start, direct);
    if let Some(fresh) =
        stats.record_fast_nanos(cmd, nanos, args, reply_slice, direct, record, cpu_start)
        && IS_TCP
    {
        ctx.turn_cpu = Some(fresh);
    }
    Ok(())
}
