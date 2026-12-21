//! Lua 5.1 table operations whose loops run in the metered VM.
use super::{strings::Budget, vm::invalid};
use omnilua::{Lua, Table};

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
    let table: Table = make.call(charge)?;
    lua.globals().raw_set("table", table)
}

const TABLES: &[u8] = br#"
local kind, tonumber, tostring = type, tonumber, tostring
local error, select, next, rawget, rawset = error, select, next, rawget, rawset
local floor, ceil = math.floor, math.ceil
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
    if kind(n) ~= 'number' or n ~= n then error('integer expected', 3) end
    n = n < 0 and ceil(n) or floor(n)
    if n < -2147483648 or n > 2147483647 then error('table index out of range', 3) end
    return n
end

local function text(v)
    local t = kind(v)
    if t == 'number' then return tostring(v) end
    if t == 'string' then return v end
    error('string or number expected for table.concat', 3)
end

return function(charge)
    local lib = {}
    function lib.getn(t)
        return #checked_table(t)
    end

    function lib.setn(t)
        checked_table(t)
        error("'setn' is obsolete", 2)
    end

    function lib.maxn(t)
        checked_table(t)
        local count, greatest = 0, 0
        for k in next, t do
            count = count + 1
            if count > STEP_LIMIT then error('table.maxn work budget exceeded', 2) end
            if kind(k) == 'number' and k > greatest then greatest = k end
        end
        return greatest
    end

    function lib.insert(t, ...)
        local last = #checked_table(t) + 1
        local n = select('#', ...)
        local pos, value = ...
        if n == 1 then
            value, pos = pos, last
        elseif n == 2 then
            pos = index(pos)
        else
            error("wrong number of arguments to 'insert'", 2)
        end
        -- Lua 5.1 permits non-contiguous and zero-based placement.
        if last - pos > STEP_LIMIT then error('table.insert work budget exceeded', 2) end
        for i = last, pos + 1, -1 do rawset(t, i, rawget(t, i - 1)) end
        rawset(t, pos, value)
    end

    function lib.remove(t, pos)
        local last = #checked_table(t)
        if pos == nil then pos = last else pos = index(pos) end
        if pos < 1 or pos > last then return end
        if last - pos > STEP_LIMIT then error('table.remove work budget exceeded', 2) end
        local result = rawget(t, pos)
        for i = pos, last - 1 do rawset(t, i, rawget(t, i + 1)) end
        rawset(t, last, nil)
        return result
    end

    local function checked_callback(fn)
        if kind(fn) ~= 'function' then error('function expected', 3) end
    end

    function lib.foreach(t, fn)
        checked_table(t)
        checked_callback(fn)
        local count = 0
        for key,value in next, t do
            count = count + 1
            if count > STEP_LIMIT then error('table.foreach work budget exceeded', 2) end
            local result = fn(key, value)
            if result ~= nil then return result end
        end
    end

    function lib.foreachi(t, fn)
        local last = #checked_table(t)
        checked_callback(fn)
        for i = 1, last do
            if i > STEP_LIMIT then error('table.foreachi work budget exceeded', 2) end
            local result = fn(i, rawget(t, i))
            if result ~= nil then return result end
        end
    end

    function lib.sort(t, fn)
        local n = #checked_table(t)
        if fn ~= nil then checked_callback(fn) end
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
            local x,y = rawget(t,a),rawget(t,b)
            if less(y,x) then
                rawset(t,a,y)
                rawset(t,b,x)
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
                    x = rawget(t,low)
                until not less(x,pivot)
                repeat
                    high = high-1
                    if high < first then error('invalid order function for sorting', 3) end
                    y = rawget(t,high)
                until not less(pivot,y)
                if high < low then return low end
                rawset(t,low,y)
                rawset(t,high,x)
            end
        end

        -- Median-of-three partitioning with Lua 5.1's comparison order.
        -- Keep the native sort disabled; both loops and callbacks run in Lua.
        local function order(first,last)
            while first < last do
                ordered(first,last)
                if last-first == 1 then return end
                local mid = floor((first+last)/2)
                local middle,left = rawget(t,mid),rawget(t,first)
                if less(middle,left) then
                    rawset(t,mid,left)
                    rawset(t,first,middle)
                else
                    local right = rawget(t,last)
                    if less(right,middle) then
                        rawset(t,mid,right)
                        rawset(t,last,middle)
                    end
                end
                if last-first == 2 then return end
                local pivot = rawget(t,mid)
                rawset(t,mid,rawget(t,last-1))
                rawset(t,last-1,pivot)
                local split = partition(first,last,pivot)
                local x,y = rawget(t,split),rawget(t,last-1)
                rawset(t,split,y)
                rawset(t,last-1,x)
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
        if last == nil then last = #t else last = index(last) end
        if first > last then return '' end
        local n = last - first + 1
        if n > JOIN_LIMIT then error('table.concat work budget exceeded', 2) end
        local values = {}
        local bytes = #sep * (n - 1)
        for i = 1, n do
            local value = text(rawget(t, first + i - 1))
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
