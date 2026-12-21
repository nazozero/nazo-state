//! Server-owned cancellation state. Never expose debug hooks to Lua code.
use std::sync::{
    Arc, Mutex,
    atomic::{
        AtomicU8,
        Ordering::{AcqRel, Acquire},
    },
};

const READ: u8 = 0;
const WRITE: u8 = 1;
const CANCELLED: u8 = 2;
const FINISHED: u8 = 3;
pub(super) const BUSY: &str =
    "-BUSY Redis is busy running a script. You can only call SCRIPT KILL or SHUTDOWN NOSAVE.";

#[derive(Default)]
pub(crate) struct Registry(Mutex<Option<Arc<Turn>>>);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Eval,
    Function,
}
pub(super) struct Turn {
    state: AtomicU8,
    kind: Kind,
}
impl Kind {
    pub(super) fn killed_error(self) -> &'static str {
        // The Lua engine's shared abort message also applies to functions.
        "-ERR Script killed by user with SCRIPT KILL..."
    }
}

pub(super) struct Active<'a> {
    registry: &'a Registry,
    turn: Arc<Turn>,
}

impl Registry {
    pub(super) fn begin(&self, kind: Kind) -> Option<Active<'_>> {
        let mut guard = self.0.lock().unwrap();
        if guard.is_some() {
            return None;
        }
        let turn = Arc::new(Turn {
            state: AtomicU8::new(READ),
            kind,
        });
        *guard = Some(turn.clone());
        Some(Active {
            registry: self,
            turn,
        })
    }

    pub(crate) fn kill(&self, kind: Kind, out: &mut Vec<u8>) {
        let slot = self.0.lock().unwrap();
        let Some(turn) = slot.as_ref() else {
            crate::resp::error(out, "-NOTBUSY No scripts in execution right now.");
            return;
        };
        if turn.kind != kind {
            let why = match turn.state.load(Acquire) {
                FINISHED => "-NOTBUSY No scripts in execution right now.",
                WRITE => {
                    "-UNKILLABLE Sorry the script already executed write commands against the dataset. You can either wait the script termination or kill the server in a hard way using the SHUTDOWN NOSAVE command."
                }
                _ if turn.kind == Kind::Function => {
                    "-BUSY Redis is busy running a script. You can only call FUNCTION KILL or SHUTDOWN NOSAVE."
                }
                _ => BUSY,
            };
            crate::resp::error(out, why);
            return;
        }
        match turn
            .state
            .compare_exchange(READ, CANCELLED, AcqRel, Acquire)
        {
            Ok(_) | Err(CANCELLED) => out.extend_from_slice(crate::resp::OK),
            Err(WRITE) => crate::resp::error(
                out,
                "-UNKILLABLE Sorry the script already executed write commands against the dataset. You can either wait the script termination or kill the server in a hard way using the SHUTDOWN NOSAVE command.",
            ),
            Err(_) => crate::resp::error(out, "-NOTBUSY No scripts in execution right now."),
        }
    }
}

impl Active<'_> {
    pub(super) fn token(&self) -> &Arc<Turn> {
        &self.turn
    }
    pub(super) fn finished_cancelled(&self) -> bool {
        self.turn.state.swap(FINISHED, AcqRel) == CANCELLED
    }
}

impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.registry.0.lock().unwrap().take();
    }
}

impl Turn {
    pub(super) fn cancelled(&self) -> bool {
        self.state.load(Acquire) == CANCELLED
    }
    pub(super) fn start_write(&self) -> bool {
        matches!(
            self.state.compare_exchange(READ, WRITE, AcqRel, Acquire),
            Ok(_) | Err(WRITE)
        )
    }
}
