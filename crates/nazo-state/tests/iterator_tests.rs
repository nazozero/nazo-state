use nazo_state::ByteStore;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};

const KEYS: [&[u8]; 3] = [b"a", b"b", b"c"];

struct Observed<'a> {
    db: &'a ByteStore,
    keys: std::slice::Iter<'static, &'static [u8]>,
    observed: &'a Cell<Option<bool>>,
    fail: bool,
}

impl Iterator for Observed<'_> {
    type Item = (&'static [u8], &'static [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        self.keys.next().map(|&key| (key, b"new".as_slice()))
    }
}

impl Drop for Observed<'_> {
    fn drop(&mut self) {
        let all_old = KEYS
            .iter()
            .all(|key| self.db.get_owned(key).as_deref() == Some(b"old"));
        self.observed.set(Some(all_old));
        if self.fail {
            panic!("iterator drop");
        }
    }
}

fn check(length: usize, fail: bool) {
    let db = ByteStore::new(4);
    for key in KEYS {
        db.set(key, b"old");
    }
    let observed = Cell::new(None);
    let run = catch_unwind(AssertUnwindSafe(|| {
        db.replace_many(Observed {
            db: &db,
            keys: KEYS[..length].iter(),
            observed: &observed,
            fail,
        })
        .unwrap();
    }));
    assert_eq!(run.is_err(), fail, "unexpected unwind");
    // A failing destructor must leave every key untouched.
    for (i, key) in KEYS.iter().enumerate() {
        let expected = if !fail && i < length { b"new" } else { b"old" };
        assert_eq!(
            db.get_owned(key).as_deref(),
            Some(expected.as_slice()),
            "key {i}"
        );
    }
    assert_eq!(
        observed.get(),
        Some(true),
        "iterator must retire before publication"
    );
}

#[test]
fn one_input_drops_before_publication() {
    check(1, false);
}
#[test]
fn two_inputs_drop_before_publication() {
    check(2, false);
}
#[test]
fn three_inputs_drop_before_publication() {
    check(3, false);
}
#[test]
fn panic_dropping_one_input_leaves_store_untouched() {
    check(1, true);
}
#[test]
fn panic_dropping_two_inputs_leaves_store_untouched() {
    check(2, true);
}
#[test]
fn panic_dropping_three_inputs_leaves_store_untouched() {
    check(3, true);
}
