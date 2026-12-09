//! Redis's portable 48-bit sequence is shared by all Lua invocations in one
//! service, including different function libraries and script-cache flushes.
use omnilua::{Function, Lua, Result, Table, Value, Variadic};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

pub(crate) struct Random(AtomicU64);

impl Default for Random {
    fn default() -> Self {
        Self(AtomicU64::new(0x1234_abcd_330e))
    }
}

impl Random {
    fn next(&self) -> f64 {
        let advance = |old: u64| old.wrapping_mul(0x5deece66d).wrapping_add(11) & 0xffffffffffff;
        let old = self
            .0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
                Some(advance(old))
            })
            .unwrap();
        ((advance(old) >> 17) % 0x7fffffff) as f64 / 2147483647.0
    }

    pub(super) fn install(self: &Arc<Self>, lua: &Lua, math: &Table) -> Result<()> {
        let random = self.clone();
        math.raw_set(
            "randomseed",
            lua.create_function(move |lua, _: Variadic<Value>| {
                let seed = integer_argument(lua, 1)?;
                random
                    .0
                    .store((u64::from(seed as u32) << 16) | 0x330e, Ordering::Relaxed);
                Ok(())
            })?,
        )?;
        let random = self.clone();
        math.raw_set(
            "random",
            lua.create_function(move |lua, args: Variadic<Value>| {
                // The draw precedes arity, type and interval validation in Redis.
                let value = random.next();
                match args.len() {
                    0 => Ok(value),
                    1 => {
                        let upper = integer_argument(lua, 1)?;
                        if upper < 1 {
                            return Err(lua.argument_error(1, b"interval is empty"));
                        }
                        Ok((value * f64::from(upper)).floor() + 1.0)
                    }
                    2 => {
                        let lower = integer_argument(lua, 1)?;
                        let upper = integer_argument(lua, 2)?;
                        if lower > upper {
                            return Err(lua.argument_error(2, b"interval is empty"));
                        }
                        let width = upper.wrapping_sub(lower).wrapping_add(1);
                        Ok((value * f64::from(width)).floor() + f64::from(lower))
                    }
                    _ => lua
                        .globals()
                        .raw_get::<_, Function>("error")?
                        .call(("wrong number of arguments", 2)),
                }
            })?,
        )
    }
}

fn integer_argument(lua: &Lua, index: i32) -> Result<i32> {
    let value = lua.number_argument(index)?;
    // Lua 5.1 first converts to its signed 64-bit integer, then the Redis
    // math binding narrows to int32. Keep the reference's finite truncation,
    // wrapping low word, and non-finite/out-of-range conversion sentinel.
    let integer = if value.is_finite() && value >= i64::MIN as f64 && value < -(i64::MIN as f64) {
        value as i64
    } else {
        i64::MIN
    };
    Ok(integer as i32)
}
