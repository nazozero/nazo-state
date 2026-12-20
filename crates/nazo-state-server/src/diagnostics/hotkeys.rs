use super::{
    Args, Instant, RespVersion, Stats, array, help, label, map, number, resp, unix_millis,
};
use std::collections::HashMap;

/// Weighted space-saving summaries retain at most four times the requested K.
/// Observation memory is independent of the number of distinct accessed keys.
#[derive(Default)]
struct Top {
    values: HashMap<Vec<u8>, u64>,
    total: u64,
}
impl Top {
    fn add(&mut self, key: &[u8], amount: u64, limit: usize) {
        self.total = self.total.saturating_add(amount);
        if amount == 0 {
            return;
        }
        if let Some(value) = self.values.get_mut(key) {
            *value = value.saturating_add(amount);
            return;
        }
        let baseline = if self.values.len() >= limit {
            let (key, value) = self
                .values
                .iter()
                .min_by_key(|(_, v)| **v)
                .map(|(k, v)| (k.clone(), *v))
                .unwrap();
            self.values.remove(&key);
            value
        } else {
            0
        };
        self.values
            .insert(key.to_vec(), baseline.saturating_add(amount));
    }
    fn reply(&self, k: usize, out: &mut Vec<u8>) {
        let mut rows = self.values.iter().collect::<Vec<_>>();
        rows.sort_unstable_by(|(ka, a), (kb, b)| b.cmp(a).then_with(|| ka.cmp(kb)));
        rows.truncate(k);
        array(out, rows.len() * 2);
        for (key, n) in rows {
            resp::bulk(out, Some(key));
            number(out, *n);
        }
    }
}
pub(super) struct Session {
    active: bool,
    start: Instant,
    unix_start: u64,
    elapsed_ms: u64,
    duration_ms: u64,
    count: usize,
    sample: u64,
    random: u64,
    slots: Option<Vec<u16>>,
    cpu: bool,
    net: bool,
    initial_cpu: (u64, u64),
    cpu_top: Top,
    net_top: Top,
    all_us: u64,
    selected_us: u64,
    sampled_us: u64,
    all_bytes: u64,
    selected_bytes: u64,
    sampled_bytes: u64,
}
impl Session {
    fn expire(&mut self) {
        if self.active
            && self.duration_ms != 0
            && self.start.elapsed().as_millis() >= u128::from(self.duration_ms)
        {
            self.active = false;
            self.elapsed_ms = self.duration_ms;
        }
    }
    fn reply(
        &mut self,
        version: RespVersion,
        #[cfg(feature = "cluster")] cluster: Option<&crate::cluster::Cluster>,
        out: &mut Vec<u8>,
    ) {
        self.expire();
        let selected = self.slots.is_some();
        let sampling = self.sample > 1;
        array(out, 1);
        map(
            out,
            version,
            7 + usize::from(selected) * 2
                + usize::from(selected && sampling) * 2
                + usize::from(self.cpu) * 3
                + usize::from(self.net) * 2,
        );
        label(out, "tracking-active");
        number(out, u64::from(self.active));
        label(out, "sample-ratio");
        number(out, self.sample);
        label(out, "selected-slots");
        let ranges = if let Some(slots) = &self.slots {
            ranges(slots)
        } else {
            #[cfg(feature = "cluster")]
            let local = cluster.map_or_else(
                || vec![(0, 16383)],
                |cluster| ranges(&cluster.local_slots()),
            );
            #[cfg(not(feature = "cluster"))]
            let local = vec![(0, 16383)];
            local
        };
        array(out, ranges.len());
        for (start, end) in ranges {
            array(out, if start == end { 1 } else { 2 });
            number(out, u64::from(start));
            if end != start {
                number(out, u64::from(end));
            }
        }
        if selected && sampling {
            label(out, "sampled-commands-selected-slots-us");
            number(out, self.sampled_us);
        }
        if selected {
            label(out, "all-commands-selected-slots-us");
            number(out, self.selected_us);
        }
        label(out, "all-commands-all-slots-us");
        number(out, self.all_us);
        if selected && sampling {
            label(out, "net-bytes-sampled-commands-selected-slots");
            number(out, self.sampled_bytes);
        }
        if selected {
            label(out, "net-bytes-all-commands-selected-slots");
            number(out, self.selected_bytes);
        }
        label(out, "net-bytes-all-commands-all-slots");
        number(out, self.all_bytes);
        label(out, "collection-start-time-unix-ms");
        number(out, self.unix_start);
        label(out, "collection-duration-ms");
        number(
            out,
            if self.active {
                self.start.elapsed().as_millis() as u64
            } else {
                self.elapsed_ms
            },
        );
        if self.cpu {
            let current = process_cpu();
            label(out, "total-cpu-time-user-ms");
            number(out, current.0.saturating_sub(self.initial_cpu.0));
            label(out, "total-cpu-time-sys-ms");
            number(out, current.1.saturating_sub(self.initial_cpu.1));
        }
        if self.net {
            label(out, "total-net-bytes");
            number(out, self.net_top.total);
        }
        if self.cpu {
            label(out, "by-cpu-time-us");
            self.cpu_top.reply(self.count, out);
        }
        if self.net {
            label(out, "by-net-bytes");
            self.net_top.reply(self.count, out);
        }
    }
}
fn ranges(slots: &[u16]) -> Vec<(u16, u16)> {
    let mut ranges = Vec::<(u16, u16)>::new();
    for &slot in slots {
        if let Some((_, last)) = ranges.last_mut()
            && last.checked_add(1) == Some(slot)
        {
            *last = slot;
        } else {
            ranges.push((slot, slot));
        }
    }
    ranges
}
impl Stats {
    pub(super) fn note_hot(&self, a: Args<'_>, micros: u64, reply_bytes: usize) {
        let mut session = self.hot.lock().unwrap();
        let Some(s) = session.as_mut() else {
            return;
        };
        s.expire();
        if !s.active {
            self.set_hot_active(false);
            return;
        }
        let Ok(keys) = crate::commands::key_arguments(a, 0) else {
            return;
        };
        if keys.is_empty() {
            return;
        }
        let digits = |v: usize| v.checked_ilog10().unwrap_or(0) as usize + 1;
        let input = 3
            + digits(a.len())
            + a.tail(0)
                .map(|v| 5 + digits(v.len()) + v.len())
                .sum::<usize>();
        let bytes = input.saturating_add(reply_bytes) as u64;
        s.all_us = s.all_us.saturating_add(micros);
        s.all_bytes = s.all_bytes.saturating_add(bytes);
        let selected = s.slots.as_ref().is_none_or(|slots| {
            slots
                .binary_search(&crate::hash_slot::slot(keys[0].0))
                .is_ok()
        });
        if !selected {
            return;
        }
        s.selected_us = s.selected_us.saturating_add(micros);
        s.selected_bytes = s.selected_bytes.saturating_add(bytes);
        s.random ^= s.random << 13;
        s.random ^= s.random >> 7;
        s.random ^= s.random << 17;
        if s.random % s.sample != 0 {
            return;
        }
        s.sampled_us = s.sampled_us.saturating_add(micros);
        s.sampled_bytes = s.sampled_bytes.saturating_add(bytes);
        let n = keys.len() as u64;
        for (key, _) in keys {
            if s.cpu {
                s.cpu_top.add(key, micros / n, s.count * 4);
            }
            if s.net {
                s.net_top.add(key, bytes / n, s.count * 4);
            }
        }
    }
    pub(super) fn hot_command(
        &self,
        a: Args<'_>,
        v: RespVersion,
        #[cfg(feature = "cluster")] cluster: Option<&crate::cluster::Cluster>,
        out: &mut Vec<u8>,
    ) {
        if a.len() < 2 {
            resp::error(out, "-ERR HOTKEYS subcommand required");
            return;
        }
        let mut state = self.hot.lock().unwrap();
        if let Some(s) = state.as_mut() {
            s.expire();
            self.set_hot_active(s.active);
        }
        let sub = a.at(1);
        if sub.eq_ignore_ascii_case(b"HELP") {
            help("hotkeys", out);
            return;
        }
        if sub.eq_ignore_ascii_case(b"START") {
            if state.as_ref().is_some_and(|s| s.active) {
                resp::error(out, "-ERR hotkey tracking session already in progress");
                return;
            }
            if a.len() < 4 || !a.at(2).eq_ignore_ascii_case(b"METRICS") {
                resp::error(out, "-ERR METRICS parameter is required");
                return;
            }
            let Some(count) = integer(a.at(3), 1, 2) else {
                resp::error(out, "-ERR METRICS count must be > 0 and <= 2");
                return;
            };
            let mut i = 4;
            let (mut cpu, mut net) = (false, false);
            for _ in 0..count {
                if i >= a.len() {
                    resp::error(
                        out,
                        "-ERR METRICS count does not match number of metric types provided",
                    );
                    return;
                }
                let metric = a.at(i);
                i += 1;
                if metric.eq_ignore_ascii_case(b"CPU") {
                    if cpu {
                        resp::error(out, "-ERR METRICS CPU defined more than once!");
                        return;
                    }
                    cpu = true;
                } else if metric.eq_ignore_ascii_case(b"NET") {
                    if net {
                        resp::error(out, "-ERR METRICS NET defined more than once!");
                        return;
                    }
                    net = true;
                }
            }
            if !cpu && !net {
                resp::error(
                    out,
                    "-ERR METRICS no valid metrics passed. Supported: CPU|NET",
                );
                return;
            }
            let (mut count, mut duration, mut sample, mut slots) = (10, 0, 1, None);
            while i < a.len() {
                if i + 1 >= a.len() {
                    resp::error(out, "-ERR syntax error");
                    return;
                }
                let (key, value) = (a.at(i), a.at(i + 1));
                i += 2;
                let target = if key.eq_ignore_ascii_case(b"COUNT") {
                    Some((&mut count, 1, 64, "-ERR COUNT must be between 1 and 64"))
                } else if key.eq_ignore_ascii_case(b"DURATION") {
                    Some((
                        &mut duration,
                        0,
                        1000000,
                        "-ERR DURATION must be between 0 and 1000000",
                    ))
                } else if key.eq_ignore_ascii_case(b"SAMPLE") {
                    Some((
                        &mut sample,
                        1,
                        i32::MAX as u64,
                        "-ERR SAMPLE ratio must be positive",
                    ))
                } else {
                    None
                };
                if let Some((target, min, max, error)) = target {
                    let Some(n) = integer(value, min, max) else {
                        resp::error(out, error);
                        return;
                    };
                    *target = n;
                    continue;
                }
                if key.eq_ignore_ascii_case(b"SLOTS") {
                    #[cfg(feature = "cluster")]
                    let local_slots = cluster.map(|cluster| || cluster.local_slots());
                    #[cfg(not(feature = "cluster"))]
                    let local_slots: Option<fn() -> Vec<u16>> = None;
                    let Some(local_slots) = local_slots else {
                        resp::error(
                            out,
                            "-ERR SLOTS parameter cannot be used in non-cluster mode",
                        );
                        return;
                    };
                    if slots.is_some() {
                        resp::error(out, "-ERR SLOTS parameter already specified");
                        return;
                    }
                    let Some(n) = integer(value, 1, 16384) else {
                        resp::error(out, "-ERR SLOTS count must be between 1 and 16384");
                        return;
                    };
                    if n as usize > a.len() - i {
                        resp::error(out, "-ERR not enough slot numbers provided");
                        return;
                    }
                    let local = local_slots();
                    let mut selected = Vec::new();
                    for _ in 0..n {
                        let Some(slot) = integer(a.at(i), 0, 16383) else {
                            resp::error(out, "-ERR Invalid or out of range slot");
                            return;
                        };
                        i += 1;
                        if local.binary_search(&(slot as u16)).is_err() {
                            resp::error(out, &format!("-ERR slot {slot} not handled by this node"));
                            return;
                        }
                        selected.push(slot as u16);
                    }
                    selected.sort_unstable();
                    if selected.windows(2).any(|w| w[0] == w[1]) {
                        resp::error(out, "-ERR duplicate slot number");
                        return;
                    }
                    slots = Some(selected);
                } else {
                    resp::error(out, "-ERR syntax error");
                    return;
                }
            }
            let mut random = [0u8; 8];
            let _ = getrandom::fill(&mut random);
            *state = Some(Session {
                active: true,
                start: Instant::now(),
                unix_start: unix_millis(),
                elapsed_ms: 0,
                duration_ms: duration * 1000,
                count: count as usize,
                sample,
                random: u64::from_ne_bytes(random).max(1),
                slots,
                cpu,
                net,
                initial_cpu: process_cpu(),
                cpu_top: Top::default(),
                net_top: Top::default(),
                all_us: 0,
                selected_us: 0,
                sampled_us: 0,
                all_bytes: 0,
                selected_bytes: 0,
                sampled_bytes: 0,
            });
            self.set_hot_active(true);
            out.extend_from_slice(resp::OK);
        } else if sub.eq_ignore_ascii_case(b"STOP") && a.len() == 2 {
            if let Some(s) = state.as_mut()
                && s.active
            {
                s.active = false;
                s.elapsed_ms = s.start.elapsed().as_millis() as u64;
                self.set_hot_active(false);
                out.extend_from_slice(resp::OK);
            } else {
                out.extend_from_slice(resp::nil(v));
            }
        } else if sub.eq_ignore_ascii_case(b"GET") && a.len() == 2 {
            if let Some(s) = state.as_mut() {
                s.reply(
                    v,
                    #[cfg(feature = "cluster")]
                    cluster,
                    out,
                );
            } else {
                out.extend_from_slice(resp::nil(v));
            }
        } else if sub.eq_ignore_ascii_case(b"RESET") && a.len() == 2 {
            if state.as_ref().is_some_and(|s| s.active) {
                resp::error(
                    out,
                    "-ERR hotkey tracking session in progress, stop tracking first",
                );
            } else {
                *state = None;
                self.set_hot_active(false);
                out.extend_from_slice(resp::OK);
            }
        } else if [b"GET".as_slice(), b"STOP", b"RESET"]
            .iter()
            .any(|s| sub.eq_ignore_ascii_case(s))
        {
            resp::wrong_arity(
                out,
                format!(
                    "hotkeys|{}",
                    String::from_utf8_lossy(sub).to_ascii_lowercase()
                )
                .as_bytes(),
            );
        } else {
            resp::error(out, "-ERR unknown subcommand or wrong number of arguments");
        }
    }
}
fn integer(raw: &[u8], min: u64, max: u64) -> Option<u64> {
    let value = std::str::from_utf8(raw).ok()?.parse::<u64>().ok()?;
    (value >= min && value <= max).then_some(value)
}
#[cfg(unix)]
fn process_cpu() -> (u64, u64) {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage initializes the complete output on a successful call.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } != 0 {
        return (0, 0);
    }
    let usage = unsafe { usage.assume_init() };
    let ms = |v: libc::timeval| {
        (v.tv_sec.max(0) as u64)
            .saturating_mul(1000)
            .saturating_add(v.tv_usec.max(0) as u64 / 1000)
    };
    (ms(usage.ru_utime), ms(usage.ru_stime))
}
#[cfg(windows)]
fn process_cpu() -> (u64, u64) {
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn GetProcessTimes(
            process: *mut std::ffi::c_void,
            created: *mut FileTime,
            exited: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }
    let (mut created, mut exited, mut kernel, mut user) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    // SAFETY: the pseudo-handle remains valid and all output pointers are writable FILETIMEs.
    if unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return (0, 0);
    }
    let ms = |v: FileTime| ((u64::from(v.high) << 32) | u64::from(v.low)) / 10000;
    (ms(user), ms(kernel))
}
#[cfg(not(any(unix, windows)))]
fn process_cpu() -> (u64, u64) {
    (0, 0)
}
