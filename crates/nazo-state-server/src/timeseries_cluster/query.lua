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
local integerLimit = 9007199254740992
local command, exact, latest = {}, false, false
while p <= #ARGV do
    command[#command+1] = ARGV[p]
    if string.upper(ARGV[p]) == 'LATEST' then latest = true end
    local number = tonumber(ARGV[p])
    if number and math.abs(number) >= integerLimit then exact = true end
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
            if name == 'lastTimestamp' and metadata[i+1] >= integerLimit then largeTimestamp = true end
            if name == 'sourceKey' then source = metadata[i+1] end
        end
        local matched = true
        for _,filter in ipairs(filters) do
            local found = filter[3] == 0
            for _,pair in ipairs(labels) do
                if pair[1] == filter[1] then
                    if filter[3] == 0 then found = false; break end
                    if filter[4][pair[2]] then found = true; break end
                end
            end
            if found == filter[2] then matched = false; break end
        end
        if matched then
            if not withLabels then labels = {} end
            local samples = {}
            local binary = mode ~= 0 and (largeTimestamp or exact)
            if mode ~= 0 and not binary then
                local args = {command[1],key}
                for i = 2,#command do args[#args+1] = command[i] end
                samples = redis.call(unpack(args))
                -- LATEST and shifted bucket timestamps can exceed the stored
                -- lastTimestamp. Either endpoint can be newest in a range.
                if #samples > 0 then
                    if mode == 1 then
                        binary = samples[1] >= integerLimit
                    else
                        binary = samples[1][1] >= integerLimit or samples[#samples][1] >= integerLimit
                    end
                end
            end
            if binary then
                local parent = latest and source and redis.call('TYPE',source).ok == 'TSDB-TYPE' and redis.call('DUMP',source)
                result[#result+1] = {key,labels,redis.call('DUMP',key),parent or false}
            else
                result[#result+1] = {key,labels,samples}
            end
        end
    end
until cursor == '0'
return result
