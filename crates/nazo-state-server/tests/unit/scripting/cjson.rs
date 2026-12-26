use super::{MAX_BYTES, install};
use crate::scripting::vm::tests::bootstrap;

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

#[test]
fn redis_cjson_extended_decode_options_preserve_native_budgets() {
    let (lua, _) = bootstrap().unwrap();
    install(&lua).unwrap();
    lua.load(
        br#"
        assert(cjson.decode_invalid_numbers() == true)
        assert(cjson.encode_keep_buffer() == true)
        assert(cjson.decode_array_with_array_mt() == false)
        local n = cjson.decode('NaN')
        assert(n ~= n)
        assert(cjson.decode('[0x10,+1,01,1.,-Infinity]')[1] == 16)
        assert(cjson.decode('0x1.8p2') == 6)
        assert(cjson.decode('-.1') == -0.1)
        assert(cjson.decode('nan(payload)') ~= cjson.decode('nan(payload)'))
        assert(cjson.decode('1e999') == math.huge)
        assert(cjson.decode_invalid_numbers(false) == false)
        for _, bad in ipairs({'NaN','0x10','+1','01','.1'}) do
            assert(not pcall(cjson.decode,bad))
        end
        assert(cjson.decode('1.') == 1)
        assert(cjson.decode('1e999') == math.huge)
        assert(cjson.decode_array_with_array_mt(true) == true)
        local a = cjson.decode('[]')
        assert(cjson.encode(a) == '[]')
        assert(getmetatable(a).__is_cjson_array)
        assert(getmetatable(a) ~= getmetatable(cjson.decode('[]')))
        a.x=1
        assert(cjson.encode(a) == '[]')
        a[1]=7
        assert(cjson.encode(a) == '[7]')
        assert(cjson.new().encode(a) == '[7]')
        assert(cjson.decode_array_with_array_mt(false) == false)
        assert(cjson.encode(cjson.decode('[]')) == '{}')
        assert(cjson.encode_keep_buffer(false) == false)
        assert(cjson.encode_keep_buffer() == false)
        assert(cjson.new().encode_keep_buffer() == true)
        assert(cjson.new().decode_invalid_numbers() == true)
        assert(cjson.decode('{"string":"NaN +0x10","normal":123}').string == 'NaN +0x10')
    "#,
    )
    .exec()
    .unwrap();
}

#[test]
fn cjson_shared_encode_buffer_and_extended_parse_remain_bounded() {
    let (lua, _) = bootstrap().unwrap();
    let budget = install(&lua).unwrap();
    lua.globals()
        .raw_set("input", lua.create_string(vec![b'x'; 4096]).unwrap())
        .unwrap();
    lua.load(
        br#"
        assert(#cjson.encode(input) == 4098)
        assert(not pcall(cjson.decode,'0x1p999999999999999999999999999999'))
        for _, malformed in ipairs({'[NaN,]','NaN true','{"a":0x10,}', '{"a":NaN "b":1}'}) do
            assert(not pcall(cjson.decode,malformed))
        end
        assert(cjson.decode('{"x":NaN,"literal":"0x10"}').literal=='0x10')
    "#,
    )
    .exec()
    .unwrap_or_else(|error| panic!("{error}"));
    let capacity = budget.limits.borrow().encode_buffer.capacity();
    assert!((4098..=MAX_BYTES).contains(&capacity));
    budget.reset();
    assert_eq!(budget.limits.borrow().encode_buffer.capacity(), capacity);
    lua.load(
        b"assert(cjson.encode_keep_buffer(false)==false); assert(cjson.encode({1,2})=='[1,2]')",
    )
    .exec()
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(budget.limits.borrow().encode_buffer.capacity(), 0);
}
