//! A backend io::Err must not consume a caller-owned observation.
//! This supplements the byte-preserved success/RESP-error/unwind assertions.
use super::*;
use crate::engine::{self, Engine, ReadReply};
use nazo_state::{Change, EntryRef};
use std::io;

struct BackendError {
    reads: Cell<usize>,
    expected_key: (usize, usize),
}
impl Engine for BackendError {
    fn replication_database(&self) -> u64 {
        7
    }
    #[cfg(feature = "replication")]
    fn replication_active(&self) -> bool {
        true
    }
    fn get<R>(&self, _: &[u8], _: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        let active = ACTIVE.get().expect("GET must have a live diagnostic owner");
        assert_eq!(active.key, self.expected_key);
        assert_eq!(active.database, Some(7));
        assert!(!active.script);
        #[cfg(feature = "replication")]
        {
            assert_ne!(crate::replication::effects::owner(), 0);
            assert!(crate::replication::effects::collecting());
        }
        self.reads.set(self.reads.get() + 1);
        Err(io::Error::other("injected backend GET error"))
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

fn identity() -> Option<((usize, usize), Option<u64>, bool)> {
    ACTIVE
        .get()
        .map(|active| (active.key, active.database, active.script))
}
fn unexpected_reply(_: &mut Vec<u8>, _: ReadReply<'_>) {
    panic!("backend io::Err must not emit a successful GET reply");
}
fn effects_restored() {
    #[cfg(feature = "replication")]
    {
        assert_eq!(crate::replication::effects::owner(), 0);
        assert!(!crate::replication::effects::collecting());
    }
}

#[test]
fn backend_io_error_restores_local_scopes_before_the_outer_owner_is_dropped() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for direct in [false, true] {
            let registry = Registry::default();
            let record = Record::new(161);
            let _context = enter(
                &registry,
                &record,
                #[cfg(feature = "cluster")]
                &None,
            );
            let root_args = Args::from_spans(b"EXEC", &[(0, 4)]);
            let root = Probe::start(root_args).location(11, true);
            let previous = identity();
            let args = Args::from_spans(b"GETmissing", &[(0, 3), (3, 10)]);
            let backend = BackendError {
                reads: Cell::new(0),
                expected_key: (args.at(0).as_ptr() as usize, args.len()),
            };
            let mut out = b":41\r\n".to_vec();
            if direct {
                let mut owner = Probe::start(args);
                let error = engine::execute_direct_probe_test(
                    &backend,
                    args,
                    &mut out,
                    version,
                    &mut owner,
                    unexpected_reply,
                )
                .unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::Other);
                assert_eq!(error.to_string(), "injected backend GET error");
                assert!(
                    owner.start.is_some(),
                    "io::Err must not finish the caller's Probe"
                );
                assert_eq!(identity(), Some((backend.expected_key, Some(7), false)));
                effects_restored();
                // The engine's local guards have gone, while this actual outer
                // owner remains live until its caller chooses the exit policy.
                drop(owner);
            } else {
                let error = engine::execute_with_reply(
                    &backend,
                    args,
                    &mut out,
                    version,
                    unexpected_reply,
                )
                .unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::Other);
                assert_eq!(error.to_string(), "injected backend GET error");
            }
            assert_eq!(backend.reads.get(), 1);
            assert_eq!(out, b":41\r\n");
            assert_eq!(identity(), previous);
            effects_restored();
            drop(root);
            assert!(ACTIVE.get().is_none());
        }
    }
}
