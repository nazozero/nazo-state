use super::{MAX_BYTES, install};
use crate::scripting::vm::bootstrap;

#[test]
fn json_budget_is_cumulative_but_resets_for_next_invocation() {
    let (lua, _) = bootstrap().unwrap();
    let budget = install(&lua).unwrap();
    let mut input = vec![b'a'; MAX_BYTES / 3];
    input[0] = b'"';
    *input.last_mut().unwrap() = b'"';
    lua.globals()
        .raw_set("input", lua.create_string(&input).unwrap())
        .unwrap();
    let script = lua
        .load(b"return #cjson.decode(input)")
        .into_function()
        .unwrap();
    for _ in 0..3 {
        assert_eq!(script.call::<_, usize>(()).unwrap(), input.len() - 2);
    }
    assert!(script.call::<_, usize>(()).is_err());
    budget.reset();
    assert_eq!(script.call::<_, usize>(()).unwrap(), input.len() - 2);
}

#[test]
fn json_bounds_table_depth_and_node_count() {
    let (lua, _) = bootstrap().unwrap();
    install(&lua).unwrap();
    lua.load(
        br#"
            local nested = {}
            for _ = 1, 34 do nested = {nested} end
            assert(not pcall(cjson.encode,nested))
            local wire = '0'
            for _ = 1, 34 do wire = '['..wire..']' end
            assert(not pcall(cjson.decode,wire))
            local broad = {}
            for i=1,8193 do broad[i] = i end
            assert(not pcall(cjson.encode,broad))
            assert(cjson.encode({a=cjson.null}) == '{"a":null}')
        "#,
    )
    .exec()
    .unwrap();
}
