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
    ///   command, pause, shutdown, replication, cluster, or sentinel). No state
    ///   or output was mutated.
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
        let activity = waiters.clients.fast_activity_with(record, ctx.membarrier);
        let mut active = waiters.modes.raw();
        let monitor_token = if active != 0 {
            if (active & modes::MEM_UNINIT) != 0 {
                init_memory_cold(db, waiters)?;
                active = waiters.modes.raw();
            }
            if (active & modes::SLOW_MODES) != 0 {
                drop(activity);
                return Ok(false);
            }
            if (active & modes::MONITOR) != 0 && cmd.touches_storage() {
                match waiters.clients.try_acquire_monitor() {
                    Some(token) => Some(token),
                    None => {
                        drop(activity);
                        return Ok(false);
                    }
                }
            } else {
                None
            }
        } else {
            None
        };
        let result = execute_unified_admitted::<IS_TCP, E>(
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
        );
        drop(monitor_token);
        drop(activity);
        result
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
        if super::route::classify_word(name) != super::route::Route::Native
            || matches!(name, b"MIGRATE" | b"PSYNC" | b"SYNC")
        {
            return Ok(false);
        }
        // The previous ID is a hint only. Check the complete verb in the
        // active catalog. Families still need their subcommand resolved.
        let last = usize::from(*ctx.last_cmd_id);
        let previous = crate::commands::metadata::names()
            .get(last)
            .filter(|m| !m.family && m.lookup.as_bytes().eq_ignore_ascii_case(name));
        let Some((cmd_index, metadata)) = previous
            .map(|m| (last, m))
            .or_else(|| crate::commands::metadata::resolve(args))
        else {
            return Ok(false);
        };
        // Bare or unknown family subcommands keep the slow path's error/stats rules.
        if metadata.family && !metadata.lookup.contains('|') {
            return Ok(false);
        }
        let Ok(cmd_id) = u16::try_from(cmd_index) else {
            return Ok(false);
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
        let activity = waiters.clients.fast_activity_with(record, ctx.membarrier);
        let mut active = waiters.modes.raw();
        let monitor_token = if active != 0 {
            if (active & modes::MEM_UNINIT) != 0 {
                init_memory_cold(db, waiters)?;
                active = waiters.modes.raw();
            }
            if (active & modes::SLOW_MODES) != 0 {
                drop(activity);
                return Ok(false);
            }
            if (active & modes::MONITOR) != 0 {
                match waiters.clients.try_acquire_monitor() {
                    Some(token) => Some(token),
                    None => {
                        drop(activity);
                        return Ok(false);
                    }
                }
            } else {
                None
            }
        } else {
            None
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
            active,
            &mut dyn_emit,
            &direct,
        );
        drop(monitor_token);
        drop(activity);
        result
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
    let start = if IS_TCP { out.len() } else { 0 };
    let cmd_id = cmd.id();
    if *ctx.last_cmd_id != cmd_id {
        *ctx.last_cmd_id = cmd_id;
        record.note_command_id(usize::from(cmd_id));
    }
    *last_client = false;

    // Capability-isolated inline checks: only active features execute, and
    // unrelated commands/connections pay zero slow-path penalty.
    let mut need_tracking = false;
    let mut self_tracking = false;
    if (active & !modes::MONITOR) != 0
        && !check_inline_modes(
            record,
            auth,
            client_id,
            db,
            cmd.is_write(),
            cmd.deny_oom(),
            args,
            out,
            start,
            waiters,
            active,
            &mut need_tracking,
            &mut self_tracking,
        )?
    {
        return Ok(true);
    }

    let named = Database::new(db, db_id).with_waiters(waiters);
    let stats = &waiters.clients.diagnostics;
    let tsc_ready = if IS_TCP {
        ctx.tsc_ready
    } else if let Some(emb) = ctx.embedded_tick.as_deref()
        && emb.ticks_2us != 0
    {
        true
    } else {
        clock::ready()
    };
    if tsc_ready {
        let mut t0 = clock::read_tsc();
        let (embedded_sec, ticks_2us) =
            if !IS_TCP && let Some(emb) = ctx.embedded_tick.as_deref_mut() {
                if emb.ticks_2us == 0
                    || clock::elapsed_ticks(emb.last_ms_tsc, t0) >= u64::from(emb.ticks_1ms)
                {
                    tick_and_sweep_tsc(emb, db, waiters, record, &mut t0)?;
                }
                (Some(emb.last_access_sec), u64::from(emb.ticks_2us))
            } else {
                (
                    None,
                    if IS_TCP {
                        ctx.ticks_2us
                    } else {
                        clock::ticks_2us()
                    },
                )
            };
        let obs_flags = stats.obs_flags();
        let cpu_start = if IS_TCP {
            ctx.turn_cpu
        } else if (obs_flags & OBS_CPU_TRACKING) != 0
            && let Some(cpu) = ctx.cpu.as_deref_mut()
        {
            cpu.start_ticks(true, &mut t0, clock::ticks_8us())
        } else {
            None
        };
        let direct = execute_scoped::<IS_TCP, E>(
            &named,
            cmd,
            args,
            out,
            version,
            waiters,
            record,
            need_tracking,
            self_tracking,
            embedded_sec,
            emit,
        )?;
        let t1 = clock::read_tsc();
        if (active & modes::MONITOR) != 0 {
            feed_monitor_cold(waiters, record, args, db_id);
        }
        let delta = clock::elapsed_ticks(t0, t1);
        let (reply_slice, extra_bytes) = if IS_TCP && direct != 0 {
            (&[][..], direct)
        } else if IS_TCP {
            (out.get(start..).unwrap_or_default(), 0)
        } else {
            (out.as_slice(), 0)
        };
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
            waiters,
            record,
            ctx,
            &named,
            db,
            cmd,
            args,
            version,
            start,
            out,
            need_tracking,
            self_tracking,
            active,
            db_id,
            emit,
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
    let start = if IS_TCP { out.len() } else { 0 };
    if *ctx.last_cmd_id != cmd_id {
        *ctx.last_cmd_id = cmd_id;
        record.note_command_id(usize::from(cmd_id));
    }
    *last_client = false;

    let mut need_tracking = false;
    let mut self_tracking = false;
    if (active & !modes::MONITOR) != 0
        && !check_inline_modes(
            record,
            auth,
            client_id,
            db,
            is_write,
            deny_oom,
            args,
            out,
            start,
            waiters,
            active,
            &mut need_tracking,
            &mut self_tracking,
        )?
    {
        return Ok(true);
    }

    let named = Database::new(db, db_id).with_waiters(waiters);
    let stats = &waiters.clients.diagnostics;
    let tsc_ready = if IS_TCP {
        ctx.tsc_ready
    } else if let Some(emb) = ctx.embedded_tick.as_deref()
        && emb.ticks_2us != 0
    {
        true
    } else {
        clock::ready()
    };
    if tsc_ready {
        let mut t0 = clock::read_tsc();
        let (embedded_sec, ticks_2us) =
            if !IS_TCP && let Some(emb) = ctx.embedded_tick.as_deref_mut() {
                if emb.ticks_2us == 0
                    || clock::elapsed_ticks(emb.last_ms_tsc, t0) >= u64::from(emb.ticks_1ms)
                {
                    tick_and_sweep_tsc(emb, db, waiters, record, &mut t0)?;
                }
                (Some(emb.last_access_sec), u64::from(emb.ticks_2us))
            } else {
                (
                    None,
                    if IS_TCP {
                        ctx.ticks_2us
                    } else {
                        clock::ticks_2us()
                    },
                )
            };
        let obs_flags = stats.obs_flags();
        let cpu_start = if IS_TCP {
            ctx.turn_cpu
        } else if (obs_flags & OBS_CPU_TRACKING) != 0
            && let Some(cpu) = ctx.cpu.as_deref_mut()
        {
            cpu.start_ticks(true, &mut t0, clock::ticks_8us())
        } else {
            None
        };
        execute_native_scoped::<IS_TCP, E>(
            &named,
            name,
            args,
            out,
            version,
            waiters,
            record,
            need_tracking,
            self_tracking,
            embedded_sec,
            emit,
        )?;
        let t1 = clock::read_tsc();
        if (active & modes::MONITOR) != 0 {
            feed_monitor_cold(waiters, record, args, db_id);
        }
        let delta = clock::elapsed_ticks(t0, t1);
        let extra_bytes = direct.get();
        let (reply_slice, extra_bytes) = if IS_TCP && extra_bytes != 0 {
            (&[][..], extra_bytes)
        } else if IS_TCP {
            (out.get(start..).unwrap_or_default(), 0)
        } else {
            (out.as_slice(), 0)
        };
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
        let mut now = std::time::Instant::now();
        if !IS_TCP && ctx.embedded_tick.is_some() {
            let elapsed = waiters.clients.tick(now);
            waiters.clients.observe(record);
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
                now = std::time::Instant::now();
            }
        }
        let cpu_start = if IS_TCP {
            ctx.turn_cpu
        } else if let Some(cpu) = ctx.cpu.as_deref_mut() {
            cpu.start(stats.cpu_tracking_enabled(), now)
        } else {
            None
        };
        execute_native_scoped::<IS_TCP, E>(
            &named,
            name,
            args,
            out,
            version,
            waiters,
            record,
            need_tracking,
            self_tracking,
            None,
            emit,
        )?;
        let nanos = clock::duration_nanos(now.elapsed());
        if (active & modes::MONITOR) != 0 {
            feed_monitor_cold(waiters, record, args, db_id);
        }
        let extra_bytes = direct.get();
        let reply_slice = if extra_bytes != 0 {
            &[]
        } else {
            out.get(start..).unwrap_or_default()
        };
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

#[cold]
#[allow(clippy::too_many_arguments)]
fn check_inline_modes<E: Engine>(
    record: &std::sync::Arc<crate::client::Record>,
    auth: &mut crate::acl::Auth,
    client_id: i64,
    db: &E,
    is_write: bool,
    deny_oom: bool,
    args: Args<'_>,
    out: &mut Vec<u8>,
    start: usize,
    waiters: &Waiters,
    active: u32,
    need_tracking: &mut bool,
    self_tracking: &mut bool,
) -> io::Result<bool> {
    let client_tracks = (active & modes::TRACKING) != 0 && record.tracking.load(Ordering::Relaxed);
    if (active & modes::ACL_RESTRICTED) != 0 && !auth.unrestricted() {
        auth.set_client_id(client_id);
        if !auth.authorize(&waiters.acl, args, out) {
            waiters
                .clients
                .diagnostics
                .reject(args, out.get(start..).unwrap_or_default());
            if client_tracks {
                record.complete_tracking(false, false);
            }
            return Ok(false);
        }
    }
    if (active & modes::MEMORY_LIMIT) != 0
        && waiters.memory.preflight(db, waiters)?.oom()
        && deny_oom
    {
        crate::resp::error(
            out,
            "-OOM command not allowed when used memory > 'maxmemory'.",
        );
        waiters
            .clients
            .diagnostics
            .reject(args, out.get(start..).unwrap_or_default());
        if client_tracks {
            record.complete_tracking(false, false);
        }
        return Ok(false);
    }
    if (active & modes::TRACKING) != 0 {
        *self_tracking = client_tracks;
        *need_tracking = client_tracks || is_write;
    }
    Ok(true)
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
    need_tracking: bool,
    self_tracking: bool,
    embedded_sec: Option<u32>,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>, crate::resp_codec::RespVersion) -> usize,
) -> io::Result<usize> {
    if !cmd.touches_storage() && !need_tracking {
        return engine::execute_core_reply(named, cmd, args, out, version, emit);
    }
    let _clock = cmd
        .needs_command_clock(args.len())
        .then(crate::command_clock::CommandClock::enter);
    let _access_clock = if !IS_TCP {
        embedded_sec.map(nazo_state::AccessConfig::enter_clock)
    } else {
        None
    };
    let no_touch = record.no_touch.load(Ordering::Relaxed);
    let _access = (no_touch || (!IS_TCP && nazo_state::AccessNoTouch::is_active()))
        .then(|| nazo_state::AccessNoTouch::client(no_touch));
    if !need_tracking {
        return engine::execute_core_reply(named, cmd, args, out, version, emit);
    }
    execute_scoped_tracking(
        named,
        cmd,
        args,
        out,
        version,
        waiters,
        record,
        self_tracking,
        emit,
    )
}

#[cold]
#[allow(clippy::too_many_arguments)]
fn execute_scoped_tracking<E: Engine>(
    named: &Database<'_, E>,
    cmd: FastCmd,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: crate::resp_codec::RespVersion,
    waiters: &Waiters,
    record: &std::sync::Arc<crate::client::Record>,
    self_tracking: bool,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>, crate::resp_codec::RespVersion) -> usize,
) -> io::Result<usize> {
    let _scope = waiters.tracking.enter(record, false);
    let read = self_tracking.then(|| crate::client::tracking::read(args, E::STAGED));
    let result = engine::execute_core_reply(named, cmd, args, out, version, emit);
    if let Some(read) = read {
        read.finish(result.is_ok());
        record.complete_tracking(false, false);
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
    need_tracking: bool,
    self_tracking: bool,
    embedded_sec: Option<u32>,
    emit: &mut dyn FnMut(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<()> {
    let _clock = crate::command_clock::CommandClock::enter();
    let _access_clock = if !IS_TCP {
        embedded_sec.map(nazo_state::AccessConfig::enter_clock)
    } else {
        None
    };
    let no_touch = record.no_touch.load(Ordering::Relaxed);
    let _access = (no_touch || (!IS_TCP && nazo_state::AccessNoTouch::is_active()))
        .then(|| nazo_state::AccessNoTouch::client(no_touch));
    if !need_tracking {
        return engine::execute_native_unified(named, name, args, out, version, emit);
    }
    let _scope = waiters.tracking.enter(record, false);
    let read = self_tracking.then(|| crate::client::tracking::read(args, E::STAGED));
    let result = engine::execute_native_unified(named, name, args, out, version, emit);
    if let Some(read) = read {
        read.finish(result.is_ok());
        record.complete_tracking(false, false);
    }
    result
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
    let elapsed = waiters.clients.tick(now);
    waiters.clients.observe(record);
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
    }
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
    need_tracking: bool,
    self_tracking: bool,
    active: u32,
    db_id: u64,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>, crate::resp_codec::RespVersion) -> usize,
) -> io::Result<()> {
    let mut now = std::time::Instant::now();
    if !IS_TCP && ctx.embedded_tick.is_some() {
        let elapsed = waiters.clients.tick(now);
        waiters.clients.observe(record);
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
            now = std::time::Instant::now();
        }
    }
    let stats = &waiters.clients.diagnostics;
    let cpu_start = if IS_TCP {
        ctx.turn_cpu
    } else if let Some(cpu) = ctx.cpu.as_deref_mut() {
        cpu.start(stats.cpu_tracking_enabled(), now)
    } else {
        None
    };
    let direct = execute_scoped::<IS_TCP, E>(
        named,
        cmd,
        args,
        out,
        version,
        waiters,
        record,
        need_tracking,
        self_tracking,
        None,
        emit,
    )?;
    let nanos = clock::duration_nanos(now.elapsed());
    if (active & modes::MONITOR) != 0 {
        feed_monitor_cold(waiters, record, args, db_id);
    }
    let reply_slice = if direct != 0 {
        &[]
    } else {
        out.get(start..).unwrap_or_default()
    };
    if let Some(fresh) =
        stats.record_fast_nanos(cmd, nanos, args, reply_slice, direct, record, cpu_start)
        && IS_TCP
    {
        ctx.turn_cpu = Some(fresh);
    }
    Ok(())
}
