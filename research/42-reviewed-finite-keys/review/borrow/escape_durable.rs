use nazo_state::{Change, DurableStore};

fn escape(store: &DurableStore<u64, String>) -> &String {
    store
        .transaction([1], |entries| {
            ([Change::Keep], entries[0].as_ref().unwrap().value)
        })
        .unwrap()
}
fn main() {}
