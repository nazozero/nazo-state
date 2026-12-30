use super::*;
use nazo_state::{Change, EntryRef};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    owner: u64,
    keys: Option<BTreeSet<Vec<u8>>>,
    replacement: Option<(u8, Vec<u8>)>,
}

fn snapshot() -> Snapshot {
    CURRENT.with_borrow(|current| Snapshot {
        owner: current.owner,
        keys: current.keys.clone(),
        replacement: current
            .replacement
            .as_ref()
            .map(|replacement| match replacement {
                Replacement::Command(frame) => (0, frame.clone()),
                Replacement::ForcedCommand(frame) => (1, frame.clone()),
                #[cfg(feature = "lua")]
                Replacement::Script(images) => (
                    3,
                    images
                        .rows
                        .values()
                        .flat_map(|(_, frame)| frame.iter().copied())
                        .collect(),
                ),
                #[cfg(feature = "search")]
                Replacement::DropIndex(index) => (2, index.clone()),
            }),
    })
}

struct IsolatedContext(Context);
impl IsolatedContext {
    fn new() -> Self {
        Self(CURRENT.with_borrow_mut(std::mem::take))
    }
}
impl Drop for IsolatedContext {
    fn drop(&mut self) {
        CURRENT.with_borrow_mut(|current| *current = std::mem::take(&mut self.0));
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Effect {
        frame: Vec<u8>,
        keys: Vec<Vec<u8>>,
        owner: u64,
        context: Snapshot,
    },
    Failed(Snapshot),
}

#[derive(Default)]
struct Probe {
    forbidden: Cell<bool>,
    entry_error: Cell<bool>,
    entry_panic: Cell<bool>,
    effect_panic: Cell<bool>,
    entries: RefCell<Vec<Vec<u8>>>,
    events: RefCell<Vec<Event>>,
}

impl Engine for Probe {
    fn replication_active(&self) -> bool {
        assert!(
            !self.forbidden.get(),
            "inactive scope queried engine metadata"
        );
        true
    }
    fn replication_entry<R>(
        &self,
        physical: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        assert!(!self.forbidden.get(), "inactive scope read engine metadata");
        self.entries.borrow_mut().push(physical.to_vec());
        assert!(!self.entry_panic.replace(false), "injected metadata panic");
        if self.entry_error.get() {
            Err(io::Error::other("injected metadata error"))
        } else {
            Ok(read(None))
        }
    }
    fn replicate_effect(&self, frame: Vec<u8>, keys: Vec<Vec<u8>>, owner: u64) {
        assert!(!self.forbidden.get(), "inactive scope published an effect");
        self.events.borrow_mut().push(Event::Effect {
            frame,
            keys,
            owner,
            context: snapshot(),
        });
        assert!(!self.effect_panic.get(), "injected publication panic");
    }
    fn replication_failed(&self) {
        assert!(!self.forbidden.get(), "inactive scope failed replication");
        self.events.borrow_mut().push(Event::Failed(snapshot()));
    }
    fn get<R>(&self, _: &[u8], _: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        panic!("unexpected storage read");
    }
    fn update<R>(
        &self,
        _: &[u8],
        _: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        panic!("unexpected storage update");
    }
    fn put(&self, _: &[u8], _: &[u8], _: Option<Instant>) -> io::Result<()> {
        panic!("unexpected storage put");
    }
    fn delete(&self, _: &[u8]) -> io::Result<bool> {
        panic!("unexpected storage delete");
    }
    fn replace_many(&self, _: &[(&[u8], &[u8])]) -> io::Result<()> {
        panic!("unexpected storage replacement");
    }
    fn remove_many<'a>(&self, _: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        panic!("unexpected storage removal");
    }
    fn expire(&self, _: &[u8], _: Option<Instant>) -> io::Result<bool> {
        panic!("unexpected storage expiry");
    }
    fn expire_if(
        &self,
        _: &[u8],
        _: Option<Instant>,
        _: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        panic!("unexpected conditional storage expiry");
    }
    fn sweep(&self) -> io::Result<()> {
        panic!("unexpected storage sweep");
    }
    fn read_many_dyn<R>(
        &self,
        _: &[&[u8]],
        _: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        panic!("unexpected storage read batch");
    }
}

fn outer_args() -> Args<'static> {
    Args::from_spans(b"SEToutervalue", &[(0, 3), (3, 8), (8, 13)])
}

fn inner_args() -> Args<'static> {
    Args::from_spans(b"SETinnervalue", &[(0, 3), (3, 8), (8, 13)])
}

const OUTER_FRAME: &[u8] =
    b"*2\r\n$6\r\nSELECT\r\n$1\r\n0\r\n*3\r\n$3\r\nSET\r\n$5\r\nouter\r\n$5\r\nvalue\r\n";
const INNER_FRAME: &[u8] =
    b"*2\r\n$6\r\nSELECT\r\n$1\r\n0\r\n*3\r\n$3\r\nSET\r\n$5\r\ninner\r\n$5\r\nvalue\r\n";

#[test]
fn canonical_frames_preserve_sequence_and_only_force_propagates_empty_writes() {
    let _context = IsolatedContext::new();
    let db = Probe::default();
    let trim = &[b"TRIMSLOTS".as_slice(), b"1", b"0", b"0"];
    canonical(trim);
    force(trim);
    assert!(snapshot().replacement.is_none());

    let args = Args::Borrowed(trim);
    let command = Command::begin_enabled(&db, 0, args, true);
    canonical(trim);
    command.finish(&db, 0, args, b"+OK\r\n");
    assert!(db.events.borrow().is_empty());

    let command = Command::begin_enabled(&db, 0, args, true);
    force(trim);
    command.finish(&db, 0, args, b"+OK\r\n");
    let Event::Effect { frame, keys, .. } = db.events.borrow_mut().remove(0) else {
        panic!("missing forced frame");
    };
    assert!(keys.is_empty());
    assert_eq!(frame, b"*2\r\n$6\r\nSELECT\r\n$1\r\n0\r\n*4\r\n$9\r\nTRIMSLOTS\r\n$1\r\n1\r\n$1\r\n0\r\n$1\r\n0\r\n");

    let command = Command::begin_enabled(&db, 0, inner_args(), true);
    written(b"inner");
    canonical_sequence(&[&[b"SET", b"inner", b"value"], &[b"DEL", b"inner"]]);
    command.finish(&db, 0, inner_args(), b"+OK\r\n");
    let Event::Effect { frame, .. } = db.events.borrow_mut().remove(0) else {
        panic!("missing ordered frames");
    };
    assert_eq!(
        frame,
        [INNER_FRAME, b"*2\r\n$3\r\nDEL\r\n$5\r\ninner\r\n"].concat()
    );
}

#[test]
fn root_metadata_panic_restores_the_inactive_effect_context() {
    let _context = IsolatedContext::new();
    let baseline = snapshot();
    let db = Probe::default();
    db.entry_panic.set(true);
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _command = Command::begin_enabled(&db, 0, inner_args(), true);
        }))
        .is_err()
    );
    assert_eq!(snapshot(), baseline);
    assert!(db.events.borrow().is_empty());
}

#[test]
fn nested_metadata_panic_preserves_accepted_outer_effects() {
    let _context = IsolatedContext::new();

    let baseline = snapshot();
    let db = Probe::default();
    let outer = Command::begin_enabled(&db, 0, outer_args(), true);
    let token = owner();
    assert_eq!(written(b"outer"), token);
    canonical(&[b"SET", b"outer", b"value"]);
    let before = snapshot();
    db.entry_panic.set(true);
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _command = Command::begin_enabled(&db, 0, inner_args(), true);
        }))
        .is_err()
    );
    assert_eq!(snapshot(), before);

    // An ordinary metadata error retains the existing non-failing observation
    // contract, and both explicit drop and unwind restore the same parent.
    db.entry_error.set(true);
    drop(Command::begin_enabled(&db, 0, inner_args(), true));
    assert_eq!(snapshot(), before);
    db.entry_error.set(false);
    assert_eq!(written(b"after"), token);
    outer.finish(&db, 0, outer_args(), b"+OK\r\n");
    let mut publication = baseline.clone();
    publication.owner = token;
    assert_eq!(
        *db.events.borrow(),
        vec![Event::Effect {
            frame: OUTER_FRAME.to_vec(),
            keys: vec![b"after".to_vec(), b"outer".to_vec()],
            owner: token,
            context: publication,
        }]
    );
    assert_eq!(snapshot(), baseline);
}

#[test]
fn inactive_nested_effect_scopes_preserve_outer_collection_without_metadata_or_tls() {
    let _context = IsolatedContext::new();

    let baseline = snapshot();
    let db = Probe::default();
    let mut outer = Command::begin_enabled(&db, 0, outer_args(), true);
    let token = owner();
    assert_ne!(token, 0);
    outer.observe(&db, b"outer");
    assert_eq!(written(b"outer"), token);
    canonical(&[b"SET", b"outer", b"value"]);
    let before = snapshot();
    let entry_count = db.entries.borrow().len();
    db.forbidden.set(true);

    // A live mutable TLS borrow detects even a read of the active collector.
    // The inactive scope must not touch it on construction, observation, finish
    // or drop, and the strict engine rejects metadata work as well.
    CURRENT.with_borrow_mut(|_| {
        let mut inactive = Command::begin_enabled(&db, 0, inner_args(), false);
        inactive.observe(&db, b"inner");
        inactive.finish(&db, 0, inner_args(), b"+OK\r\n");
        drop(Command::begin_enabled(&db, 0, inner_args(), false));
    });
    assert_eq!(snapshot(), before);

    let failed: io::Result<()> = {
        let _inactive = Command::begin_enabled(&db, 0, inner_args(), false);
        Err(io::Error::other("injected command error"))
    };
    assert!(failed.is_err());
    assert_eq!(snapshot(), before);
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _inactive = Command::begin_enabled(&db, 0, inner_args(), false);
            panic!("injected command panic");
        }))
        .is_err()
    );
    assert_eq!(snapshot(), before);
    assert_eq!(db.entries.borrow().len(), entry_count);
    assert!(db.events.borrow().is_empty());

    db.forbidden.set(false);
    assert_eq!(written(b"after"), token);
    outer.finish(&db, 0, outer_args(), b"+OK\r\n");
    let mut during_publication = baseline.clone();
    during_publication.owner = token;
    assert_eq!(
        *db.events.borrow(),
        vec![Event::Effect {
            frame: OUTER_FRAME.to_vec(),
            keys: vec![b"after".to_vec(), b"outer".to_vec()],
            owner: token,
            context: during_publication,
        }]
    );
    assert_eq!(snapshot(), baseline);
}

#[test]
fn active_effect_scopes_restore_context_before_publication_and_after_all_exits() {
    let _context = IsolatedContext::new();

    // Seed an enclosing collector separately from its owner. Each command
    // must acquire and release its own owner while restoring this collector.
    CURRENT.with_borrow_mut(|current| {
        current.keys = Some(BTreeSet::from([b"saved".to_vec()]));
        current.replacement = Some(Replacement::ForcedCommand(b"saved frame".to_vec()));
    });
    let saved = snapshot();
    assert_eq!(saved.owner, 0);

    #[derive(Clone, Copy, Debug)]
    enum Exit {
        Drop,
        Error,
        Unwind,
        EmptyFinish,
        ExecFinish,
        EncodingError,
        PublicationPanic,
        Finish,
    }
    for exit in [
        Exit::Drop,
        Exit::Error,
        Exit::Unwind,
        Exit::EmptyFinish,
        Exit::ExecFinish,
        Exit::EncodingError,
        Exit::PublicationPanic,
        Exit::Finish,
    ] {
        let db = Probe::default();
        let args = if matches!(exit, Exit::ExecFinish) {
            Args::from_spans(b"EXEC", &[(0, 4)])
        } else {
            inner_args()
        };
        let command = Command::begin_enabled(&db, 0, args, true);
        let token = owner();
        assert_ne!(token, 0);
        if !matches!(exit, Exit::EmptyFinish) {
            assert_eq!(written(b"inner"), token);
            if !matches!(exit, Exit::EncodingError) {
                canonical(&[b"SET", b"inner", b"value"]);
            }
        }
        match exit {
            Exit::Drop => drop(command),
            Exit::Error => {
                let failed: io::Result<()> = {
                    let _command = command;
                    Err(io::Error::other("injected command error"))
                };
                assert!(failed.is_err());
            }
            Exit::Unwind => {
                assert!(
                    catch_unwind(AssertUnwindSafe(|| {
                        let _command = command;
                        panic!("injected command panic");
                    }))
                    .is_err()
                );
            }
            Exit::EmptyFinish | Exit::ExecFinish | Exit::Finish => {
                command.finish(&db, 0, args, b"+OK\r\n");
            }
            Exit::EncodingError => {
                db.entry_error.set(true);
                command.finish(&db, 0, args, b"-ERR injected command error\r\n");
            }
            Exit::PublicationPanic => {
                db.effect_panic.set(true);
                assert!(
                    catch_unwind(AssertUnwindSafe(|| {
                        command.finish(&db, 0, args, b"+OK\r\n");
                    }))
                    .is_err()
                );
            }
        }
        assert_eq!(snapshot(), saved, "context after {exit:?}");
        let mut during_publication = saved.clone();
        during_publication.owner = token;
        let expected = match exit {
            Exit::EncodingError => vec![Event::Failed(during_publication)],
            Exit::PublicationPanic | Exit::Finish => vec![Event::Effect {
                frame: INNER_FRAME.to_vec(),
                keys: vec![b"inner".to_vec()],
                owner: token,
                context: during_publication,
            }],
            _ => Vec::new(),
        };
        assert_eq!(*db.events.borrow(), expected, "publication after {exit:?}");
    }
}

#[cfg(feature = "lua")]
#[test]
fn script_images_cover_only_confirmed_prepared_keys() {
    let _context = IsolatedContext::new();
    let db = Probe::default();
    let args = Args::Borrowed(&[b"EVAL", b"test", b"0"]);
    let command = Command::begin(&db, 3, args);
    let mut batch = ScriptImages::default();
    let a = nazo_state::DatabaseId(3).with_key(b"a", <[u8]>::to_vec);
    let b = nazo_state::DatabaseId(3).with_key(b"b", <[u8]>::to_vec);
    let c = nazo_state::DatabaseId(4).with_key(b"c", <[u8]>::to_vec);
    batch.push(&a, None).unwrap();
    batch.push(&b, None).unwrap();
    batch.push(&c, None).unwrap();
    written(&a);
    written(&c);
    written(b"unrelated-expiry");
    batch.committed();
    command.finish(&db, 3, args, b"-ERR error after successful prefix\r\n");
    let events = db.events.borrow();
    let [Event::Effect { frame, keys, .. }] = events.as_slice() else {
        panic!("{events:?}");
    };
    assert_eq!(keys, &[a, c]);
    let mut expected = Vec::new();
    for part in [
        &[b"SELECT".as_slice(), b"3"][..],
        &[b"DEL", b"a"],
        &[b"SELECT", b"4"],
        &[b"DEL", b"c"],
    ] {
        crate::resp::command(&mut expected, part);
    }
    assert_eq!(frame, &expected);
    assert!(db.entries.borrow().is_empty());
}

#[cfg(all(feature = "lua", feature = "search"))]
#[test]
fn committed_catalog_only_scope_does_not_reencode_private_catalog_key() {
    let _context = IsolatedContext::new();
    let db = Probe::default();
    let args = Args::Borrowed(&[b"EVAL", b"test", b"0"]);
    let command = Command::begin(&db, 0, args);
    // The inner semantic catalog command has already published its effect.
    // The enclosing storage commit reports the same physical catalog key.
    written(nazo_state::native::catalog::SEARCH);
    ScriptImages::default().committed();
    db.forbidden.set(true);
    command.finish(&db, 0, args, b"+OK\r\n");
    assert!(db.entries.borrow().is_empty());
    assert!(db.events.borrow().is_empty());
}
