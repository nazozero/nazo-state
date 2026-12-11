//! An outer observation must survive a direct fallback's children and exits.
//! The common assertions run against each revision's actual direct-entry policy.
use super::*;
use crate::{
    database::Database,
    engine::{self, Memory, ReadReply},
};
use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};

struct Command {
    data: Vec<u8>,
    spans: Vec<(usize, usize)>,
}
impl Command {
    fn new(argv: &[&[u8]]) -> Self {
        let mut data = Vec::new();
        let spans = argv
            .iter()
            .map(|argument| {
                let start = data.len();
                data.extend_from_slice(argument);
                (start, data.len())
            })
            .collect();
        Self { data, spans }
    }
    fn args(&self) -> Args<'_> {
        Args::from_spans(&self.data, &self.spans)
    }
}
type Snapshot = ((usize, usize), bool, bool, Option<u64>, bool, u64);
fn active() -> Option<Snapshot> {
    ACTIVE.get().map(|active| {
        (
            active.key,
            active.transaction,
            active.rejected,
            active.database,
            active.script,
            {
                #[cfg(feature = "lua")]
                {
                    active.reply_errors
                }
                #[cfg(not(feature = "lua"))]
                {
                    0
                }
            },
        )
    })
}
fn key(command: &Command) -> (usize, usize) {
    (command.args().at(0).as_ptr() as usize, command.args().len())
}
fn preserve_markers() {
    ACTIVE.update(|active| {
        active.map(|mut active| {
            active.rejected = true;
            #[cfg(feature = "lua")]
            {
                active.reply_errors = 7;
            }
            active
        })
    });
}
fn encode(out: &mut Vec<u8>, reply: ReadReply<'_>) {
    match reply {
        ReadReply::Value { bytes, .. } => resp::bulk(out, bytes),
        ReadReply::Array(_) => panic!("GET must use its scalar reply callback"),
    };
}

#[test]
fn a_direct_owner_survives_nested_children_and_callback_unwind() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let memory = Memory::new(4);
        let named = Database::new(&memory, 3);
        let set = Command::new(&[b"SET", b"present", b"value"]);
        let mut setup = Vec::new();
        engine::execute_version(&named, set.args(), &mut setup, version).unwrap();
        assert_eq!(setup, b"+OK\r\n");

        let registry = Registry::default();
        let record = Record::new(158);
        let _context = enter(
            &registry,
            &record,
            #[cfg(feature = "cluster")]
            &None,
        );
        let root_args = Command::new(&[b"EVAL", b"return 0", b"0"]);
        let root = Probe::start(root_args.args()).location(9, true);
        preserve_markers();
        let previous = active();
        let get = Command::new(&[b"GET", b"present"]);
        let ping = Command::new(&[b"PING"]);
        let mut owner = Probe::start(get.args());
        assert!(owner.start.is_some());
        let mut out = b":17\r\n".to_vec();
        let stopped = catch_unwind(AssertUnwindSafe(|| {
            engine::execute_direct_probe_test(
                &named,
                get.args(),
                &mut out,
                version,
                &mut owner,
                |out, reply| {
                    assert_eq!(active(), Some((key(&get), false, false, Some(3), false, 0)));
                    #[cfg(feature = "lua")]
                    reply_error(b"-ERR attributed to current owner\r\n", true);
                    let current = active();
                    // This is a real nested command, not another entry for GET.
                    let mut child_reply = Vec::new();
                    engine::execute_version(&named, ping.args(), &mut child_reply, version)
                        .unwrap();
                    assert_eq!(child_reply, b"+PONG\r\n");
                    assert_eq!(active(), current);
                    encode(out, reply);
                    panic_any(158_u64);
                },
            )
            .unwrap();
        }));
        assert_eq!(stopped.unwrap_err().downcast_ref::<u64>(), Some(&158));
        assert_eq!(out, b":17\r\n$5\r\nvalue\r\n");
        assert!(
            owner.start.is_some(),
            "direct dispatch must not finish its caller's Probe"
        );
        assert_eq!(
            active(),
            Some((
                key(&get),
                false,
                false,
                Some(3),
                false,
                u64::from(cfg!(feature = "lua"))
            ))
        );
        drop(owner);
        assert_eq!(
            active(),
            previous,
            "all outer markers must survive child unwind"
        );

        // A second ordinary child proves there is no retained read borrow or
        // stale ACTIVE state after the reply callback unwinds.
        let mut child_reply = Vec::new();
        engine::execute_version(&named, get.args(), &mut child_reply, version).unwrap();
        assert_eq!(child_reply, b"$5\r\nvalue\r\n");
        assert_eq!(active(), previous);
        drop(root);
        assert!(active().is_none());
    }
}

#[test]
fn a_direct_owner_retains_nil_prefix_quit_and_early_error_completion() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let memory = Memory::new(4);
        let named = Database::new(&memory, 2);
        let registry = Registry::default();
        let record = Record::new(159);
        let _context = enter(
            &registry,
            &record,
            #[cfg(feature = "cluster")]
            &None,
        );
        let root_args = Command::new(&[b"EXEC"]);
        let root = Probe::start(root_args.args()).location(11, true);
        preserve_markers();
        let previous = active();
        for (command, close, reply) in [
            (
                Command::new(&[b"GET", b"absent"]),
                false,
                if version == RespVersion::Resp2 {
                    b"$-1\r\n".as_slice()
                } else {
                    b"_\r\n".as_slice()
                },
            ),
            (Command::new(&[b"QUIT"]), true, b"+OK\r\n".as_slice()),
            (
                Command::new(&[b"GET"]),
                false,
                b"-ERR wrong number of arguments for 'get' command\r\n".as_slice(),
            ),
        ] {
            let mut owner = Probe::start(command.args());
            let mut out = b":23\r\n".to_vec();
            let prefix = out.len();
            assert_eq!(
                engine::execute_direct_probe_test(
                    &named,
                    command.args(),
                    &mut out,
                    version,
                    &mut owner,
                    encode
                )
                .unwrap(),
                close
            );
            assert_eq!(&out[..prefix], b":23\r\n");
            assert_eq!(&out[prefix..], reply);
            assert!(owner.start.is_some());
            assert_eq!(active().unwrap().0, key(&command));
            assert_eq!(active().unwrap().3, Some(2));
            owner.finish(command.args(), &out[prefix..], 0);
            assert_eq!(active(), previous);
        }
        drop(root);
        assert!(active().is_none());
    }
}

#[test]
fn an_inactive_duplicate_cannot_finish_or_clear_the_real_owner() {
    let memory = Memory::new(1);
    let named = Database::new(&memory, 4);
    let registry = Registry::default();
    let record = Record::new(160);
    let context = enter(
        &registry,
        &record,
        #[cfg(feature = "cluster")]
        &None,
    );
    let command = Command::new(&[b"GET", b"absent"]);
    let owner = Probe::start(command.args());
    let mut duplicate = Probe::start(command.args());
    assert!(duplicate.start.is_none());
    let mut out = Vec::new();
    assert!(
        !engine::execute_direct_probe_test(
            &named,
            command.args(),
            &mut out,
            RespVersion::Resp3,
            &mut duplicate,
            encode
        )
        .unwrap()
    );
    assert_eq!(out, b"_\r\n");
    assert!(owner.start.is_some());
    let expected = Some((key(&command), false, false, Some(4), false, 0));
    assert_eq!(active(), expected);
    drop(duplicate);
    assert_eq!(active(), expected);
    owner.finish(command.args(), &out, 0);
    assert!(active().is_none());
    drop(context);

    // The same entry also works without any diagnostic Context or owner.
    let mut inactive = Probe::start(command.args());
    assert!(inactive.start.is_none());
    out.clear();
    assert!(
        !engine::execute_direct_probe_test(
            &named,
            command.args(),
            &mut out,
            RespVersion::Resp2,
            &mut inactive,
            encode
        )
        .unwrap()
    );
    assert_eq!(out, b"$-1\r\n");
    assert!(active().is_none());
}
