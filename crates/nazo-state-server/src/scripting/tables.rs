//! Bounded Lua 5.5 table library. Native short operations are reused; loops
//! whose work depends on guest-controlled table length run in the metered VM.
use super::{strings::Budget, vm::invalid};
use omnilua::{Function, Lua, Table};

const NATIVE: &str = "nazo:lua:native-table";

pub(super) fn retain(lua: &Lua) -> omnilua::Result<()> {
    lua.set_named_registry_value(NATIVE, lua.globals().raw_get::<_, Table>("table")?)
}

pub(super) fn host_unpack(lua: &Lua) -> omnilua::Result<Function> {
    lua.named_registry_value::<Table>(NATIVE)?.raw_get("unpack")
}

pub(super) fn install(lua: &Lua, budget: &Budget) -> omnilua::Result<()> {
    let budget = budget.clone();
    let charge = lua.create_function(move |_, (bytes, sorting): (usize, bool)| {
        budget.charge(bytes).ok_or_else(|| {
            invalid(if sorting {
                "table.sort byte budget exceeded"
            } else {
                "table.concat byte budget exceeded"
            })
        })
    })?;
    static FACTORY: super::vm::StaticChunk = super::vm::StaticChunk::new(TABLES);
    let make = FACTORY.factory(lua)?;
    let native: Table = lua.named_registry_value(NATIVE)?;
    let table: Table = make.call((native, charge))?;
    lua.globals().raw_set("table", table)
}

const TABLES: &[u8] = br#"
local kind, tonumber, tostring = type, tonumber, tostring
local error, select = error, select
local integer, mininteger, maxinteger = math.tointeger, math.mininteger, math.maxinteger
local STEP_LIMIT = 4096
local JOIN_LIMIT = 512

local function checked_table(t)
    if kind(t) ~= 'table' then error('table expected', 3) end
    return t
end

local function index(n)
    if kind(n) == 'string' then
        if #n > 128 then error('table index exceeds byte limit', 3) end
        n = tonumber(n)
    end
    n = integer(n)
    if n == nil then error('integer expected', 3) end
    return n
end

local function text(v)
    local t = kind(v)
    if t == 'number' then return tostring(v) end
    if t == 'string' then return v end
    error('string or number expected for table.concat', 3)
end

return function(native, charge)
    local lib = {}

    local function span(first, last, limit)
        if first > last then return 0 end
        -- Avoid integer wraparound before any allocation or native loop.
        if last >= mininteger + (limit - 1) and first < last - (limit - 1) then
            error('table work budget exceeded', 3)
        end
        local count = last - first + 1
        if count <= 0 or count > limit then error('table work budget exceeded', 3) end
        return count
    end

    local function length(t)
        local n = index(#checked_table(t))
        if n < 0 or n > STEP_LIMIT then error('table length exceeds work budget', 3) end
        return n
    end

    function lib.create(nseq, nrec)
        nseq = index(nseq)
        nrec = nrec == nil and 0 or index(nrec)
        if nseq < 0 or nrec < 0 or nseq > STEP_LIMIT or nrec > STEP_LIMIT - nseq then
            error('table.create capacity exceeds work budget', 2)
        end
        return native.create(nseq, nrec)
    end

    function lib.pack(...)
        if select('#', ...) > STEP_LIMIT then error('table.pack work budget exceeded', 2) end
        return native.pack(...)
    end

    function lib.unpack(t, first, last)
        checked_table(t)
        first = first == nil and 1 or index(first)
        last = last == nil and length(t) or index(last)
        span(first, last, STEP_LIMIT)
        return native.unpack(t, first, last)
    end

    function lib.move(t, first, last, dest, target)
        checked_table(t)
        first, last, dest = index(first), index(last), index(dest)
        if target == nil then target = t else checked_table(target) end
        local n = span(first, last, STEP_LIMIT)
        if n > 0 and dest > maxinteger - n + 1 then error('table.move destination out of range', 2) end
        return native.move(t, first, last, dest, target)
    end

    function lib.insert(t, ...)
        local last = length(t) + 1
        local n = select('#', ...)
        local pos, value = ...
        if n == 1 then
            value, pos = pos, last
        elseif n == 2 then
            pos = index(pos)
        else
            error("wrong number of arguments to 'insert'", 2)
        end
        if pos < 1 or pos > last then error('position out of bounds', 2) end
        for i = last, pos + 1, -1 do t[i] = t[i-1] end
        t[pos] = value
    end

    function lib.remove(t, pos)
        local last = length(t)
        if pos == nil then pos = last else pos = index(pos) end
        if pos ~= last and (pos < 1 or pos > last + 1) then error('position out of bounds', 2) end
        local result = t[pos]
        for i = pos, last - 1 do t[i] = t[i+1] end
        t[last > pos and last or pos] = nil
        return result
    end

    function lib.sort(t, fn)
        local n = length(t)
        if n > 1 and fn ~= nil and kind(fn) ~= 'function' then error('function expected', 2) end
        if n > JOIN_LIMIT then error('table.sort work budget exceeded', 2) end

        local function less(a,b)
            if kind(a) == 'string' and kind(b) == 'string' then
                local a_len,b_len = #a,#b
                charge(a_len < b_len and a_len or b_len, true)
            end
            if fn ~= nil then return fn(a,b) end
            return a < b
        end
        local function ordered(a,b)
            local x,y = t[a],t[b]
            if less(y,x) then
                t[a] = y
                t[b] = x
                return true
            end
            return false
        end
        local function partition(first,last,pivot)
            local low,high = first,last-1
            while true do
                local x,y
                repeat
                    low = low+1
                    if low > last then error('invalid order function for sorting', 3) end
                    x = t[low]
                until not less(x,pivot)
                repeat
                    high = high-1
                    if high < first then error('invalid order function for sorting', 3) end
                    y = t[high]
                until not less(pivot,y)
                if high < low then return low end
                t[low] = y
                t[high] = x
            end
        end

        -- Metered, in-place quicksort; Lua does not promise a comparison order.
        -- Keep the native sort disabled; both loops and callbacks run in Lua.
        local function order(first,last)
            while first < last do
                ordered(first,last)
                if last-first == 1 then return end
                local mid = (first+last)//2
                local middle,left = t[mid],t[first]
                if less(middle,left) then
                    t[mid] = left
                    t[first] = middle
                else
                    local right = t[last]
                    if less(right,middle) then
                        t[mid] = right
                        t[last] = middle
                    end
                end
                if last-first == 2 then return end
                local pivot = t[mid]
                t[mid] = t[last-1]
                t[last-1] = pivot
                local split = partition(first,last,pivot)
                local x,y = t[split],t[last-1]
                t[split] = y
                t[last-1] = x
                if split-first < last-split then
                    order(first,split-1)
                    first = split+1
                else
                    order(split+1,last)
                    last = split-1
                end
            end
        end
        order(1,n)
    end

    function lib.concat(t, sep, first, last)
        checked_table(t)
        if sep == nil then sep = '' else sep = text(sep) end
        if first == nil then first = 1 else first = index(first) end
        if last == nil then last = length(t) else last = index(last) end
        local n = span(first, last, JOIN_LIMIT)
        if n == 0 then return '' end
        local values = {}
        local bytes = #sep * (n - 1)
        for i = 1, n do
            local value = text(t[first + i - 1])
            values[i] = value
            bytes = bytes + #value
        end
        -- Pairwise joins copy at most one result's worth per level. Charge
        -- before the first join, sharing the invocation's string byte quota.
        local levels, width = 0, 1
        while width < n do levels, width = levels + 1, width * 2 end
        charge(bytes * (1 + levels), false)
        while n > 1 do
            local k = 0
            for i = 1, n, 2 do
                k = k + 1
                if i < n then values[k] = values[i] .. sep .. values[i+1]
                else values[k] = values[i] end
            end
            for i = k + 1, n do values[i] = nil end
            n = k
        end
        return values[1]
    end
    return lib
end
"#;
