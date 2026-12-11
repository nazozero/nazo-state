use super::*;

#[cfg(test)]
thread_local! {
    pub(super) static EXPORT_PANIC: Cell<bool> = const { Cell::new(false) };
}

impl Function {
    /// Export a Lua 5.1 prototype with full debug information within `maximum`
    /// bytes. The returned reservation charges the Vec's actual capacity to
    /// this function's heap; keep it alive while native code owns that buffer.
    /// Neither the Vec nor its serialized contents retains a Lua/GC handle.
    ///
    /// A size or available-budget rejection returns `None` without raising or
    /// clearing MemoryLimit. Allocation failure also declines the optional
    /// export. Other Lua versions and native functions are explicit errors.
    /// This narrow entry point does not extend the budget proof to the 5.5
    /// dumper's saved-string map. Encoded bytes are local to this interpreter
    /// build and must not be treated as a portable persistence format.
    pub fn try_dump_lua51(&self, maximum: usize) -> Result<Option<(Vec<u8>, MemoryReservation)>> {
        let lua = &self.root.lua;
        lua.allocation_boundary(|| {
            lua.with_saved_stack(|state| {
                if state.global().lua_version != LuaVersion::V51 {
                    return Err(LuaError::runtime(format_args!(
                        "bounded prototype export requires Lua 5.1"
                    ))
                    .into());
                }
                let raw = self.root.raw_for_lua(lua, state)?;
                let RawLuaValue::Function(RawLuaClosure::Lua(function)) = raw else {
                    return Err(LuaError::runtime(format_args!(
                        "cannot dump a function that is not a Lua function"
                    ))
                    .into());
                };
                // The owning Function remains rooted. Inspect its prototype
                // directly instead of pushing another value onto the VM stack.
                let proto = &function.proto;
                let mut length = 0usize;
                let mut oversized = false;
                let counted = lua_vm::dump::dump(
                    state,
                    proto,
                    &mut |chunk| {
                        if let Some(next) = length
                            .checked_add(chunk.len())
                            .filter(|&next| next <= maximum)
                        {
                            length = next;
                            Ok(())
                        } else {
                            oversized = true;
                            Err(LuaError::Memory)
                        }
                    },
                    false,
                );
                if oversized {
                    return Ok(None);
                }
                counted.map_err(|error| lua.capture_error_in_state(state, error))?;

                let heap = state.global().heap.clone();
                if heap.memory_tripped() || !heap.can_reserve_memory(length) {
                    return Ok(None);
                }
                let reservation = MemoryReservation::for_heap(&heap, length);
                let mut bytes = Vec::new();
                if bytes.try_reserve_exact(length).is_err() {
                    return Ok(None);
                }
                let capacity = bytes.capacity();
                if capacity > maximum || !heap.can_reserve_memory(capacity - length) {
                    return Ok(None);
                }
                reservation.resize(capacity);
                let written = lua_vm::dump::dump(
                    state,
                    proto,
                    &mut |chunk| {
                        // The same immutable prototype is traversed while this
                        // state is exclusively borrowed. Never let this pass
                        // grow the precharged allocation, even on a mismatch.
                        if chunk.len() > length.saturating_sub(bytes.len()) {
                            return Err(LuaError::runtime(format_args!(
                                "prototype changed during bounded export"
                            )));
                        }
                        bytes.extend_from_slice(chunk);
                        Ok(())
                    },
                    false,
                );
                written.map_err(|error| lua.capture_error_in_state(state, error))?;
                if bytes.len() != length {
                    return Err(LuaError::runtime(format_args!(
                        "prototype changed during bounded export"
                    ))
                    .into());
                }
                #[cfg(test)]
                EXPORT_PANIC.with(|flag| {
                    if flag.replace(false) {
                        std::panic::panic_any(41u8);
                    }
                });
                Ok(Some((bytes, reservation)))
            })
        })
    }
}
