//! The same unique-process clock and /proc accounting as the reviewed study.
//! Histogram construction is outside stage clocks and inside the full lifecycle.

use super::*;

pub(super) fn now_ns() -> io::Result<u64> {
    #[cfg(target_os = "linux")]
    {
        ProcessClock {
            clock: libc::CLOCK_MONOTONIC,
        }
        .read()
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Linux monotonic clock required",
        ))
    }
}

pub(super) struct Meter {
    pub driver_pid: u32,
    pub server_pid: Option<u32>,
    driver: Option<ProcessClock>,
    server: Option<ProcessClock>,
}

pub(super) struct Stamp {
    pub start_ns: u64,
    driver_cpu: Option<u64>,
    server_cpu: Option<u64>,
    memory: Value,
}

#[derive(Clone, Copy)]
pub(super) struct Event {
    pub kind: &'static str,
    pub sent: u64,
    pub acked: u64,
    pub business: bool,
}

impl Event {
    pub fn value(self) -> Value {
        json!({"kind": self.kind, "send_ns": self.sent, "ack_ns": self.acked,
            "reply_verified": true})
    }
}

pub(super) struct Stage {
    pub name: &'static str,
    stamp: Stamp,
    pub events: Vec<Event>,
}

impl Stage {
    pub fn start_ns(&self) -> u64 {
        self.stamp.start_ns
    }
}

pub(super) struct Finished {
    stage: Stage,
    end: End,
}

struct End {
    end_ns: u64,
    driver_cpu: Option<u64>,
    server_cpu: Option<u64>,
    memory: Value,
}

impl Meter {
    pub fn new(options: &Options) -> io::Result<Self> {
        let driver_pid = std::process::id();
        let server_pid = (options.path == "tcp").then(|| options.pid.unwrap());
        if server_pid == Some(driver_pid) {
            return Err(invalid("driver and TCP server PID must differ"));
        }
        Ok(Self {
            driver_pid,
            server_pid,
            driver: ProcessClock::for_pid(driver_pid)?,
            server: server_pid.map(ProcessClock::for_pid).transpose()?.flatten(),
        })
    }

    pub fn memory(&self) -> io::Result<Value> {
        Ok(json!({"driver": memory(self.driver_pid)?,
            "server": self.server_pid.map(memory).transpose()?}))
    }

    pub fn stamp(&self) -> io::Result<Stamp> {
        let memory = self.memory()?;
        let driver_cpu = cpu(self.driver.as_ref())?;
        let server_cpu = cpu(self.server.as_ref())?;
        Ok(Stamp {
            start_ns: now_ns()?,
            driver_cpu,
            server_cpu,
            memory,
        })
    }

    fn end(&self, quiet: bool) -> io::Result<End> {
        let end_ns = now_ns()?;
        let driver_cpu = cpu(self.driver.as_ref())?;
        let server_cpu = cpu(self.server.as_ref())?;
        let memory = if quiet { Value::Null } else { self.memory()? };
        Ok(End {
            end_ns,
            driver_cpu,
            server_cpu,
            memory,
        })
    }

    fn format_span(&self, start: Stamp, end: End) -> io::Result<Value> {
        let driver_ns = cpu_delta(start.driver_cpu, end.driver_cpu)?;
        let server_ns = cpu_delta(start.server_cpu, end.server_cpu)?;
        let total_ns = match (driver_ns, self.server_pid, server_ns) {
            (Some(driver), None, _) => Some(driver),
            (Some(driver), Some(_), Some(server)) => driver.checked_add(server),
            _ => None,
        };
        Ok(json!({"start_ns":start.start_ns, "end_ns":end.end_ns,
            "wall_ns":end.end_ns.checked_sub(start.start_ns).ok_or_else(|| mismatch("monotonic clock reversed"))?,
            "cpu":{"driver_before_ns":start.driver_cpu, "driver_after_ns":end.driver_cpu,
                "driver_ns":driver_ns,"server_before_ns":start.server_cpu,
                "server_after_ns":end.server_cpu,"server_ns":server_ns,"total_ns":total_ns},
            "memory_before":start.memory,"memory_after":end.memory}))
    }

    pub fn finish(&self, start: Stamp) -> io::Result<Value> {
        let deferred = start.memory.is_null();
        let mut report = self.format_span(start, self.end(false)?)?;
        if deferred {
            report["memory_observation"] = json!("initial_snapshot_deferred_until_business_ack");
        }
        Ok(report)
    }

    pub fn quiet_stamp(&self) -> io::Result<Stamp> {
        let driver_cpu = cpu(self.driver.as_ref())?;
        let server_cpu = cpu(self.server.as_ref())?;
        Ok(Stamp {
            start_ns: now_ns()?,
            driver_cpu,
            server_cpu,
            memory: Value::Null,
        })
    }

    // Cold constructor -> first business ACK contains no /proc read or JSON.
    pub fn quiet_stage(&self, name: &'static str, events: Vec<Event>) -> io::Result<Stage> {
        Ok(Stage {
            name,
            events,
            stamp: self.quiet_stamp()?,
        })
    }

    pub fn freeze(&self, stage: Stage) -> io::Result<Finished> {
        Ok(Finished {
            stage,
            end: self.end(true)?,
        })
    }

    pub fn materialize(&self, finished: Finished) -> io::Result<Value> {
        self.format_stage(finished.stage, finished.end, true)
    }

    pub fn stage(&self, name: &'static str, capacity: usize) -> io::Result<Stage> {
        let events = Vec::with_capacity(capacity);
        Ok(Stage {
            name,
            stamp: self.stamp()?,
            events,
        })
    }

    pub fn finish_stage(&self, stage: Stage) -> io::Result<Value> {
        self.format_stage(stage, self.end(false)?, false)
    }

    fn format_stage(&self, stage: Stage, end: End, deferred_memory: bool) -> io::Result<Value> {
        let mut report = self.format_span(stage.stamp, end)?;
        if deferred_memory {
            report["memory_observation"] = json!("deferred_until_business_ack");
        }
        report["name"] = json!(stage.name);
        report["commands"] = json!(stage.events.len());
        report["business_lua_commands"] =
            json!(stage.events.iter().filter(|event| event.business).count());
        report["retained_samples_bytes"] =
            json!(stage.events.capacity() * std::mem::size_of::<Event>());
        let mut histograms: BTreeMap<&str, BTreeMap<u64, u64>> = BTreeMap::new();
        for event in stage.events {
            let latency = event
                .acked
                .checked_sub(event.sent)
                .ok_or_else(|| mismatch("ACK precedes send"))?;
            *histograms
                .entry(event.kind)
                .or_default()
                .entry(latency)
                .or_default() += 1;
        }
        let mut kinds = serde_json::Map::new();
        for (name, histogram) in histograms {
            let samples: u64 = histogram.values().sum();
            kinds.insert(
                name.into(),
                json!({"samples": samples, "checked_replies": samples,
                "histogram_ns": histogram.into_iter().collect::<Vec<_>>()}),
            );
        }
        report["kinds"] = Value::Object(kinds);
        eprintln!(
            "{}",
            json!({"schema": "pr158.lua-demand-progress.v1", "stage": stage.name,
            "commands": report["commands"], "business_lua_commands": report["business_lua_commands"],
            "wall_ns": report["wall_ns"], "cpu": report["cpu"], "memory_after": report["memory_after"]})
        );
        Ok(report)
    }
}

pub(super) fn sleep_until(deadline: u64) -> io::Result<()> {
    loop {
        let now = now_ns()?;
        if now >= deadline {
            return Ok(());
        }
        std::thread::sleep(Duration::from_nanos(deadline - now));
    }
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
