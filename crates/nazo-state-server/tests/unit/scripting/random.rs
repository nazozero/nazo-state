use crate::scripting::vm::tests::bootstrap;

#[test]
fn lua_55_random_seeds_are_isolated_between_vms_on_the_same_thread() {
    let (a, _) = bootstrap().unwrap();
    let (b, _) = bootstrap().unwrap();
    assert_eq!(
        a.load("math.randomseed(1,2); return math.random(0)")
            .eval::<i64>()
            .unwrap(),
        8291693048688576641
    );
    b.load("math.randomseed(7,8); return math.random(0)")
        .eval::<i64>()
        .unwrap();
    let second = a.load("return math.random(0)").eval::<i64>().unwrap();
    assert_eq!(second, 4164699302279098248);
    assert_eq!(
        b.load("math.randomseed(1,2); math.random(0); return math.random(0)")
            .eval::<i64>()
            .unwrap(),
        second
    );
}
