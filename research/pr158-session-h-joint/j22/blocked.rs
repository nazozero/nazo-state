//! An actual one-shard store. Holding a borrow stalls SET before publication.
use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, EmbeddedConnection, resp_codec::RespVersion};
use std::{sync::Barrier, thread, time::Duration};

fn events(c: &mut EmbeddedConnection<'_, '_>) -> u64 {
    let info = c.command(&[b"INFO", b"STATS"]).unwrap();
    std::str::from_utf8(&info).unwrap().lines()
        .find_map(|s| s.strip_prefix("slow_command_off_cpu_events:"))
        .unwrap().parse().unwrap()
}
fn number(s: &str) -> u64 {s.strip_prefix(':').unwrap().parse().unwrap()}
fn main() {
    let arm = std::env::args().nth(1).unwrap();
    let db = ByteStore::new(1);
    db.set(b"slot", b"unchanged");
    let service = EmbeddedCommands::memory(&db);
    let mut c = service.connect(RespVersion::Resp2);
    let mut ctl = service.connect(RespVersion::Resp2);
    assert_eq!(c.command(&[b"PING"]).unwrap(),b"+PONG\r\n");
    for (i, flag) in ["yes", "no", "yes"].into_iter().enumerate() {
        let value=format!("revision-{i}");
        assert_eq!(ctl.command(&[b"CONFIG", b"SET", b"off-cpu-tracking", flag.as_bytes()]).unwrap(), b"+OK\r\n");
        assert_eq!(ctl.command(&[b"CONFIG",b"SET",b"slowlog-log-slower-than",b"10000"]).unwrap(), b"+OK\r\n");
        assert_eq!(ctl.command(&[b"SLOWLOG", b"RESET"]).unwrap(), b"+OK\r\n");
        let before=events(&mut ctl);
        let b=Barrier::new(2);
        thread::scope(|s| {
            let write = s.spawn(|| {
                b.wait();
                assert_eq!(c.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
                assert_eq!(c.command(&[b"SET",b"slot",value.as_bytes()]).unwrap(),b"+OK\r\n");
            });
            db.read(b"slot", |old| {
                assert!(old.is_some());
                b.wait();
                thread::sleep(Duration::from_millis(35));
                assert_ne!(old.unwrap(),value.as_bytes());
            });
            write.join().unwrap();
        });
        db.read(b"slot", |v| assert_eq!(v,Some(value.as_bytes())));
        let log=c.command(&[b"SLOWLOG",b"GET",b"1"]).unwrap();
        let txt=std::str::from_utf8(&log).unwrap();
        assert!(txt.starts_with("*1\r\n*8\r\n") && txt.contains("\r\nSET\r\n") && txt.contains(&format!("\r\n{value}\r\n")), "{txt:?}");
        let fields=txt.lines().collect::<Vec<_>>();
        let wall=number(fields[4]);
        let cpu=number(fields.last().unwrap());
        let n=events(&mut ctl)-before;
        println!(r#"{{"arm":"{arm}","row":{i},"tracking":"{flag}","duration_us":{wall},"cpu_us":{cpu},"off_cpu_events":{n},"connection_bytes":{}}}"#,std::mem::size_of_val(&c));
        assert!(wall>=10_000 && cpu<=wall);
        if flag=="no" {assert_eq!((cpu,n),(0,0));}
        else {assert!(wall-cpu>=10_000);assert_eq!(n,1);}
    }
}
