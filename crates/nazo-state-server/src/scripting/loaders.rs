//! Bounded in-memory Lua 5.1 loading. Host filesystem/package loading remains disabled.
use super::{
    strings::Budget,
    vm::{StaticChunk, invalid},
};
use omnilua::{Function, Lua, Table, Value, Variadic};

const LOAD: &str = "nazo:lua:load";
const LOADSTRING: &str = "nazo:lua:loadstring";
const DUMP: &str = "nazo:lua:dump";

pub(super) fn retain(lua: &Lua, strings: &Table) -> omnilua::Result<()> {
    let globals = lua.globals();
    lua.set_named_registry_value(LOAD, globals.raw_get::<_, Function>("load")?)?;
    lua.set_named_registry_value(LOADSTRING, globals.raw_get::<_, Function>("loadstring")?)?;
    lua.set_named_registry_value(DUMP, strings.raw_get::<_, Function>("dump")?)
}

pub(super) fn install(lua: &Lua, budget: &Budget, private: Option<Table>) -> omnilua::Result<()> {
    let budget = budget.clone();
    let charge = lua.create_function(move |_, bytes: usize| {
        budget
            .charge(bytes)
            .ok_or_else(|| invalid("Lua loader byte budget exceeded"))
    })?;
    static FACTORY: StaticChunk = StaticChunk::new(
        br#"
        local type, tostring, error, byte = type, tostring, error, string.byte
        return function(rawload, rawloadstring, rawdump, charge, private)
            local function text(v, name)
                if type(v) == 'number' then v = tostring(v) end
                if type(v) ~= 'string' then error(name .. ' expects a string', 3) end
                return v
            end
            local function chunkname(name)
                if name == nil then return nil end
                name = text(name, 'chunk name')
                if #name > 1024 then error('Lua chunk name exceeds byte limit', 3) end
                charge(#name)
                return name
            end
            local function loadstring(source, name)
                source = text(source, 'loadstring')
                name = chunkname(name)
                if byte(source, 1) == 27 then return nil, 'Lua binary loading is not supported' end
                if #source > 32768 then return nil, 'Lua source exceeds byte limit' end
                charge(#source + 64)
                return rawloadstring(source, name)
            end
            local function load(reader, name)
                if type(reader) ~= 'function' then error('load expects a reader function', 2) end
                name = chunkname(name)
                local count, total = 0, 0
                return rawload(function()
                    count = count + 1
                    if count > 1024 then error('Lua reader call limit exceeded') end
                    local value = reader()
                    if value == nil then return nil end
                    value = text(value, 'reader function')
                    total = total + #value
                    if total > 32768 then error('Lua source exceeds byte limit') end
                    charge(#value + 64)
                    return value
                end, name, 't')
            end
            local function dump(f)
                if type(f) ~= 'function' then error('string.dump expects a function', 2) end
                if private and private[f] then error('unable to dump given function', 2) end
                charge(4096)
                local source = rawdump(f)
                if #source > 262144 then error('Lua binary chunk exceeds byte limit', 2) end
                charge(#source)
                return source
            end
            return load, loadstring, dump
        end
    "#,
    );
    let load: Function = lua.named_registry_value(LOAD)?;
    let loadstring: Function = lua.named_registry_value(LOADSTRING)?;
    let dump: Function = lua.named_registry_value(DUMP)?;
    let (load, loadstring, dump): (Function, Function, Function) =
        FACTORY.factory(lua)?.call(Variadic::from(vec![
            Value::Function(load),
            Value::Function(loadstring),
            Value::Function(dump),
            Value::Function(charge),
            private.map_or(Value::Nil, Value::Table),
        ]))?;
    let globals = lua.globals();
    globals.raw_set("load", load)?;
    globals.raw_set("loadstring", loadstring)?;
    let strings: Table = globals.raw_get("string")?;
    strings.raw_set("dump", dump)
}
