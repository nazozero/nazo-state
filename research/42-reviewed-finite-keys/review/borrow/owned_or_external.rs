use nazo_state::{Change, Store};
use std::rc::Rc;

fn main() {
    let external = String::from("external");
    let store = Store::<u64, Rc<String>>::new();
    store.insert(1, Rc::new(String::from("resident")));
    let (owned, borrowed) = store
        .transaction([1], |v| {
            (
                [Change::Delete],
                (Rc::clone(v[0].as_ref().unwrap().value), external.as_str()),
            )
        })
        .unwrap();
    assert_eq!((owned.as_str(), borrowed), ("resident", "external"));
    assert!(store.read(&1, |v| v.is_none()));
}
