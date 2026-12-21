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

#[test]
fn module_instances_share_conversion_and_constructor_budgets() {
    let (lua, _) = bootstrap().unwrap();
    let budget = install(&lua).unwrap();
    let mut input = vec![b'a'; MAX_BYTES / 2 + 1];
    input[0] = b'"';
    *input.last_mut().unwrap() = b'"';
    lua.globals()
        .raw_set("input", lua.create_string(&input).unwrap())
        .unwrap();
    let consume = lua
        .load(b"return #cjson.new().decode(input)")
        .into_function()
        .unwrap();
    assert_eq!(consume.call::<_, usize>(()).unwrap(), input.len() - 2);
    assert!(consume.call::<_, usize>(()).is_err());
    budget.reset();
    lua.load(
        br#"
        local a = cjson.new()
        local b = a.new()
        a.encode = nil
        assert(a ~= b and b ~= cjson and b.null == cjson.null)
        assert(b.encode(b.null) == "null")
        assert(cjson.encode(1/3) == "0.33333333333333")
        for _ = 1, 62 do b.new() end
        assert(not pcall(cjson.new))
    "#,
    )
    .exec()
    .unwrap();
    budget.reset();
    assert_eq!(consume.call::<_, usize>(()).unwrap(), input.len() - 2);
}

#[test]
fn sparse_config_does_not_expand_beyond_the_node_budget() {
    let (lua, _) = bootstrap().unwrap();
    install(&lua).unwrap();
    lua.load(
        br#"
        cjson.encode_sparse_array(false, 0, 0)
        assert(not pcall(cjson.encode, {[1000000] = 'x'}))
        cjson.encode_sparse_array(true, 2, 0)
        assert(cjson.encode({[1000000] = 'x'}) == '{"1000000":"x"}')
    "#,
    )
    .exec()
    .unwrap();
}

#[test]
fn configured_depth_cannot_raise_the_hard_limit() {
    let (lua, _) = bootstrap().unwrap();
    install(&lua).unwrap();
    lua.load(
        br#"
        assert(cjson.encode_max_depth(2000) == 2000)
        assert(cjson.decode_max_depth(2000) == 2000)
        local tree, wire = {}, '[]'
        for _ = 1, 31 do
            tree, wire = {tree}, '[' .. wire .. ']'
        end
        assert(pcall(cjson.encode, tree))
        assert(pcall(cjson.decode, wire))
        assert(not pcall(cjson.encode, {tree}))
        assert(not pcall(cjson.decode, '[' .. wire .. ']'))
    "#,
    )
    .exec()
    .unwrap();
}
