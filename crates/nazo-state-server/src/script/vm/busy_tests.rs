//! Synchronize outside the script's atomic storage scope. A key written by
//! the controller cannot be used as a signal while EVAL holds the shards.
use crate::{EmbeddedCommands, EmbeddedConnection, resp_codec::RespVersion};
use nazo_state::ByteStore;
use omnilua::{Lua, Table};
use std::{
    cell::Cell,
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    time::{Duration, Instant},
};

const WATCHDOG: Duration = Duration::from_secs(15);

struct Gate {
    reached: Sender<()>,
    resume: Receiver<()>,
}

thread_local! {
    // Embedded EVAL constructs its VM on the calling thread. No other test,
    // library VM or production build gets this callback.
    static NEXT_EVAL: Cell<Option<Gate>> = const { Cell::new(None) };
}

pub(super) fn install(lua: &Lua, base: &Table) -> omnilua::Result<()> {
    let Some(Gate { reached, resume }) = NEXT_EVAL.take() else {
        return Ok(());
    };
    let reached = Cell::new(Some(reached));
    let start = Instant::now();
    base.raw_set(
        "test_resume",
        lua.create_function(move |_, ()| {
            if let Some(ready) = reached.take() {
                let _ = ready.send(());
            }
            // Keep executing Lua so the ordinary instruction observer is
            // responsible for both entering BUSY and acting on SCRIPT KILL.
            assert!(
                start.elapsed() < WATCHDOG,
                "controller did not release EVAL"
            );
            Ok(!matches!(resume.try_recv(), Err(TryRecvError::Empty)))
        })?,
    )
}

fn run_busy(
    service: &EmbeddedCommands<'_>,
    control: &mut EmbeddedConnection<'_, '_>,
    source: &[u8],
    keys: &[&[u8]],
    action: &[&[u8]],
) -> Vec<u8> {
    std::thread::scope(|threads| {
        let (reached, ready) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let script = threads.spawn(move || {
            NEXT_EVAL.set(Some(Gate { reached, resume }));
            let mut command = vec![b"EVAL".as_slice(), source];
            command.extend_from_slice(keys);
            service
                .connect(RespVersion::Resp2)
                .command(&command)
                .unwrap()
        });
        ready
            .recv_timeout(WATCHDOG)
            .expect("script missed checkpoint");
        let reply = control.command(&[b"PING"]).unwrap();
        assert!(
            reply.starts_with(b"-BUSY "),
            "script never entered BUSY: {reply:?}"
        );
        assert_eq!(control.command(action).unwrap(), b"+OK\r\n");
        if action[0] == b"WATCH" {
            release.send(()).unwrap();
        }
        // SCRIPT KILL must interrupt the loop without an ordinary release.
        script.join().unwrap()
    })
}

#[test]
fn busy_scripts_let_watch_observe_only_later_mutations_and_remain_killable() {
    let store = ByteStore::new(4);
    let service = EmbeddedCommands::memory(&store);
    let mut control = service.connect(RespVersion::Resp2);
    assert_eq!(
        control
            .command(&[b"CONFIG", b"SET", b"lua-time-limit", b"10"])
            .unwrap(),
        b"+OK\r\n"
    );
    for (before, after, dirty) in [
        ("redis.call('SET',KEYS[1],'same');", "", false),
        ("", "redis.call('SET',KEYS[1],'same');", true),
    ] {
        assert_eq!(
            control.command(&[b"SET", b"key", b"same"]).unwrap(),
            b"+OK\r\n"
        );
        let source = format!("{before}repeat until test_resume();{after}return 42");
        assert_eq!(
            run_busy(
                &service,
                &mut control,
                source.as_bytes(),
                &[b"1", b"key"],
                &[b"WATCH", b"key"]
            ),
            b":42\r\n"
        );
        assert_eq!(control.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        assert_eq!(control.command(&[b"PING"]).unwrap(), b"+QUEUED\r\n");
        assert_eq!(
            control.command(&[b"EXEC"]).unwrap(),
            if dirty {
                b"*-1\r\n".as_slice()
            } else {
                b"*1\r\n+PONG\r\n".as_slice()
            }
        );
    }
    assert!(
        run_busy(
            &service,
            &mut control,
            b"repeat until test_resume();return 7",
            &[b"0"],
            &[b"SCRIPT", b"KILL"]
        )
        .starts_with(b"-ERR Script killed by user with SCRIPT KILL")
    );
    assert_eq!(control.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
}
