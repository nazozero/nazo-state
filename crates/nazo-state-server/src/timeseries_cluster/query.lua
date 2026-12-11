#!lua flags=no-writes,allow-cross-slot-keys
-- Portable shard-local read. Module multi-key commands recursively distribute
-- in a cluster; individual INFO/RANGE/GET calls stay on this shard.
local mode = tonumber(ARGV[1])
local nfilters = tonumber(ARGV[2])
local withLabels = ARGV[3] == '1'
local filters = {}
local p = 4
for i = 1,nfilters do
    local name, negative, n = ARGV[p], ARGV[p+1] == '1', tonumber(ARGV[p+2])
    p = p+3
    local choices = {}
    for j = 1,n do choices[ARGV[p]] = true; p = p+1 end
    filters[i] = {name,negative,n,choices}
end
local command, exact, latest = {}, false, false
while p <= #ARGV do
    command[#command+1] = ARGV[p]
    if string.upper(ARGV[p]) == 'LATEST' then latest = true end
    local number = tonumber(ARGV[p])
    if number and math.abs(number) >= 9007199254740992 then exact = true end
    p = p+1
end
local result, cursor = {}, '0'
repeat
    local page = redis.call('SCAN',cursor,'COUNT',512,'TYPE','TSDB-TYPE')
    cursor = page[1]
    for _,key in ipairs(page[2]) do
        local metadata = redis.call('TS.INFO',key)
        local labels, largeTimestamp, source = {}, false, false
        for i = 1,#metadata,2 do
            local name = metadata[i]
            if type(name) == 'table' then name = name.ok end
            if name == 'labels' then labels = metadata[i+1] end
            if name == 'lastTimestamp' and metadata[i+1] >= 9007199254740992 then largeTimestamp = true end
            if name == 'sourceKey' then source = metadata[i+1] end
        end
        local values, matched = {}, true
        for _,pair in ipairs(labels) do values[pair[1]] = pair[2] end
        for _,filter in ipairs(filters) do
            local value = values[filter[1]]
            local found = (filter[3] == 0 and value == nil) or (filter[3] ~= 0 and filter[4][value] == true)
            if found == filter[2] then matched = false; break end
        end
        if matched then
            if not withLabels then labels = {} end
            local samples = {}
            local context = latest and source
            if mode ~= 0 and (largeTimestamp or exact) and not context then
                result[#result+1] = {key,labels,redis.call('DUMP',key),source and redis.call('DUMP',source) or false}
            else
              if mode ~= 0 then
                local args = {command[1],key}
                for i = 2,#command do args[#args+1] = command[i] end
                samples = redis.call(unpack(args))
                if context then
                    -- DUMP omits rules and their aggregation contexts; retained
                    -- source samples cannot reconstruct an unfinished bucket.
                    -- Let this shard use its real context, then fail explicitly
                    -- if Lua cannot carry an exact returned timestamp. An empty
                    -- destination can already have such a LATEST bucket.
                    if mode == 1 then
                        if samples[1] and math.abs(samples[1]) >= 9007199254740992 then
                            return redis.error_reply('ERR TSDB: shard requires native protocol for exact LATEST compaction state')
                        end
                    else
                        for _,sample in ipairs(samples) do
                            if math.abs(sample[1]) >= 9007199254740992 then
                                return redis.error_reply('ERR TSDB: shard requires native protocol for exact LATEST compaction state')
                            end
                        end
                    end
                end
              end
              result[#result+1] = {key,labels,samples}
            end
        end
    end
until cursor == '0'
return result
