use nazo_state::{Change, PersistentStore};
use std::io;

/// Exchange a live token for a new receipt. A missing token or live receipt
/// returns false. Build only the receipt bytes here: the callback runs under
/// the transaction guards, and I/O can still fail before the commit returns.
pub fn consume_once<const SYNC: bool>(
    store: &PersistentStore<SYNC>,
    token: &[u8],
    receipt: &[u8],
    make_receipt: impl FnOnce(&[u8]) -> Vec<u8>,
) -> io::Result<bool> {
    if token == receipt {
        // Delegate error ordering, including a poisoned journal, to the store.
        return store.transaction([token, receipt], |_| unreachable!("duplicate keys"));
    }
    // Absence alone settles a failed attempt without contending on the receipt.
    if !store.read(token, |value| value.is_some())? {
        return Ok(false);
    }
    // A different request may have consumed the token, created a receipt,
    // or changed the token's lifetime since our read.
    store.transaction([token, receipt], |entries| match entries {
        [Some(live), None] => (
            [Change::Delete, Change::set(make_receipt(live.value))],
            true,
        ),
        _ => ([Change::Keep, Change::Keep], false),
    })
}
