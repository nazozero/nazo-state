use nazo_state::{Change, Store};

fn main() {
    let store = Store::<u64, String>::new();
    let _escaped: &String = store
        .transaction([1u64], |entries| {
            ([Change::Keep], entries[0].as_ref().unwrap().value)
        })
        .unwrap();
}
