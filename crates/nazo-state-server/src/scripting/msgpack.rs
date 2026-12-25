//! Bounded Redis Lua MessagePack conversion, independent of the database codecs.
use super::vm::invalid;
use omnilua::{Lua, Table, Value, Variadic};
use std::{cell::RefCell, rc::Rc};

const BYTES: usize = 256 * 1024;
const NODES: usize = 8192;
const PACK_DEPTH: usize = 16;
const UNPACK_DEPTH: usize = 32;
type Result<T> = omnilua::Result<T>;

pub(super) struct Budget(Rc<RefCell<Limits>>);

struct Limits {
    bytes: usize,
    nodes: usize,
}

impl Budget {
    pub(super) fn reset(&self) {
        *self.0.borrow_mut() = Limits {
            bytes: BYTES,
            nodes: NODES,
        };
    }
}

impl Limits {
    fn spend(&mut self, bytes: usize) -> Result<()> {
        match self.bytes.checked_sub(bytes) {
            Some(left) => {
                self.bytes = left;
                Ok(())
            }
            None => {
                self.bytes = 0;
                Err(invalid("cmsgpack byte budget exceeded"))
            }
        }
    }

    fn node(&mut self) -> Result<()> {
        self.nodes = self
            .nodes
            .checked_sub(1)
            .ok_or_else(|| invalid("cmsgpack node budget exceeded"))?;
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Unpack {
    All,
    One,
    Limit,
}

pub(super) fn install(lua: &Lua) -> Result<Budget> {
    let budget = Budget(Rc::new(RefCell::new(Limits { bytes: 0, nodes: 0 })));
    budget.reset();
    let lib = lua.create_table()?;
    for (key, value) in [
        ("_NAME", "cmsgpack"),
        ("_VERSION", "lua-cmsgpack 0.4.0"),
        ("_COPYRIGHT", "Copyright (C) 2012, Salvatore Sanfilippo"),
        ("_DESCRIPTION", "MessagePack C implementation for Lua"),
    ] {
        lib.raw_set(key, value)?;
    }
    let limits = budget.0.clone();
    lib.raw_set(
        "pack",
        lua.create_function(move |lua, args: Variadic<Value>| {
            if args.is_empty() {
                return Err(invalid("MessagePack pack needs input."));
            }
            let mut out = Encoder {
                bytes: Vec::new(),
                limits: &mut limits.borrow_mut(),
            };
            for value in args.iter() {
                out.write(value, 0)?;
            }
            lua.create_string(&out.bytes)
        })?,
    )?;
    for (name, mode) in [
        ("unpack", Unpack::All),
        ("unpack_one", Unpack::One),
        ("unpack_limit", Unpack::Limit),
    ] {
        let limits = budget.0.clone();
        lib.raw_set(
            name,
            lua.create_function(move |lua, args: Variadic<Value>| {
                unpack(lua, args.as_slice(), mode, &mut limits.borrow_mut())
            })?,
        )?;
    }
    lua.globals().raw_set("cmsgpack", lib)?;
    Ok(budget)
}

struct Encoder<'a> {
    bytes: Vec<u8>,
    limits: &'a mut Limits,
}

impl Encoder<'_> {
    fn append(&mut self, bytes: &[u8]) -> Result<()> {
        self.limits.spend(bytes.len())?;
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn tagged(&mut self, tag: u8, data: &[u8]) -> Result<()> {
        self.append(&[tag])?;
        self.append(data)
    }

    fn integer(&mut self, n: i64) -> Result<()> {
        match n {
            -32..=127 => self.append(&[n as u8]),
            128..=255 => self.tagged(0xcc, &[n as u8]),
            256..=65535 => self.tagged(0xcd, &(n as u16).to_be_bytes()),
            65536..=4_294_967_295 => self.tagged(0xce, &(n as u32).to_be_bytes()),
            4_294_967_296.. => self.tagged(0xcf, &(n as u64).to_be_bytes()),
            -128..=-33 => self.tagged(0xd0, &[n as u8]),
            -32768..=-129 => self.tagged(0xd1, &(n as i16).to_be_bytes()),
            -2147483648..=-32769 => self.tagged(0xd2, &(n as i32).to_be_bytes()),
            ..=-2147483649 => self.tagged(0xd3, &n.to_be_bytes()),
        }
    }

    fn number(&mut self, n: f64) -> Result<()> {
        // Integral floats retain the compact wire encoding; native integers
        // do not pass through a floating-point representation.
        if (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&n)
            && n == n.trunc()
        {
            self.integer(n as i64)
        } else if f64::from(n as f32) == n {
            self.tagged(0xca, &(n as f32).to_be_bytes())
        } else {
            self.tagged(0xcb, &n.to_be_bytes())
        }
    }

    fn write(&mut self, value: &Value, depth: usize) -> Result<()> {
        self.limits.node()?;
        if self.limits.bytes == 0 {
            return Err(invalid("cmsgpack byte budget exhausted"));
        }
        match value {
            Value::Boolean(b) => self.append(&[if *b { 0xc3 } else { 0xc2 }]),
            Value::Integer(n) => self.integer(*n),
            Value::Number(n) => self.number(*n),
            Value::String(s) => {
                let s = s.as_bytes()?;
                match s.len() {
                    n @ 0..=31 => self.append(&[0xa0 | n as u8])?,
                    n @ 32..=255 => self.tagged(0xd9, &[n as u8])?,
                    n @ 256..=65535 => self.tagged(0xda, &(n as u16).to_be_bytes())?,
                    n => self.tagged(0xdb, &(n as u32).to_be_bytes())?,
                }
                self.append(&s)
            }
            Value::Table(t) if depth < PACK_DEPTH => self.table(t, depth),
            _ => self.append(&[0xc0]),
        }
    }

    fn table(&mut self, table: &Table, depth: usize) -> Result<()> {
        let mut count = 0;
        let mut max = Some(0);
        for item in table.raw_pairs_iter()? {
            count += 1;
            if count > self.limits.nodes {
                return Err(invalid("cmsgpack table too large"));
            }
            let (key, _) = item?;
            max = max.zip(index(&key)).map(|(a, b): (usize, usize)| a.max(b));
        }
        let array = max == Some(count);
        if count <= 15 {
            self.append(&[(if array { 0x90 } else { 0x80 }) | count as u8])?;
        } else {
            self.tagged(
                if array { 0xdc } else { 0xde },
                &(count as u16).to_be_bytes(),
            )?;
        }
        if array {
            for i in 1..=count {
                self.write(&table.raw_get::<_, Value>(i)?, depth + 1)?;
            }
        } else {
            for item in table.raw_pairs_iter()? {
                let (key, value) = item?;
                self.write(&key, depth + 1)?;
                self.write(&value, depth + 1)?;
            }
        }
        Ok(())
    }
}

fn index(key: &Value) -> Option<usize> {
    let number = match key {
        Value::Integer(n) => *n as f64,
        Value::Number(n) => *n,
        _ => return None,
    };
    (number >= 1.0 && number <= i32::MAX as f64 && number == number.trunc())
        .then_some(number as usize)
}

fn position(value: Option<&Value>, limits: &mut Limits) -> Result<usize> {
    let n = match value {
        None | Some(Value::Nil) => return Ok(0),
        Some(Value::Integer(n)) => *n as f64,
        Some(Value::Number(n)) => *n,
        Some(Value::String(s)) => {
            let bytes = s.as_bytes()?;
            limits.spend(bytes.len())?;
            std::str::from_utf8(&bytes)
                .ok()
                .and_then(|t| t.trim().parse().ok())
                .ok_or_else(|| invalid("cmsgpack expects a numeric argument"))?
        }
        _ => return Err(invalid("cmsgpack expects a numeric argument")),
    };
    if !n.is_finite() || n.trunc() < 0.0 || n >= usize::MAX as f64 {
        return Err(invalid("cmsgpack offset or limit out of range"));
    }
    Ok(n as usize)
}

fn unpack(lua: &Lua, args: &[Value], mode: Unpack, limits: &mut Limits) -> Result<Variadic<Value>> {
    if limits.bytes == 0 {
        return Err(invalid("cmsgpack byte budget exhausted"));
    }
    let input = match args.first() {
        Some(Value::String(s)) => s.as_bytes()?,
        Some(Value::Integer(n)) => n.to_string().into_bytes(),
        Some(Value::Number(n)) => n.to_string().into_bytes(),
        _ => return Err(invalid("cmsgpack unpack expects a string")),
    };
    limits.spend(input.len())?;
    let (count, offset) = match mode {
        Unpack::All => (0, 0),
        Unpack::One => (1, position(args.get(1), limits)?),
        Unpack::Limit => {
            if !args.get(1).is_some_and(|v| !matches!(v, Value::Nil)) {
                return Err(invalid("cmsgpack unpack_limit expects a limit"));
            }
            (
                position(args.get(1), limits)?,
                position(args.get(2), limits)?,
            )
        }
    };
    let all = count == 0 && offset == 0;
    let remaining = input
        .get(offset..)
        .ok_or_else(|| invalid("cmsgpack offset exceeds input length"))?;
    let mut parser = Decoder { remaining, limits };
    let mut values = Vec::new();
    while !parser.remaining.is_empty() && (all || values.len() < count) {
        values.push(parser.read(lua, 0)?);
    }
    if !all {
        let next = if parser.remaining.is_empty() {
            -1
        } else {
            (input.len() - parser.remaining.len()) as i64
        };
        values.insert(0, Value::Integer(next));
    }
    Ok(values.into())
}

struct Decoder<'a> {
    remaining: &'a [u8],
    limits: &'a mut Limits,
}

impl<'a> Decoder<'a> {
    fn take(&mut self, size: usize) -> Result<&'a [u8]> {
        let (head, tail) = self
            .remaining
            .split_at_checked(size)
            .ok_or_else(|| invalid("Missing bytes in input."))?;
        self.remaining = tail;
        Ok(head)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("length checked"))
    }

    fn read(&mut self, lua: &Lua, depth: usize) -> Result<Value> {
        if depth > UNPACK_DEPTH {
            return Err(invalid("cmsgpack nesting too deep"));
        }
        self.limits.node()?;
        let [tag] = self.fixed()?;
        Ok(match tag {
            0x00..=0x7f => Value::Integer(i64::from(tag)),
            0xe0..=0xff => Value::Integer(i64::from(tag as i8)),
            0xc0 => Value::Nil,
            0xc2 | 0xc3 => Value::Boolean(tag == 0xc3),
            0xca => Value::Number(f64::from(f32::from_be_bytes(self.fixed()?))),
            0xcb => Value::Number(f64::from_be_bytes(self.fixed()?)),
            0xcc => Value::Integer(i64::from(u8::from_be_bytes(self.fixed()?))),
            0xcd => Value::Integer(i64::from(u16::from_be_bytes(self.fixed()?))),
            0xce => Value::Integer(i64::from(u32::from_be_bytes(self.fixed()?))),
            0xcf => Value::Integer(
                i64::try_from(u64::from_be_bytes(self.fixed()?))
                    .map_err(|_| invalid("cmsgpack unsigned integer exceeds Lua integer range"))?,
            ),
            0xd0 => Value::Integer(i64::from(i8::from_be_bytes(self.fixed()?))),
            0xd1 => Value::Integer(i64::from(i16::from_be_bytes(self.fixed()?))),
            0xd2 => Value::Integer(i64::from(i32::from_be_bytes(self.fixed()?))),
            0xd3 => Value::Integer(i64::from_be_bytes(self.fixed()?)),
            0xa0..=0xbf | 0xd9..=0xdb => {
                let size = match tag {
                    0xd9 => u8::from_be_bytes(self.fixed()?) as usize,
                    0xda => u16::from_be_bytes(self.fixed()?) as usize,
                    0xdb => u32::from_be_bytes(self.fixed()?) as usize,
                    _ => usize::from(tag & 31),
                };
                Value::String(lua.create_string(self.take(size)?)?)
            }
            0x80..=0x9f | 0xdc..=0xdf => {
                let n = match tag {
                    0xdc | 0xde => u16::from_be_bytes(self.fixed()?) as usize,
                    0xdd | 0xdf => u32::from_be_bytes(self.fixed()?) as usize,
                    _ => usize::from(tag & 15),
                };
                let array = matches!(tag, 0x90..=0x9f | 0xdc | 0xdd);
                let cost = n.checked_mul(if array { 1 } else { 2 });
                if cost.is_none_or(|cost| cost > self.limits.nodes || cost > self.remaining.len()) {
                    return Err(invalid("cmsgpack collection exceeds input or budget"));
                }
                let table = lua.create_table()?;
                for i in 1..=n {
                    let key = if array {
                        Value::Integer(i as i64)
                    } else {
                        self.read(lua, depth + 1)?
                    };
                    let value = self.read(lua, depth + 1)?;
                    table.raw_set(key, value)?;
                }
                Value::Table(table)
            }
            _ => return Err(invalid("Bad data format in input.")),
        })
    }
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/msgpack.rs"]
mod tests;
