use super::*;
use crate::embedded::{EmbeddedCommands,EmbeddedConnection};
use crate::session::Waiters;

#[test]
fn nested_instances_return_handles_on_unwind_and_refresh_samples() {
    let a=Waiters::default();
    let b=Waiters::default();
    let left=Record::new(1);
    let right=Record::new(2);
    let mut outer=Binding::default();
    let mut inner=Binding::default();
    let n=Arc::strong_count(&a.clients.diagnostics);
    let m=Arc::strong_count(&left);
    for flag in [true,false,true]{
        a.clients.diagnostics.cpu_tracking.store(flag,Relaxed);
        {
            let _scope=outer.enter(&a,&left);
            assert_eq!(Arc::strong_count(&a.clients.diagnostics),n+1);
            assert_eq!(Arc::strong_count(&left),m+1);
            CONTEXT.with_borrow(|c|{
                let c=c.as_ref().unwrap();
                assert!(Arc::ptr_eq(&c.stats,&a.clients.diagnostics));
                assert!(Arc::ptr_eq(&c.record,&left));
                if !flag {assert!(c.cpu.get().is_none());}
                else if cpu::sample().is_some(){assert!(c.cpu.get().is_some());}
            });
            ACTIVE.set(Some(Active {
                key:(13,14),transaction:true,rejected:false,database:Some(3),script:false,
                #[cfg(feature="lua")]reply_errors:0,
            }));
            let p=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
                let _child=inner.enter(&b,&right);
                assert!(ACTIVE.get().is_none());
                CONTEXT.with_borrow(|c|{
                    let c=c.as_ref().unwrap();
                    assert!(Arc::ptr_eq(&c.stats,&b.clients.diagnostics));
                    assert!(Arc::ptr_eq(&c.record,&right));
                });
                panic!("child interrupted");
            })).unwrap_err();
            assert_eq!(p.downcast_ref::<&str>(),Some(&"child interrupted"));
            assert_eq!(ACTIVE.get().map(|s|s.key),Some((13,14)));
            CONTEXT.with_borrow(|c|assert!(Arc::ptr_eq(&c.as_ref().unwrap().stats,&a.clients.diagnostics)));
            let _child=inner.enter(&b,&right);
            assert!(ACTIVE.get().is_none());
            CONTEXT.with_borrow(|c|assert!(Arc::ptr_eq(&c.as_ref().unwrap().stats,&b.clients.diagnostics)));
        }
        assert_eq!(Arc::strong_count(&a.clients.diagnostics),n+1);
        assert!(ACTIVE.get().is_none());
        CONTEXT.with_borrow(|c|assert!(c.is_none()));
    }
    drop(outer);
    assert_eq!(Arc::strong_count(&left),m);
    assert_eq!(Arc::strong_count(&a.clients.diagnostics),n);
}
