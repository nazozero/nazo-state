#![cfg(feature = "lua")]
//! Interpreter metering oracles shared by the TCP and embedded Lua adapter.
use omnilua::{HostHooks, LuaError, LuaRuntime, LuaVersion};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

const COUNT: u8 = 1 << 3;
const LINE: u8 = 1 << 2;
const CALL_RETURN: u8 = (1 << 0) | (1 << 1);
const HOOK_COUNT: i32 = 3;
const HOOK_LINE: i32 = 2;
const PROGRAM: &[u8] = b"local function step(n) return n+1 end\nlocal n=0\nfor i=1,6000 do n=step(n) end\nassert(n==6000)";

type Position = (usize, u32);

fn runtime() -> LuaRuntime {
    LuaRuntime::with_hooks_versioned(HostHooks::default(), LuaVersion::V51).unwrap()
}

fn count_positions(interval: i32, mask: u8) -> Vec<Position> {
    let positions = Rc::new(RefCell::new(Vec::new()));
    let captured = positions.clone();
    let mut lua = runtime();
    let state = lua.state_mut();
    state.set_base_hook_count(interval);
    state.reset_hook_count();
    state.set_hook_mask(mask);
    state.set_hook(Some(Box::new(move |state, event| {
        if event.event == HOOK_COUNT {
            let ci = state.current_ci_idx();
            captured
                .borrow_mut()
                .push((ci.as_usize(), state.get_ci(ci).saved_pc()));
        }
    })));
    lua.exec(PROGRAM, b"@count-oracle").unwrap();
    drop(lua);
    Rc::try_unwrap(positions).unwrap().into_inner()
}

#[test]
fn count_hooks_sample_the_same_instruction_positions() {
    // The every-instruction run supplies an independent sequence oracle. It
    // includes function entry/return and a legacy Lua 5.1 numeric for loop.
    let every_instruction = count_positions(1, COUNT);
    assert!(every_instruction.len() > 20_000);
    for interval in [2, 7, 10_000] {
        let expected: Vec<_> = every_instruction
            .iter()
            .skip(interval as usize - 1)
            .step_by(interval as usize)
            .copied()
            .collect();
        assert_eq!(count_positions(interval, COUNT), expected);
        assert_eq!(count_positions(interval, COUNT | CALL_RETURN), expected);
    }
}

#[test]
fn count_hooks_observe_mask_interval_changes_and_suppress_reentry() {
    let every_instruction = count_positions(1, COUNT);
    let positions = Rc::new(RefCell::new(Vec::new()));
    let captured = positions.clone();
    let line_events = Rc::new(RefCell::new(0usize));
    let lines = line_events.clone();
    let mut lua = runtime();
    let state = lua.state_mut();
    state.set_base_hook_count(7);
    state.reset_hook_count();
    state.set_hook_mask(COUNT | CALL_RETURN);
    state.set_hook(Some(Box::new(move |state, event| {
        // A hook can reenter the state. While allowhook is false it must not
        // consume another instruction or overwrite the interrupted location.
        let ci = state.current_ci_idx();
        let saved_pc = state.get_ci(ci).saved_pc();
        let remaining = state.hook_count();
        assert!(!state.allowhook);
        assert!(state.trace_exec(ci, 999).unwrap());
        assert_eq!(state.get_ci(ci).saved_pc(), saved_pc);
        assert_eq!(state.hook_count(), remaining);

        if event.event == HOOK_LINE {
            *lines.borrow_mut() += 1;
        }
        if event.event == HOOK_COUNT {
            let mut positions = captured.borrow_mut();
            positions.push((ci.as_usize(), saved_pc));
            if positions.len() == 1 {
                state.set_base_hook_count(3);
                state.reset_hook_count();
                state.set_hook_mask(COUNT | LINE | CALL_RETURN);
            } else if positions.len() == 4 {
                state.set_hook_mask(0);
            }
        }
    })));
    lua.exec(PROGRAM, b"@count-oracle").unwrap();
    assert_eq!(
        *positions.borrow(),
        [6, 9, 12, 15]
            .map(|index| every_instruction[index])
            .to_vec()
    );
    assert!(*line_events.borrow() > 0);
}

#[test]
fn sandbox_observer_fires_at_each_original_count_boundary() {
    let instructions = count_positions(1, COUNT).len();
    let polls = Arc::new(AtomicUsize::new(0));
    let captured = polls.clone();
    let mut lua = runtime();
    lua.state_mut().global_mut().execution_observer = Some(Arc::new(move || {
        captured.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }));
    lua.state_mut()
        .install_sandbox_limits(10_000, None, Some(64 * 1024 * 1024));
    lua.exec(PROGRAM, b"@count-oracle").unwrap();
    assert_eq!(polls.load(Ordering::Relaxed), instructions / 10_000);

    // A cancellation/error at the firing instruction must still escape the
    // interpreter; the quiet countdown may not postpone it another interval.
    let failed_polls = Arc::new(AtomicUsize::new(0));
    let captured = failed_polls.clone();
    let mut failing = runtime();
    failing.state_mut().global_mut().execution_observer = Some(Arc::new(move || {
        if captured.fetch_add(1, Ordering::Relaxed) == 1 {
            Err(LuaError::Memory)
        } else {
            Ok(())
        }
    }));
    failing
        .state_mut()
        .install_sandbox_limits(10_000, None, Some(64 * 1024 * 1024));
    let error = failing.exec(PROGRAM, b"@count-oracle").unwrap_err();
    // LuaRuntime::exec surfaces the Lua error object at its public boundary;
    // an observer's Memory variant becomes this standard memory-error string.
    assert_eq!(error.message_lossy(), "not enough memory");
    assert_eq!(failed_polls.load(Ordering::Relaxed), 2);
}

#[test]
fn sandbox_countdown_survives_coroutine_yield_and_resume() {
    let polls = Arc::new(AtomicUsize::new(0));
    let captured = polls.clone();
    let mut lua = runtime();
    lua.state_mut().global_mut().execution_observer = Some(Arc::new(move || {
        captured.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }));
    lua.state_mut()
        .install_sandbox_limits(37, None, Some(64 * 1024 * 1024));
    lua.exec(
        b"local co=coroutine.create(function() local n=0;for round=1,3 do for i=1,1000 do n=n+1 end;coroutine.yield(n) end;return n end);for i=1,3 do local ok,n=coroutine.resume(co);assert(ok and n==i*1000) end;local ok,n=coroutine.resume(co);assert(ok and n==3000);assert(coroutine.status(co)=='dead')",
        b"@coroutine-count-oracle",
    )
    .unwrap();
    assert!(polls.load(Ordering::Relaxed) > 100);
}
