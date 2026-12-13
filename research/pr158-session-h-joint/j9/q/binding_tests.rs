use super::*;
use crate::embedded::{EmbeddedCommands,EmbeddedConnection};


use crate::session::{Delivery,Waiters};
use nazo_state::pubsub::PubSub;

#[test]
fn observations_return_only_the_instance_handle_and_restore_the_parent() {
    let app=Waiters::default();
    let other=Waiters::default();
    let bus=PubSub::default();
    let mut first=Delivery::new(&bus,&app);
    let mut second=Delivery::new(&bus,&other);
    let left=Record::new(1);
    let right=Record::new(2);
    let before=Arc::strong_count(&app.clients.diagnostics);
    for (client,flag) in [(&left,false),(&right,true),(&left,false)] {
        app.clients.diagnostics.cpu_tracking.store(flag,Relaxed);
        let n=Arc::strong_count(client);
        observe(&mut first,client,|delivery|{
            assert!(delivery.diagnostics.is_none());
            assert_eq!(Arc::strong_count(&app.clients.diagnostics),before+1);
            assert_eq!(Arc::strong_count(client),n+1);
            CONTEXT.with_borrow(|c|{
                let c=c.as_ref().unwrap();
                assert!(Arc::ptr_eq(&c.stats,&app.clients.diagnostics));
                assert!(Arc::ptr_eq(&c.record,client));
                if !flag {assert!(c.cpu.get().is_none())}
                else if cpu::sample().is_some() {assert!(c.cpu.get().is_some())}
            });
            ACTIVE.set(Some(Active{
                key:(13,14),transaction:true,rejected:false,database:Some(3),script:false,
                #[cfg(feature="lua")]reply_errors:0,
            }));
            let panic=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
                observe(&mut second,&right,|_|{
                    assert_eq!(ACTIVE.get().map(|v|v.key),None);
                    CONTEXT.with_borrow(|c|assert!(Arc::ptr_eq(&c.as_ref().unwrap().stats,&other.clients.diagnostics)));
                    panic!("child interrupted");
                });
            })).unwrap_err();
            assert_eq!(panic.downcast_ref::<&str>(),Some(&"child interrupted"));
            assert_eq!(ACTIVE.get().map(|v|v.key),Some((13,14)));
            CONTEXT.with_borrow(|c|assert!(Arc::ptr_eq(&c.as_ref().unwrap().stats,&app.clients.diagnostics)));
            assert!(second.diagnostics.is_none());
            observe(&mut second,&right,|_|{
                CONTEXT.with_borrow(|c|assert!(Arc::ptr_eq(&c.as_ref().unwrap().stats,&other.clients.diagnostics)));
            });
            assert!(Arc::ptr_eq(second.diagnostics.as_ref().unwrap(),&other.clients.diagnostics));
        });
        assert!(Arc::ptr_eq(first.diagnostics.as_ref().unwrap(),&app.clients.diagnostics));
        assert_eq!(Arc::strong_count(client),n);
        assert_eq!(Arc::strong_count(&app.clients.diagnostics),before+1);
        assert_eq!(ACTIVE.get().map(|v|v.key),None);
        CONTEXT.with_borrow(|c|assert!(c.is_none()));
    }
    drop(first);
    assert_eq!(Arc::strong_count(&app.clients.diagnostics),before);
}
#[test]
fn two_stores_reuse_connections_across_calling_threads() {
    fn traits<T:Send+Sync>(){}
    traits::<EmbeddedConnection<'static,'static>>();
    let a=nazo_state::ByteStore::new(16);
    let b=nazo_state::ByteStore::new(16);
    let a=EmbeddedCommands::memory(&a);
    let b=EmbeddedCommands::memory(&b);
    let mut c=a.connect(RespVersion::Resp2);
    let mut d=b.connect(RespVersion::Resp2);
    let info=|c:&mut EmbeddedConnection<'_, '_>| String::from_utf8(c.command(&[b"INFO",b"COMMANDSTATS"]).unwrap()).unwrap();
    assert_eq!(c.command(&[b"SET",b"k",b"value"]).unwrap(),b"+OK\r\n");
    for _ in 0..4{
        std::thread::scope(|s|{
            let c=&mut c;
            s.spawn(move||{
                assert_eq!(c.command(&[b"GET",b"k"]).unwrap(),b"$5\r\nvalue\r\n");
                assert_eq!(c.request(b"*2\r\n$3\r\nGET\r\n$1\r\nk\r\n").unwrap(),b"$5\r\nvalue\r\n");
                assert_eq!(c.command(&[b"MULTI"]).unwrap(),b"+OK\r\n");
                assert_eq!(c.command(&[b"GET",b"k"]).unwrap(),b"+QUEUED\r\n");
                assert_eq!(c.command(&[b"EXEC"]).unwrap(),b"*1\r\n$5\r\nvalue\r\n");
            }).join().unwrap();
        });
        assert_eq!(d.command(&[b"GET",b"k"]).unwrap(),b"$-1\r\n");
    }
    let x=info(&mut c);
    let y=info(&mut d);
    assert!(x.contains("cmdstat_get:calls=12,"),"{x}");
    assert!(y.contains("cmdstat_get:calls=4,"),"{y}");
    assert!(!y.contains("cmdstat_set:"));
    assert_eq!(c.command(&[b"CONFIG",b"RESETSTAT"]).unwrap(),b"+OK\r\n");
    assert!(!info(&mut c).contains("cmdstat_get:"));
    assert!(info(&mut d).contains("cmdstat_get:calls=4,"));
}
