use nazo_state::{Change, DuplicateKey, Store};
use std::cell::Cell;

fn main() {
    let store = Store::<&str, u64>::new();
    store.insert("existing", 7);
    for key in ["existing", "absent"] {
        let invoked = Cell::new(false);
        let result = store.transaction([key, key], |_| {
            invoked.set(true);
            ([Change::set(1), Change::set(2)], ())
        });
        assert!(matches!(result, Err(DuplicateKey)));
        assert!(!invoked.get());
        assert_eq!(store.read(&"existing", |v| v.copied()), Some(7));
        assert_eq!(store.read(&"absent", |v| v.copied()), None);
        println!("key={key} result=DuplicateKey callback=false existing=7 absent=None");
    }
}
