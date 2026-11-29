//! Boundary-only scheduler observations; never a per-operation wait attribution.
use serde_json::{Value, json};
use std::time::Instant;

const PATH: &str = "/proc/thread-self/schedstat";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Counters {
    runtime_ns: u64,
    runqueue_wait_ns: u64,
    timeslices: u64,
}

impl Counters {
    fn parse(raw: &str) -> Result<Self, String> {
        let mut fields = raw.split_whitespace();
        let mut next = |name: &str| {
            fields
                .next()
                .ok_or_else(|| format!("missing {name}"))?
                .parse::<u64>()
                .map_err(|error| format!("invalid {name}: {error}"))
        };
        let value = Self {
            runtime_ns: next("runtime_ns")?,
            runqueue_wait_ns: next("runqueue_wait_ns")?,
            timeslices: next("timeslices")?,
        };
        if fields.next().is_some() {
            return Err("unexpected extra schedstat field".into());
        }
        Ok(value)
    }

    fn difference(self, before: Self) -> Result<Self, &'static str> {
        Ok(Self {
            runtime_ns: self
                .runtime_ns
                .checked_sub(before.runtime_ns)
                .ok_or("runtime_ns decreased")?,
            runqueue_wait_ns: self
                .runqueue_wait_ns
                .checked_sub(before.runqueue_wait_ns)
                .ok_or("runqueue_wait_ns decreased")?,
            timeslices: self
                .timeslices
                .checked_sub(before.timeslices)
                .ok_or("timeslices decreased")?,
        })
    }

    fn json(self) -> Value {
        json!({"runtime_ns":self.runtime_ns,"runqueue_wait_ns":self.runqueue_wait_ns,"timeslices":self.timeslices})
    }
}

pub struct Snapshot {
    read_start_epoch_ns: u64,
    read_end_epoch_ns: u64,
    raw: Option<String>,
    counters: Option<Counters>,
    status: &'static str,
    error: Option<Value>,
}

impl Snapshot {
    pub fn read(epoch: Instant) -> Self {
        Self::read_path(epoch, PATH)
    }

    fn read_path(epoch: Instant, path: &str) -> Self {
        let read_start_epoch_ns = epoch.elapsed().as_nanos() as u64;
        let observed = std::fs::read_to_string(path);
        let read_end_epoch_ns = epoch.elapsed().as_nanos() as u64;
        let (raw, counters, status, error) = match observed {
            Ok(raw) => match Counters::parse(&raw) {
                Ok(counters) => (Some(raw), Some(counters), "ok", None),
                Err(error) => (
                    Some(raw),
                    None,
                    "parse_error",
                    Some(json!({"message":error})),
                ),
            },
            Err(error) => (
                None,
                None,
                "read_error",
                Some(
                    json!({"kind":format!("{:?}",error.kind()),"raw_os_error":error.raw_os_error(),"message":error.to_string()}),
                ),
            ),
        };
        Self {
            read_start_epoch_ns,
            read_end_epoch_ns,
            raw,
            counters,
            status,
            error,
        }
    }

    fn json(&self) -> Value {
        json!({"read_start_epoch_ns":self.read_start_epoch_ns,"read_end_epoch_ns":self.read_end_epoch_ns,"read_elapsed_ns":self.read_end_epoch_ns-self.read_start_epoch_ns,"status":self.status,"raw":self.raw,"counters":self.counters.map(Counters::json),"error":self.error})
    }
}

pub fn interval_json(before: &Snapshot, after: &Snapshot) -> Value {
    let (status, delta, error) = match (before.counters, after.counters) {
        (Some(before), Some(after)) => match after.difference(before) {
            Ok(delta) => ("ok", Some(delta.json()), None),
            Err(error) => ("nonmonotonic", None, Some(error)),
        },
        _ => (
            "unavailable",
            None,
            Some("one or both snapshots could not be read and parsed; see raw snapshots"),
        ),
    };
    json!({"path":PATH,"status":status,"before":before.json(),"after":after.json(),"delta":delta,"error":error,
        "read_observation_bracket_ns":{"inner":after.read_start_epoch_ns.checked_sub(before.read_end_epoch_ns),"outer":after.read_end_epoch_ns.checked_sub(before.read_start_epoch_ns)},
        "timing_admissible":false,"scope":"Per-worker cumulative scheduler counters observed only at phase boundaries; runtime and runqueue wait are not per-operation samples.",
        "accounting_limit":"Read timestamps bracket the observation syscall, not necessarily each counter's last kernel accounting update. Delta windows include boundary work and may differ from wall/thread-CPU windows. Residual wall minus CPU minus runqueue wait is not exact blocked time.",
        "zero_counter_limit":"A successfully read zero is retained as raw evidence; it does not establish that scheduler accounting is enabled or that no delay occurred."})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_kernel_shape_preserves_all_three_counters_and_true_zero() {
        let actual = Counters::parse("44292569 7020297 325\n").unwrap();
        assert_eq!(actual.runtime_ns, 44_292_569);
        assert_eq!(actual.runqueue_wait_ns, 7_020_297);
        assert_eq!(actual.timeslices, 325);
        assert_eq!(Counters::parse("0 0 0").unwrap().json()["runtime_ns"], 0);
    }

    #[test]
    fn malformed_or_overflowed_counters_are_not_zero_filled() {
        for raw in [
            "",
            "1 2",
            "1 2 3 4",
            "1 -2 3",
            "1 nope 3",
            "18446744073709551616 2 3",
        ] {
            assert!(Counters::parse(raw).is_err(), "{raw:?}");
        }
    }

    #[test]
    fn any_counter_regression_rejects_delta_without_saturation() {
        let before = Counters::parse("100 200 3").unwrap();
        for raw in ["99 201 4", "101 199 4", "101 201 2"] {
            assert!(Counters::parse(raw).unwrap().difference(before).is_err());
        }
        assert_eq!(
            Counters::parse("120 230 5")
                .unwrap()
                .difference(before)
                .unwrap(),
            Counters::parse("20 30 2").unwrap()
        );
    }

    #[test]
    fn unavailable_proc_field_keeps_error_and_null_delta() {
        let epoch = Instant::now();
        let before =
            Snapshot::read_path(epoch, "/proc/thread-self/nazo-nonexistent-schedstat-field");
        let after =
            Snapshot::read_path(epoch, "/proc/thread-self/nazo-nonexistent-schedstat-field");
        let output = interval_json(&before, &after);
        assert_eq!(output["status"], "unavailable");
        assert_eq!(output["before"]["status"], "read_error");
        assert!(output["before"]["error"]["raw_os_error"].is_number());
        assert!(output["before"]["counters"].is_null());
        assert!(output["delta"].is_null());
    }
}
