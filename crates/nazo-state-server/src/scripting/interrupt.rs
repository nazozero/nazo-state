//! Server-owned cancellation state. Never expose debug hooks to Lua code.
use std::sync::{
    Arc, Mutex, OnceLock,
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
pub(crate) struct Registry {
    active: Mutex<Option<Arc<Turn>>>,
    random: Arc<super::random::Sequence>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Eval,
    Function,
}
pub(super) struct Turn {
    state: AtomicU8,
    kind: Kind,
    frame: Option<FunctionFrame>,
    running: OnceLock<Running>,
    pub(super) random: Arc<super::random::Sequence>,
}

struct Running {
    start: std::time::Instant,
    libraries: usize,
    functions: usize,
    canonical_name: Option<Vec<u8>>,
}

pub(super) struct FunctionFrame {
    pub(super) argv: Vec<Vec<u8>>,
    pub(super) key_count: usize,
    pub(super) in_cluster: bool,
    pub(super) oom: bool,
    pub(super) replica: super::ScriptReplica,
}
impl FunctionFrame {
    pub(super) fn name(&self) -> &[u8] {
        &self.argv[1]
    }
    pub(super) fn keys(&self) -> &[Vec<u8>] {
        &self.argv[3..3 + self.key_count]
    }
    pub(super) fn args(&self) -> &[Vec<u8>] {
        &self.argv[3 + self.key_count..]
    }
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
        self.begin_frame(kind, None)
    }
    pub(super) fn begin_function(&self, frame: FunctionFrame) -> Option<Active<'_>> {
        self.begin_frame(Kind::Function, Some(frame))
    }
    fn begin_frame(&self, kind: Kind, frame: Option<FunctionFrame>) -> Option<Active<'_>> {
        let mut guard = self.active.lock().unwrap();
        if guard.is_some() {
            return None;
        }
        let turn = Arc::new(Turn {
            state: AtomicU8::new(READ),
            kind,
            frame,
            running: OnceLock::new(),
            random: self.random.clone(),
        });
        *guard = Some(turn.clone());
        Some(Active {
            registry: self,
            turn,
        })
    }

    /// Control-plane snapshot: never wait for the worker holding a Lua VM.
    pub(crate) fn active_stats(
        &self,
        out: &mut Vec<u8>,
        version: crate::resp_codec::RespVersion,
    ) -> bool {
        let turn = self.active.lock().unwrap().clone();
        let Some(turn) = turn.filter(|item| item.state.load(Acquire) < FINISHED) else {
            return false;
        };
        if turn.kind == Kind::Eval {
            crate::resp::error(out, BUSY);
            return true;
        }
        let Some(snapshot) = turn.running.get() else {
            return false;
        };
        let Some(frame) = turn.frame.as_ref() else {
            return false;
        };
        super::function_commands::stats(
            out,
            version,
            snapshot.libraries,
            snapshot.functions,
            Some((
                frame,
                snapshot
                    .canonical_name
                    .as_deref()
                    .unwrap_or_else(|| frame.name()),
                snapshot.start.elapsed(),
            )),
        );
        true
    }

    pub(crate) fn kill(&self, kind: Kind, out: &mut Vec<u8>) {
        let slot = self.active.lock().unwrap();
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
        self.registry.active.lock().unwrap().take();
    }
}

impl Turn {
    pub(super) fn frame(&self) -> &FunctionFrame {
        self.frame
            .as_ref()
            .expect("function turn owns its validated wire arguments")
    }
    pub(super) fn mark_running(&self, name: &[u8], libraries: usize, functions: usize) {
        let _ = self.running.set(Running {
            start: std::time::Instant::now(),
            libraries,
            functions,
            canonical_name: (name != self.frame().name()).then(|| name.to_vec()),
        });
    }
    pub(super) fn cancelled(&self) -> bool {
        self.state.load(Acquire) == CANCELLED
    }
    pub(super) fn write_started(&self) -> bool {
        self.state.load(Acquire) == WRITE
    }
    pub(super) fn start_write(&self) -> bool {
        matches!(
            self.state.compare_exchange(READ, WRITE, AcqRel, Acquire),
            Ok(_) | Err(WRITE)
        )
    }
}
