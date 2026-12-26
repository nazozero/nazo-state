use super::{ScopeAccess, ScopePolicy, Staged};

#[test]
fn unrestricted_transaction_has_no_scope_pointer() {
    use std::mem::size_of;
    type Plain = Staged<'static, ()>;
    type Limited = Staged<'static, (), &'static ScopePolicy<'static>>;
    assert_eq!(size_of::<()>(), 0);
    assert_eq!(
        size_of::<Limited>() - size_of::<Plain>(),
        size_of::<&ScopePolicy<'static>>()
    );
    assert!(().key_policy().is_none());
}
