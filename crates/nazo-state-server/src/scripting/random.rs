//! Redis's deterministic Lua math.random sequence, not an entropy source.
use super::vm::{HookSlot, invalid};
use omnilua::{Function, Lua, Table, Value, Variadic};
use std::{
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};

// POSIX lrand48 parameters; Redis Lua takes the high 31 bits of this state.
const INITIAL: u64 = 0x1234_abcd_330e;
const MASK: u64 = (1_u64 << 48) - 1;
const MAX: u64 = (1_u64 << 31) - 1;

pub(super) struct Sequence(AtomicU64);

impl Default for Sequence {
    fn default() -> Self {
        Self(AtomicU64::new(INITIAL))
    }
}

impl Sequence {
    fn seed(&self, seed: i32) {
        self.0
            .store((u64::from(seed as u32) << 16) | 0x330e, Relaxed);
    }

    fn next_unit(&self) -> f64 {
        let advance = |v: u64| v.wrapping_mul(0x5_deec_e66d).wrapping_add(11) & MASK;
        let prev = self
            .0
            .try_update(Relaxed, Relaxed, |v| Some(advance(v)))
            .expect("advancing the deterministic stream never rejects");
        ((advance(prev) >> 17) % MAX) as f64 / MAX as f64
    }
}

pub(super) fn install(lua: &Lua, interrupt: HookSlot) -> omnilua::Result<()> {
    let fallback = Rc::new(Sequence::default());
    let random_slot = interrupt.clone();
    let random_fallback = fallback.clone();
    let math: Table = lua.globals().raw_get("math")?;
    let raw = lua.create_function(move |_, args: Variadic<Value>| {
        let turn = random_slot.borrow();
        let sequence = turn
            .as_ref()
            .map_or(random_fallback.as_ref(), |v| v.random.as_ref());
        // Redis advances the stream even when a supplied interval is invalid.
        let r = sequence.next_unit();
        let integer = |arg: &Value| {
            match arg {
                Value::Integer(v) => i32::try_from(*v).ok(),
                Value::Number(v) if (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(v) => {
                    Some(*v as i32)
                }
                _ => None,
            }
            .ok_or_else(|| invalid("number expected"))
        };
        let (lower, upper) = match args.as_slice() {
            [] => return Ok(Value::Number(r)),
            [end] => (1, integer(end)?),
            [start, end] => (integer(start)?, integer(end)?),
            _ => return Err(invalid("wrong number of arguments")),
        };
        if lower > upper {
            return Err(invalid("interval is empty"));
        }
        let n = (r * (i64::from(upper) - i64::from(lower) + 1) as f64).floor();
        Ok(Value::Integer(n as i64 + i64::from(lower)))
    })?;
    let raw_seed = lua.create_function(move |_, seed: i32| {
        let turn = interrupt.borrow();
        turn.as_ref()
            .map_or(fallback.as_ref(), |v| v.random.as_ref())
            .seed(seed);
        Ok(())
    })?;
    static FACTORY: super::vm::StaticChunk = super::vm::StaticChunk::new(br#"
        local tonumber, type, select, error, floor, ceil = tonumber, type, select, error, math.floor, math.ceil
        local function integer(v)
            if type(v)=='string' and #v>128 then return nil end
            local n=tonumber(v)
            if not n or n< -2147483648 or n>2147483647 then return nil end
            return n<0 and ceil(n) or floor(n)
        end
        return function(random, seed)
            return function(...)
                local n=select('#', ...)
                if n==0 then return random() end
                if n==1 then return random(integer((...))) end
                if n==2 then local a,b=...; return random(integer(a),integer(b)) end
                return random(0,0,0)
            end, function(n)
                n=integer(n)
                if not n then error('number expected') end
                return seed(n)
            end
        end
    "#);
    let wrap = FACTORY.factory(lua)?;
    let (random, seed): (Function, Function) = wrap.call((raw, raw_seed))?;
    math.raw_set("random", random)?;
    math.raw_set("randomseed", seed)
}
