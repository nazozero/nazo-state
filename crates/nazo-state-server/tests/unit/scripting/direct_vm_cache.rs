use super::{DIRECT_VM, Lua, LuaVersion, RespVersion, Script, configure};
use omnilua::Value;
use std::sync::Arc;

#[test]
fn direct_vm_reuses_only_complete_proof_and_scrubs_invocation_arguments() {
    // Worker termination must also be safe: non-Send VMs are owned and
    // destroyed on the same OS thread.
    std::thread::spawn(|| {
        let owner = Arc::new(());
        let source = b"return redis.call('GET',KEYS[1])";
        let first = Script::compile_for(source, &[b"first"], &[], true, Some(&owner)).unwrap();
        let identity = first.lua.globals().to_pointer().unwrap();
        let run = |script: &Script, expected: &[u8]| {
            script
                .run(
                    super::super::cjson::Config::default(),
                    |lua, args, _| {
                        assert_eq!(args, &[b"GET".to_vec(), expected.to_vec()]);
                        Ok(Value::String(lua.create_string(expected)?))
                    },
                    |value, _| {
                        let Value::String(value) = value else {
                            panic!("expected string")
                        };
                        assert_eq!(value.as_bytes()?, expected);
                        Ok(())
                    },
                )
                .unwrap();
            script.mark_reusable();
        };
        run(&first, b"first");
        first.recycle();
        DIRECT_VM.with(|entry| {
            let guard = entry.borrow();
            let cached = guard.as_ref().expect("warm direct VM cached");
            for name in ["KEYS", "ARGV", "redis"] {
                assert!(matches!(
                    cached.lua.globals().raw_get::<_, Value>(name).unwrap(),
                    Value::Nil
                ));
            }
        });
        let second = Script::compile_for(source, &[b"second"], &[], true, Some(&owner)).unwrap();
        assert_eq!(second.lua.globals().to_pointer().unwrap(), identity);
        run(&second, b"second");
        second.recycle();

        let changed = Script::compile_for(
            b"return redis.call('GET', ARGV[1]);",
            &[],
            &[b"third"],
            true,
            Some(&owner),
        )
        .unwrap();
        assert_eq!(changed.lua.globals().to_pointer().unwrap(), identity);
        run(&changed, b"third");
        changed.recycle();

        let other = Arc::new(());
        let isolated = Script::compile_for(source, &[b"third"], &[], true, Some(&other)).unwrap();
        assert!(
            isolated
                .owner
                .as_ref()
                .unwrap()
                .ptr_eq(&Arc::downgrade(&other))
        );
        run(&isolated, b"third");
        isolated.recycle();
    })
    .join()
    .unwrap();
}

pub(in crate::scripting) fn bootstrap() -> omnilua::Result<(Lua, omnilua::Sandbox)> {
    configure(Lua::try_new_versioned(LuaVersion::V55)?)
}

impl Script {
    pub(in crate::scripting) fn run<T>(
        &self,
        config: crate::scripting::cjson::Config,
        call: impl FnMut(&Lua, &[Vec<u8>], RespVersion) -> omnilua::Result<Value>,
        finish: impl FnOnce(Value, RespVersion) -> omnilua::Result<T>,
    ) -> omnilua::Result<T> {
        let registry = crate::scripting::interrupt::Registry::default();
        let active = registry
            .begin(crate::scripting::interrupt::Kind::Eval)
            .unwrap();
        self.run_controlled(active.token(), config, call, finish)
    }
}
