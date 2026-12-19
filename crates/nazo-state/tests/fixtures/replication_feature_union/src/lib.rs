use nazo_state::{ByteStore, native::NativeBackend};

/// A compile-time witness for the core capability. With this fixture's default
/// feature disabled, this exact method call must fail with E0599.
pub fn enable_native_replica_policy(store: &ByteStore) {
    store.native_set_replica_mode(true);
}

#[cfg(test)]
#[path = "../tests/unit/lib.rs"]
mod tests;
