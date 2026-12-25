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
    assert!(().limits().is_none());
}

#[test]
fn unrestricted_command_has_no_resource_policy_pointer() {
    use crate::commands::{CommandBudget, ExecutionBudget, NativeExecution, ServiceBudget};
    use std::mem::size_of;
    assert_eq!(size_of::<ServiceBudget>(), 0);
    assert_eq!(
        size_of::<NativeExecution<'static, ExecutionBudget>>()
            - size_of::<NativeExecution<'static, ServiceBudget>>(),
        size_of::<ExecutionBudget>()
    );
    assert!(ServiceBudget.collection_work().is_none());
    assert!(ServiceBudget.reply_limits().is_none());
}
