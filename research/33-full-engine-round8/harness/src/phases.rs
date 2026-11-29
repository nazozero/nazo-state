//! Diagnostic-only callback boundary sampling. Not a lock-wait measurement.
use super::{cpu_ns, distribution};
use serde_json::{Value, json};
use std::cell::Cell;
use std::time::Instant;

#[derive(Clone, Copy, Default)]
struct State {
    enabled: bool,
    entered: Option<Instant>,
    exited: Option<Instant>,
}
thread_local! {
    static STATE: Cell<State> = const { Cell::new(State { enabled:false, entered:None, exited:None }) };
}

pub struct Callback(bool);
impl Callback {
    #[inline]
    pub fn enter() -> Self {
        let enabled = STATE.with(|state| {
            let mut current = state.get();
            if current.enabled {
                assert!(
                    current.entered.is_none(),
                    "one callback per sampled public operation"
                );
                current.entered = Some(Instant::now());
                state.set(current);
            }
            current.enabled
        });
        Self(enabled)
    }
}
impl Drop for Callback {
    #[inline]
    fn drop(&mut self) {
        if self.0 {
            let exited = Instant::now();
            STATE.with(|state| {
                let mut current = state.get();
                current.exited = Some(exited);
                state.set(current);
            });
        }
    }
}

pub struct Token {
    start: Instant,
    cpu: u64,
}
#[derive(Clone, Copy)]
pub struct Sample {
    pre: Option<u64>,
    callback: Option<u64>,
    post: Option<u64>,
    wall: u64,
    cpu: u64,
}
pub fn begin() -> Token {
    STATE.with(|state| {
        state.set(State {
            enabled: true,
            entered: None,
            exited: None,
        })
    });
    let cpu = cpu_ns(libc::CLOCK_THREAD_CPUTIME_ID);
    let start = Instant::now();
    Token { start, cpu }
}
impl Token {
    pub fn finish(self) -> Sample {
        let end = Instant::now();
        let cpu = cpu_ns(libc::CLOCK_THREAD_CPUTIME_ID) - self.cpu;
        let state = STATE.with(|state| {
            let value = state.get();
            state.set(State::default());
            value
        });
        let (pre, callback, post) = match (state.entered, state.exited) {
            (Some(entered), Some(exited)) => (
                Some(entered.duration_since(self.start).as_nanos() as u64),
                Some(exited.duration_since(entered).as_nanos() as u64),
                Some(end.duration_since(exited).as_nanos() as u64),
            ),
            (None, None) => (None, None, None),
            _ => panic!("incomplete sampled callback"),
        };
        Sample {
            pre,
            callback,
            post,
            wall: end.duration_since(self.start).as_nanos() as u64,
            cpu,
        }
    }
}
#[derive(Default)]
struct Role {
    joint: Vec<Sample>,
    pre: Vec<u64>,
    callback: Vec<u64>,
    post: Vec<u64>,
    wall: Vec<u64>,
    cpu: Vec<u64>,
    missing: usize,
}
impl Role {
    fn new(capacity: usize) -> Self {
        Self {
            joint: Vec::with_capacity(capacity),
            pre: Vec::with_capacity(capacity),
            callback: Vec::with_capacity(capacity),
            post: Vec::with_capacity(capacity),
            wall: Vec::with_capacity(capacity),
            cpu: Vec::with_capacity(capacity),
            missing: 0,
        }
    }
    fn push(&mut self, sample: Sample) {
        self.joint.push(sample);
        if let (Some(pre), Some(callback), Some(post)) = (sample.pre, sample.callback, sample.post)
        {
            assert_eq!(pre + callback + post, sample.wall);
            self.pre.push(pre);
            self.callback.push(callback);
            self.post.push(post);
        } else {
            self.missing += 1;
        }
        self.wall.push(sample.wall);
        self.cpu.push(sample.cpu);
    }
    fn append(&mut self, other: &mut Self) {
        self.joint.append(&mut other.joint);
        self.pre.append(&mut other.pre);
        self.callback.append(&mut other.callback);
        self.post.append(&mut other.post);
        self.wall.append(&mut other.wall);
        self.cpu.append(&mut other.cpu);
        self.missing += other.missing;
    }
    fn json(&mut self) -> Value {
        self.joint
            .sort_unstable_by_key(|sample| std::cmp::Reverse(sample.wall));
        let slowest: Vec<_> = self
            .joint
            .iter()
            .take(64)
            .map(|sample| {
                json!({"pre_ns":sample.pre,"callback_ns":sample.callback,
                "post_ns":sample.post,"wall_ns":sample.wall,"cpu_ns":sample.cpu})
            })
            .collect();
        json!({"samples":self.wall.len(),"missing_callback_samples":self.missing,"pre_callback_ns":distribution(&mut self.pre),"callback_ns":distribution(&mut self.callback),"post_callback_ns":distribution(&mut self.post),"operation_wall_ns":distribution(&mut self.wall),"operation_cpu_ns":distribution(&mut self.cpu),"slowest_joint_samples":slowest,"joint_scope":"64 slowest sampled operations preserve actual within-operation phase association; marginal percentiles must not be added"})
    }
}
#[derive(Default)]
pub struct Samples {
    read: Role,
    write: Role,
}
impl Samples {
    pub fn new(capacity: usize) -> Self {
        Self {
            read: Role::new(capacity),
            write: Role::new(capacity),
        }
    }
    pub fn push(&mut self, read: bool, sample: Sample) {
        if read {
            self.read.push(sample);
        } else {
            self.write.push(sample);
        }
    }
    pub fn append(&mut self, other: &mut Self) {
        self.read.append(&mut other.read);
        self.write.append(&mut other.write);
    }
    pub fn json(&mut self) -> Value {
        json!({"sampling":"every 1024th operation per thread, including operation 0; systematic rather than random","timing_admissible":false,"pre_callback_scope":"hash + lock admission + lookup + callback-entry instrumentation; not pure lock waiting","post_callback_scope":"publish + unlock + native Drop + return; no callback data for byte SET","cpu_scope":"thread CPU clocks include their measurement overhead; not hardware cycles","read":self.read.json(),"write":self.write.json()})
    }
}
