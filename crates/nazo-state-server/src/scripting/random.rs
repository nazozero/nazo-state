//! Lua 5.5's xoshiro256** math PRNG. Keep the state in the guest VM, not on
//! the worker thread: omniLua 0.7.6's native math library currently shares
//! its generator between all Lua states on the same thread.
use super::vm::invalid;
use omnilua::{Function, Lua, Table, Value, Variadic};
use std::{cell::RefCell, rc::Rc};

struct Sequence([u64; 4]);

impl Sequence {
    fn seeded(a: u64, b: u64) -> Self {
        let mut result = Self([a, 0xff, b, 0]);
        for _ in 0..16 {
            result.draw();
        }
        result
    }
    fn draw(&mut self) -> u64 {
        let [a, b, c, d] = self.0;
        let result = b.wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let c = c ^ a;
        let d = d ^ b;
        self.0 = [a ^ d, b ^ c, c ^ (b << 17), d.rotate_left(45)];
        result
    }
    fn project(&mut self, mut drawn: u64, range: u64) -> omnilua::Result<u64> {
        let mask = u64::MAX.checked_shr(range.leading_zeros()).unwrap_or(0);
        for _ in 0..128 {
            let value = drawn & mask;
            if value <= range {
                return Ok(value);
            }
            drawn = self.draw();
        }
        Err(invalid("random work budget exceeded"))
    }
}

fn entropy() -> omnilua::Result<(u64, u64)> {
    let seed = || getrandom::u64().map_err(|_| invalid("random seed entropy unavailable"));
    Ok((seed()?, seed()?))
}

pub(super) fn install(lua: &Lua) -> omnilua::Result<()> {
    // Seed lazily only when this VM actually asks for random numbers. Lua's
    // PRNG is noncryptographic and the explicit two-word seed is reproducible.
    let state = Rc::new(RefCell::new(None::<Sequence>));
    let random_state = state.clone();
    let random = lua.create_function(move |_, args: Variadic<Value>| {
        let mut state = random_state.borrow_mut();
        if state.is_none() {
            let (a, b) = entropy()?;
            *state = Some(Sequence::seeded(a, b));
        }
        let sequence = state.as_mut().expect("initialized PRNG");
        let drawn = sequence.draw();
        let int = |arg: &Value| match arg {
            Value::Integer(v) => Ok(*v),
            _ => Err(invalid("integer expected")),
        };
        let (low, high) = match args.as_slice() {
            [] => {
                return Ok(Value::Number(
                    (drawn >> 11) as f64 * (1.0 / (1u64 << 53) as f64),
                ));
            }
            [upper] => {
                let upper = int(upper)?;
                if upper == 0 {
                    return Ok(Value::Integer(drawn as i64));
                }
                (1, upper)
            }
            [lower, upper] => (int(lower)?, int(upper)?),
            _ => return Err(invalid("wrong number of arguments")),
        };
        if low > high {
            return Err(invalid("interval is empty"));
        }
        let range = (high as u64).wrapping_sub(low as u64);
        Ok(Value::Integer(
            sequence.project(drawn, range)?.wrapping_add(low as u64) as i64,
        ))
    })?;
    let seed = lua.create_function(move |_, args: Variadic<Value>| {
        let (a, b) = match args.as_slice() {
            [] => entropy()?,
            [Value::Integer(a), Value::Integer(b), ..] => (*a as u64, *b as u64),
            _ => return Err(invalid("integer seed expected")),
        };
        *state.borrow_mut() = Some(Sequence::seeded(a, b));
        Ok((a as i64, b as i64))
    })?;
    static FACTORY: super::vm::StaticChunk = super::vm::StaticChunk::new(
        br#"
        local tonumber, kind, select, integer = tonumber, type, select, math.tointeger
        local function as_integer(v)
            if kind(v)=='string' then
                if #v>128 then return nil end
                v=tonumber(v)
            end
            return integer(v)
        end
        return function(random, seed)
            return function(...)
                local n=select('#', ...)
                if n==0 then return random() end
                if n==1 then return random(as_integer((...))) end
                if n==2 then local a,b=...; return random(as_integer(a),as_integer(b)) end
                return random(0,0,0)
            end, function(...)
                if select('#', ...)==0 then return seed() end
                local a,b=...
                return seed(as_integer(a),b==nil and 0 or as_integer(b))
            end
        end
    "#,
    );
    let wrap = FACTORY.factory(lua)?;
    let (random, seed): (Function, Function) = wrap.call((random, seed))?;
    let math: Table = lua.globals().raw_get("math")?;
    math.raw_set("random", random)?;
    math.raw_set("randomseed", seed)
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/random.rs"]
mod tests;
