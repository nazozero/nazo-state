//! Protocol admission uses per-connection activity cells. Ordinary commands do
//! not contend on a global reader count; a pause transition closes admission,
//! waits for already admitted commands, then publishes its deadline.
use super::{Record, Registry};
use crate::{
    engine::Engine,
    resp::{self, Args},
};
use std::{
    sync::{
        Arc, Mutex, MutexGuard, TryLockError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, UNIX_EPOCH},
};

const ALL: u64 = 1 << 63;
const DEADLINE: u64 = ALL - 1;

#[derive(Default)]
pub(crate) struct Pause {
    transition: AtomicBool,
    state: AtomicU64,
    control: Mutex<()>,
    controller: Mutex<Option<std::thread::Thread>>,
}

pub(crate) enum Admission<'a> {
    Active { _activity: Activity<'a> },
    Exclusive { _exclusive: Exclusive<'a> },
    Blocked(Wait),
}
pub(crate) struct Activity<'a> {
    record: &'a Record,
    pause: &'a Pause,
}
pub(crate) struct Exclusive<'a> {
    registry: &'a Registry,
    control: Option<MutexGuard<'a, ()>>,
}
pub(crate) struct Wait {
    pause: Arc<Pause>,
    writes: bool,
    deadline: Option<Instant>,
}

fn millis(at: Instant) -> u64 {
    crate::engine::clock()
        .sample_at(at)
        .and_then(|(wall, _)| wall.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

impl Pause {
    fn blocked(&self, writes: bool, interrupt: bool) -> bool {
        if !interrupt && self.transition.load(Ordering::SeqCst) {
            return true;
        }
        let state = self.state.load(Ordering::Acquire);
        if state == 0 {
            return false;
        }
        if state & DEADLINE <= millis(Instant::now()) {
            let _ = self
                .state
                .compare_exchange(state, 0, Ordering::AcqRel, Ordering::Acquire);
            return false;
        }
        writes || state & ALL != 0
    }
}

impl Wait {
    fn new(pause: Arc<Pause>, writes: bool) -> Self {
        let mut wait = Self {
            pause,
            writes,
            deadline: None,
        };
        wait.refresh_deadline();
        wait
    }
    fn refresh_deadline(&mut self) {
        if self.pause.transition.load(Ordering::Acquire) {
            self.deadline = None;
            return;
        }
        self.deadline = UNIX_EPOCH
            .checked_add(Duration::from_millis(
                self.pause.state.load(Ordering::Acquire) & DEADLINE,
            ))
            .and_then(|wall| crate::engine::clock().to_instant(wall));
    }
    pub(crate) fn poll(&mut self) -> bool {
        let ready = !self.pause.blocked(self.writes, false);
        if !ready {
            self.refresh_deadline();
        }
        ready
    }
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }
}

impl Drop for Activity<'_> {
    fn drop(&mut self) {
        self.record.executing.store(false, Ordering::SeqCst);
        if self.pause.transition.load(Ordering::SeqCst) {
            // unpark retains a permit if completion races the controller's
            // final scan. No reactor waits for the control mutex just to leave
            // an activity cell; SCRIPT KILL remains reachable during a barrier.
            if let Some(controller) = self.pause.controller.lock().unwrap().as_ref() {
                controller.unpark();
            }
        }
    }
}
impl Drop for Exclusive<'_> {
    fn drop(&mut self) {
        self.registry
            .pause
            .transition
            .store(false, Ordering::SeqCst);
        *self.registry.pause.controller.lock().unwrap() = None;
        drop(self.control.take());
        for client in self.registry.live() {
            if client.waiting.load(Ordering::Acquire) {
                client.wake();
            }
        }
    }
}

impl Registry {
    pub(crate) fn pause_active(&self) -> bool {
        self.pause.transition.load(Ordering::Acquire)
            || self.pause.state.load(Ordering::Acquire) != 0
    }
    pub(crate) fn admit<'a>(
        &'a self,
        record: &'a Record,
        exclusive: bool,
        interrupt: bool,
        classify: impl Fn() -> Option<bool>,
    ) -> Admission<'a> {
        record.executing.store(true, Ordering::SeqCst);
        let activity = Activity {
            record,
            pause: &self.pause,
        };
        // Classification is cold: no catalog lookup or command-clock sample
        // is needed while admission is open and no pause is configured.
        if (self.pause.transition.load(Ordering::SeqCst)
            || self.pause.state.load(Ordering::Acquire) != 0)
            && let Some(writes) = classify()
        {
            if self.pause.blocked(writes, interrupt) {
                drop(activity);
                return Admission::Blocked(Wait::new(self.pause.clone(), writes));
            }
        }
        if !exclusive {
            return Admission::Active {
                _activity: activity,
            };
        }
        drop(activity);
        let control = match self.pause.control.try_lock() {
            Ok(control) => control,
            Err(TryLockError::WouldBlock) => {
                return Admission::Blocked(Wait::new(
                    self.pause.clone(),
                    classify().unwrap_or(false),
                ));
            }
            Err(TryLockError::Poisoned(error)) => {
                panic!("client admission control poisoned: {error}")
            }
        };
        if let Some(writes) = classify()
            && self.pause.blocked(writes, interrupt)
        {
            return Admission::Blocked(Wait::new(self.pause.clone(), writes));
        }
        // SeqCst supplies the store/load ordering between this transition and
        // each connection's activity announcement. They cannot both miss one
        // another; an overlapping command either waits or is awaited.
        *self.pause.controller.lock().unwrap() = Some(std::thread::current());
        self.pause.transition.store(true, Ordering::SeqCst);
        let clients = self
            .clients
            .lock()
            .unwrap()
            .values()
            .filter_map(std::sync::Weak::upgrade)
            .collect::<Vec<_>>();
        while clients
            .iter()
            .any(|client| client.executing.load(Ordering::SeqCst))
        {
            std::thread::park();
        }
        Admission::Exclusive {
            _exclusive: Exclusive {
                registry: self,
                control: Some(control),
            },
        }
    }

    pub(crate) fn pause_snapshot(&self) -> Pending {
        Pending {
            state: self.pause.state.load(Ordering::Acquire),
            changed: false,
        }
    }

    pub(crate) fn pause_command(
        &self,
        db: &impl Engine,
        args: Args<'_>,
        out: &mut Vec<u8>,
    ) -> bool {
        if !control(args) {
            return false;
        }
        let mut pending = self.pause_snapshot();
        if !pending.command(args, db.command_time(), out) {
            return false;
        }
        self.publish_pause(db, pending);
        true
    }

    pub(crate) fn publish_pause(&self, db: &impl Engine, pending: Pending) {
        if pending.changed {
            debug_assert!(self.pause.transition.load(Ordering::Acquire));
            db.set_expiry_pause(pending.state & DEADLINE);
            self.pause.state.store(pending.state, Ordering::Release);
        }
    }
}

pub(crate) fn control(args: Args<'_>) -> bool {
    args.at(0).eq_ignore_ascii_case(b"CLIENT")
        && args.get(1).is_some_and(|sub| {
            sub.eq_ignore_ascii_case(b"PAUSE") || sub.eq_ignore_ascii_case(b"UNPAUSE")
        })
}

pub(crate) fn interrupt(args: Args<'_>) -> bool {
    args.len() == 2
        && args.at(1).eq_ignore_ascii_case(b"KILL")
        && (args.at(0).eq_ignore_ascii_case(b"SCRIPT")
            || args.at(0).eq_ignore_ascii_case(b"FUNCTION"))
}

#[derive(Clone, Copy)]
pub(crate) struct Pending {
    state: u64,
    changed: bool,
}
impl Pending {
    pub(crate) fn command(&mut self, args: Args<'_>, at: Instant, out: &mut Vec<u8>) -> bool {
        if !control(args) {
            return false;
        }
        if args.at(1).eq_ignore_ascii_case(b"UNPAUSE") {
            if args.len() != 2 {
                resp::wrong_arity(out, b"client|unpause");
            } else {
                self.state = 0;
                self.changed = true;
                out.extend_from_slice(resp::OK);
            }
            return true;
        }
        if args.len() < 3 {
            resp::wrong_arity(out, b"client|pause");
            return true;
        }
        if args.len() > 4 {
            resp::error(
                out,
                &format!(
                    "-ERR unknown subcommand or wrong number of arguments for '{}'. Try CLIENT HELP.",
                    String::from_utf8_lossy(args.at(1)),
                ),
            );
            return true;
        }
        let all = match args.get(3) {
            None => true,
            Some(mode) if mode.eq_ignore_ascii_case(b"ALL") => true,
            Some(mode) if mode.eq_ignore_ascii_case(b"WRITE") => false,
            _ => {
                resp::error(out, "-ERR CLIENT PAUSE mode must be WRITE or ALL");
                return true;
            }
        };
        let Ok(timeout) = crate::commands::integer::<i64>(args.at(2)) else {
            resp::error(out, "-ERR timeout is not an integer or out of range");
            return true;
        };
        if timeout < 0 {
            resp::error(out, "-ERR timeout is negative");
            return true;
        }
        let now = millis(at);
        let Some(end) = now
            .checked_add(timeout as u64)
            .filter(|end| *end <= DEADLINE)
        else {
            resp::error(out, "-ERR timeout is out of range");
            return true;
        };
        if self.state & DEADLINE <= now {
            self.state = 0;
        }
        let previous = self.state;
        self.state = (previous & DEADLINE).max(if timeout == 0 { 0 } else { end });
        if self.state > now && (all || previous & ALL != 0) {
            self.state |= ALL;
        }
        self.changed = true;
        out.extend_from_slice(resp::OK);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn transition_waits_for_running_commands_including_closed_transports() {
        for closed in [false, true] {
            let registry = Registry::default();
            let writer = Record::new(1);
            let controller = Record::new(2);
            registry.register(&writer);
            registry.register(&controller);
            std::thread::scope(|scope| {
                let activity = registry.admit(&writer, false, false, || Some(true));
                if closed {
                    writer.closed.store(true, Ordering::Release);
                    assert!(registry.live().iter().all(|record| record.id != writer.id));
                }
                let (acquired, result) = mpsc::channel();
                let gate = &registry;
                let controller = &controller;
                scope.spawn(move || {
                    let _barrier = gate.admit(controller, true, false, || Some(false));
                    acquired.send(()).unwrap();
                });
                let until = Instant::now() + Duration::from_secs(2);
                while !registry.pause.transition.load(Ordering::Acquire) {
                    assert!(
                        Instant::now() < until,
                        "controller never entered its barrier"
                    );
                    std::thread::yield_now();
                }
                assert!(
                    result.try_recv().is_err(),
                    "barrier overtook an admitted command"
                );
                drop(activity);
                result.recv_timeout(Duration::from_secs(2)).unwrap();
            });
        }
    }

    #[test]
    fn transition_keeps_reactors_available_for_script_cancellation() {
        let registry = Registry::default();
        let controller = Record::new(1);
        let ordinary = Record::new(2);
        let interrupter = Record::new(3);
        for record in [&controller, &ordinary, &interrupter] {
            registry.register(record);
        }
        std::thread::scope(|scope| {
            let barrier = registry.admit(&controller, true, false, || Some(false));
            let (finished, result) = mpsc::channel();
            let (gate, ordinary, interrupter) = (&registry, &ordinary, &interrupter);
            scope.spawn(move || {
                let queued = gate.admit(ordinary, false, false, || Some(false));
                assert!(matches!(queued, Admission::Blocked(_)));
                let kill = gate.admit(interrupter, false, true, || Some(false));
                assert!(matches!(kill, Admission::Active { .. }));
                finished.send(()).unwrap();
            });
            result
                .recv_timeout(Duration::from_secs(2))
                .expect("reactor waited on the controller's mutex");
            drop(barrier);
        });
    }
}
