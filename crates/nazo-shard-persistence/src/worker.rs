//! A shard has one writer of its files. Business threads share the shard producer under
//! the local table lock. Only this worker consumes the bounded ring.
use super::{Config, Disk, Event, FlushPolicy, Mode, ShardState, Shared};
use std::io;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub(super) fn fail<S: ShardState>(shared: &Shared<S>, error: String) {
    let mut local = shared.local.lock();
    local.stats.error = Some(error);
    let queue = local.producer.take();
    let checkpoint = local.checkpoint.take();
    local.stats.pending = 0;
    local.stats.pending_bytes = 0;
    let active = shared.snapshot_tick.load(Ordering::Relaxed) & 1 != 0;
    // A third-party adapter may itself have failed during cleanup. Keep any
    // remaining old images until close; never re-enter it from the failure path.
    if active {
        shared.snapshot_tick.fetch_add(1, Ordering::Release);
    }
    drop(local);
    shared.flushed.notify_all();
    shared.space.notify_all();
    drop(checkpoint);
    drop(queue);
}

struct Job {
    checkpoint: Option<super::checkpoint::Reply>,
    ticket: u64,
    requested_or_stopping: bool,
    sync_requested: bool,
    stop: bool,
    snapshot: Option<u64>,
}

pub(super) fn run<S: ShardState>(
    shared: &Shared<S>,
    disk: &mut Disk,
    cfg: &Config,
    mut consumer: Option<rtrb::Consumer<Event>>,
) -> io::Result<()> {
    let wal = cfg.mode == Mode::AsyncWalAndSnapshot;
    let mut batch: Vec<Event> = Vec::new();
    let mut unsynced = 0u64;
    let mut sync_time = Instant::now();
    let mut snapshot_time = Instant::now();
    let mut last_cut = disk.last_seq();
    loop {
        let job = {
            let mut local = shared.local.lock();
            loop {
                // The previous detached batch (and any rotation it started) has
                // completed. Only events admitted at or before the cut belong
                // to this job. Ordinary flush tickets may cover newer writes.
                if let Some(request) = local.checkpoint.take() {
                    let remaining = request
                        .cut
                        .checked_sub(disk.last_seq())
                        .ok_or_else(|| io::Error::other("checkpoint prefix already passed"))?;
                    let rx = consumer.as_mut().expect("WAL shard consumer");
                    for _ in 0..remaining {
                        batch.push(
                            rx.pop()
                                .map_err(|_| io::Error::other("checkpoint event missing"))?,
                        );
                    }
                    break Job {
                        checkpoint: Some(request.reply),
                        ticket: 0,
                        requested_or_stopping: false,
                        sync_requested: false,
                        stop: false,
                        snapshot: None,
                    };
                }
                let now = Instant::now();
                let stop = local.stopping;
                let force = stop || local.flush_done != local.flush_requested;
                let snapshot = if wal {
                    disk.wal_bytes() >= cfg.snapshot_wal_bytes
                } else {
                    local.stats.sequence != last_cut
                        && (force || now.duration_since(snapshot_time) >= cfg.snapshot_interval)
                };
                let tick_due = wal
                    && unsynced > 0
                    && cfg.flush_policy == FlushPolicy::EverySec
                    && now.duration_since(sync_time) >= Duration::from_secs(1);
                if force
                    || snapshot
                    || tick_due
                    || consumer.as_ref().is_some_and(|rx| !rx.is_empty())
                {
                    if let Some(rx) = consumer.as_mut() {
                        while let Ok(event) = rx.pop() {
                            batch.push(event);
                        }
                    }
                    let cut = snapshot.then(|| {
                        local.table.begin_snapshot();
                        shared.snapshot_tick.fetch_add(1, Ordering::Release);
                        local.stats.sequence
                    });
                    break Job {
                        checkpoint: None,
                        ticket: local.flush_requested,
                        requested_or_stopping: force,
                        sync_requested: local.last_sync_request > local.flush_done
                            || (stop && cfg.flush_policy != FlushPolicy::OsManaged),
                        stop,
                        snapshot: cut,
                    };
                }
                let timeout = if !wal {
                    if now.duration_since(snapshot_time) >= cfg.snapshot_interval {
                        snapshot_time = now;
                    }
                    Some(
                        cfg.snapshot_interval
                            .saturating_sub(now.duration_since(snapshot_time)),
                    )
                } else if unsynced > 0 && cfg.flush_policy == FlushPolicy::EverySec {
                    Some(Duration::from_secs(1).saturating_sub(now.duration_since(sync_time)))
                } else {
                    None
                };
                if let Some(timeout) = timeout {
                    shared.wake.wait_for(&mut local, timeout);
                } else {
                    shared.wake.wait(&mut local);
                }
            }
        };

        let count = batch.len();
        let before = disk.wal_bytes();
        let mut charge = 0;
        for event in batch.drain(..) {
            charge += event.charge();
            disk.append(
                event.seq,
                &event.key,
                event.value.as_ref().map(|v| v.as_slice()),
            )?;
        }
        unsynced = unsynced.saturating_add(disk.wal_bytes() - before);
        let sync = wal
            && (job.sync_requested
                || match cfg.flush_policy {
                    FlushPolicy::OsManaged => false,
                    FlushPolicy::EverySec => {
                        unsynced > 0 && sync_time.elapsed() >= Duration::from_secs(1)
                    }
                    FlushPolicy::BatchSize(limit) => unsynced >= limit,
                });
        if count != 0 || sync {
            disk.flush(sync)?;
            let mut local = shared.local.lock();
            local.stats.pending -= count;
            local.stats.pending_bytes -= charge;
            local.stats.wal_records += count as u64;
            local.stats.wal_syncs += u64::from(sync);
            drop(local);
            if count != 0 {
                shared.space.notify_all();
            }
        }
        if sync {
            unsynced = 0;
            sync_time = Instant::now();
        }

        if let Some(reply) = job.checkpoint {
            let _ = reply.send(disk.pin_checkpoint());
        }
        if let Some(cut) = job.snapshot {
            disk.checkpoint(
                cut,
                cfg.flush_policy != FlushPolicy::OsManaged || job.sync_requested,
                |emit| {
                    let mut rows = Vec::new();
                    loop {
                        let complete = shared
                            .local
                            .lock()
                            .table
                            .snapshot_chunk(cfg.snapshot_chunk_slots, &mut rows);
                        // Both checksum computation and filesystem calls occur outside the shard lock.
                        for (key, value) in rows.drain(..) {
                            emit(key.as_ref(), value.as_slice())?;
                        }
                        if complete {
                            return Ok(());
                        }
                    }
                },
            )?;
            let mut local = shared.local.lock();
            let retired = local.table.end_snapshot();
            local.stats.snapshots += 1;
            shared.snapshot_tick.fetch_add(1, Ordering::Release);
            drop(local);
            drop(retired);
            last_cut = cut;
            snapshot_time = Instant::now();
            sync_time = snapshot_time;
            unsynced = 0;
        }
        if job.requested_or_stopping {
            shared.local.lock().flush_done = job.ticket;
            shared.flushed.notify_all();
        }
        if job.stop && (!wal || disk.wal_bytes() < cfg.snapshot_wal_bytes) {
            return Ok(());
        }
    }
}
