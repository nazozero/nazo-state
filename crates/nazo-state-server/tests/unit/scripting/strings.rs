use super::install;
use crate::scripting::vm::tests::bootstrap;

#[test]
fn repeat_budget_is_shared_by_call_forms_and_resets() {
    let (lua, _) = bootstrap().unwrap();
    let budget = install(&lua).unwrap();
    let script = lua
        .load(
            br#"
        local s = 'a'
        assert(string.rep('ab',3,':') == 'ab:ab:ab')
        assert(not pcall(string.rep, 'a', 1.5))
        assert(not pcall(string.rep, '', 1000000000, 'x'))
        assert(#string.rep(s, 140000) == 140000)
        assert(not pcall(function() return s:rep(140000) end))
        assert(not pcall(string.rep, s, 300000))
        assert((''):rep(1000000) == '')
    "#,
        )
        .into_function()
        .unwrap();
    script.call::<_, ()>(()).unwrap();
    budget.reset();
    script.call::<_, ()>(()).unwrap();
}
