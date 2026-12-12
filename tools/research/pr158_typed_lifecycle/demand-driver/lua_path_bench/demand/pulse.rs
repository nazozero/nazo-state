//! Two public connections: a fixed arrival schedule and first/hot Lua events.
//! Scoped connections are created and dropped in their own threads; the host
//! keeps Store and EmbeddedCommands owners alive through both joins.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

const COUNT: usize = 30_000;
const INTERVAL_NS: u64 = 200_000;
const START_LEAD_NS: u64 = 20_000_000;

#[derive(Default)]
struct Start {
    ready: AtomicUsize,
    epoch: AtomicU64,
    ready_ns: AtomicU64,
    failed: AtomicBool,
}

struct FailedUnlessComplete<'a> {
    start: &'a Start,
    complete: bool,
}

impl Drop for FailedUnlessComplete<'_> {
    fn drop(&mut self) {
        if !self.complete {
            self.start.failed.store(true, Ordering::Release);
        }
    }
}

impl Start {
    fn check(&self) -> io::Result<()> {
        if self.failed.load(Ordering::Acquire) {
            Err(mismatch(
                "peer pulse lane failed; partial progress retained",
            ))
        } else {
            Ok(())
        }
    }

    fn wait(&self) -> io::Result<u64> {
        self.ready.fetch_add(1, Ordering::Release);
        loop {
            self.check()?;
            let epoch = self.epoch.load(Ordering::Acquire);
            if epoch != 0 {
                return Ok(epoch);
            }
            std::thread::sleep(Duration::from_micros(50));
        }
    }

    fn release(&self) -> io::Result<()> {
        while self.ready.load(Ordering::Acquire) != 2 {
            self.check()?;
            std::thread::sleep(Duration::from_micros(50));
        }
        let ready_ns = now_ns()?;
        self.ready_ns.store(ready_ns, Ordering::Release);
        self.epoch.store(
            ready_ns
                .checked_add(START_LEAD_NS)
                .ok_or_else(|| mismatch("pulse epoch overflow"))?,
            Ordering::Release,
        );
        Ok(())
    }
}

pub(super) fn run(
    options: &Options,
    meter: &Meter,
    runtime: Option<&EmbeddedCommands<'_>>,
    model: &mut Model<'_>,
) -> io::Result<(Value, Value)> {
    let mut stage = meter.stage("pulse", COUNT + 3)?;
    let start = Start::default();
    let (ordinary, lua) = std::thread::scope(|scope| -> io::Result<_> {
        let ordinary = scope.spawn(|| -> io::Result<Vec<[u64; 4]>> {
            let mut guard = FailedUnlessComplete {
                start: &start,
                complete: false,
            };
            let mut samples = Vec::with_capacity(COUNT);
            let completed = (|| -> io::Result<()> {
                let mut link = connect(options, runtime)?;
                let args: [&[u8]; 2] = [b"GET", &options.key];
                let encoded = if options.path == "tcp" {
                    wire(&args)?
                } else {
                    Vec::new()
                };
                let epoch = start.wait()?;
                for index in 0..COUNT {
                    start.check()?;
                    let scheduled = epoch + index as u64 * INTERVAL_NS;
                    observe::sleep_until(scheduled)?;
                    let sent = now_ns()?;
                    let reply = link.request(&args, &encoded)?;
                    let acked = now_ns()?;
                    expect_bulk(&reply, GET_VALUE)?;
                    samples.push([index as u64, scheduled, sent, acked]);
                    if (index + 1).is_multiple_of(1000) {
                        eprintln!(
                            "{}",
                            json!({"schema":"pr158.lua-demand-progress.v1",
                        "stage":"pulse_ordinary_partial", "commands":index + 1,
                        "last_scheduled_ns":scheduled, "last_ack_ns":acked})
                        );
                    }
                }
                drop(link);
                Ok(())
            })();
            if let Err(error) = completed {
                start.failed.store(true, Ordering::Release);
                eprintln!(
                    "{}",
                    json!({"schema":"pr158.lua-demand-partial-arrivals.v1",
                    "status":"partial", "verified_prefix_count":samples.len(),
                    "ordinary":samples,"error":error.to_string(),"acceptance_eligible":false})
                );
                return Err(error);
            }
            guard.complete = true;
            Ok(samples)
        });
        let lua = scope.spawn(|| -> io::Result<(Vec<Event>, Value)> {
            let mut guard = FailedUnlessComplete {
                start: &start,
                complete: false,
            };
            let mut events = Vec::with_capacity(3);
            let mut receipts = Vec::with_capacity(3);
            let mut brackets = Vec::with_capacity(2);
            let mut memories = Vec::with_capacity(2);
            let mut epoch = 0;
            let completed = (|| -> io::Result<()> {
                let mut link = connect(options, runtime)?;
                epoch = start.wait()?;
                let function = uses_function(&options.workload);
                for event_index in 0..2 {
                    start.check()?;
                    let planned = epoch + (event_index + 1) * 2_000_000_000;
                    observe::sleep_until(planned)?;
                    let first_index = events.len();
                    if function && event_index == 0 {
                        let event = model.load(&mut link, &mut events)?;
                        receipts.push((event_index, planned, event, model.counter, model.nonce));
                    }
                    let event = model.business(&mut link, &mut events, function)?;
                    receipts.push((event_index, planned, event, model.counter, model.nonce));
                    brackets.push((events[first_index].sent, event.acked));
                    // Read only after the business ACK. The probe runs while the
                    // ordinary lane continues and is charged to pulse/whole cost.
                    memories.push(meter.memory()?);
                    eprintln!(
                        "{}",
                        json!({"schema":"pr158.lua-demand-progress.v1",
                    "stage":"pulse_lua_ack", "event":event_index,
                    "start_ns":events[first_index].sent, "end_ns":event.acked,
                    "planned_ns":planned, "counter":model.counter})
                    );
                }
                drop(link);
                Ok(())
            })();
            let receipts: Vec<Value> = receipts
                .into_iter()
                .map(|(index, planned, event, counter, nonce)| {
                    let mut value = event.value();
                    value["event"] = json!(index);
                    value["planned_ns"] = json!(planned);
                    value["counter_after"] = json!(counter);
                    value["nonce"] = json!(nonce);
                    value
                })
                .collect();
            if let Err(error) = completed {
                start.failed.store(true, Ordering::Release);
                eprintln!(
                    "{}",
                    json!({"schema":"pr158.lua-demand-partial-events.v1",
                    "status":"partial","verified_prefix_count":receipts.len(),
                    "events":receipts,"error":error.to_string(),"acceptance_eligible":false})
                );
                return Err(error);
            }
            guard.complete = true;
            Ok((
                events,
                json!({"events": receipts,
                "first_event": {"start_ns":brackets[0].0,"end_ns":brackets[0].1},
                "hot_event": {"start_ns":brackets[1].0,"end_ns":brackets[1].1},
                "first_spill":brackets[0].1 > epoch + 4_000_000_000,
                "hot_start_late_ns":brackets[1].0.saturating_sub(epoch + 4_000_000_000),
                "first_after_memory":memories[0], "hot_after_memory":memories[1]}),
            ))
        });
        if let Err(error) = start.release() {
            start.failed.store(true, Ordering::Release);
            let _ = ordinary.join();
            let _ = lua.join();
            return Err(error);
        }
        // Join both before propagating failure; a failed lane releases its peer.
        let ordinary = ordinary
            .join()
            .map_err(|_| mismatch("ordinary pulse lane panicked"));
        let lua = lua.join().map_err(|_| mismatch("Lua pulse lane panicked"));
        Ok((ordinary??, lua??))
    })?;
    let drained_ns = now_ns()?;
    let epoch = start.epoch.load(Ordering::Acquire);
    for &[_, _, sent, acked] in &ordinary {
        stage.events.push(Event {
            kind: "get",
            sent,
            acked,
            business: false,
        });
    }
    stage.events.extend(lua.0);
    let retained_arrivals_bytes = ordinary.capacity() * std::mem::size_of::<[u64; 4]>();
    let mut result = lua.1;
    result["epoch_ns"] = json!(epoch);
    result["start_ready_ns"] = json!(start.ready_ns.load(Ordering::Acquire));
    result["interval_ns"] = json!(INTERVAL_NS);
    result["count"] = json!(COUNT);
    result["start_lead_ns"] = json!(START_LEAD_NS);
    result["ordinary"] = json!(ordinary);
    result["drained_ns"] = json!(drained_ns);
    result["retained_arrivals_bytes"] = json!(retained_arrivals_bytes);
    Ok((result, meter.finish_stage(stage)?))
}
