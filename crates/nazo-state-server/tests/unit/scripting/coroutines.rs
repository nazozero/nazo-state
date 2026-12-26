use super::super::{
    interrupt::{Kind, Registry},
    vm::bootstrap_interrupt,
};
use std::cell::Cell;

#[test]
fn child_hook_aborts_after_host_cancellation_before_guest_continues() {
    let (lua, sandbox, slot) = bootstrap_interrupt().unwrap();
    super::install(&lua).unwrap();
    let registry = Registry::default();
    let active = registry.begin(Kind::Eval).unwrap();
    slot.replace(Some(active.token().clone()));
    let marked = Cell::new(false);
    let result = lua.scope(|scope| {
        let cancel = scope.create_function(&lua, |_, ()| {
            let mut reply = Vec::new();
            registry.kill(Kind::Eval, &mut reply);
            assert_eq!(reply, b"+OK\r\n");
            Ok(())
        })?;
        let mark = scope.create_function(&lua, |_, ()| {
            marked.set(true);
            Ok(())
        })?;
        let globals = lua.globals();
        globals.raw_set("cancel", cancel)?;
        globals.raw_set("mark", mark)?;
        lua.load(b"local co=coroutine.create(function() cancel(); local n=0; while n<10000 do n=n+1 end; mark() end); coroutine.resume(co); return 1").eval::<i64>()
    });
    assert!(result.is_err());
    assert!(
        !marked.get(),
        "the child must observe cancellation before executing later host work"
    );
    assert!(sandbox.tripped().is_some());
    assert!(active.finished_cancelled());
}
