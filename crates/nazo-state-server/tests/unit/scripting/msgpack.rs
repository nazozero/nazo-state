use super::install;
use crate::scripting::vm::tests::bootstrap;

#[test]
fn budget_caps_native_conversion_and_resets_per_invocation() {
    let (lua, _) = bootstrap().unwrap();
    let budget = install(&lua).unwrap();
    let mut input = vec![0xdb, 0, 2, 0x22, 0xe0];
    input.resize(140_005, b'x');
    lua.globals()
        .raw_set("input", lua.create_string(&input).unwrap())
        .unwrap();
    let script = lua
        .load(b"return #cmsgpack.unpack(input)")
        .into_function()
        .unwrap();
    assert_eq!(script.call::<_, usize>(()).unwrap(), 140_000);
    assert!(script.call::<_, usize>(()).is_err());
    budget.reset();
    assert_eq!(script.call::<_, usize>(()).unwrap(), 140_000);
}

#[test]
fn depth_and_cardinality_are_bounded_before_materializing() {
    let (lua, _) = bootstrap().unwrap();
    install(&lua).unwrap();
    lua.load(
        br#"
            local depth = string.char(0)
            for _=1,34 do depth=string.char(145)..depth end
            assert(not pcall(cmsgpack.unpack,depth))
            local broad={}
            for i=1,8193 do broad[i] = i end
            assert(not pcall(cmsgpack.pack,broad))
            local cycle={}
            cycle[1]=cycle
            assert(#cmsgpack.pack(cycle)==17)
        "#,
    )
    .exec()
    .unwrap();
}
