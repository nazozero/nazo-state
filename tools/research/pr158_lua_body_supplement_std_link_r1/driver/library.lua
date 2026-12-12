#!lua name=pr158_lua_recovery_r1
redis.register_function('pr158_lua_recovery_r1_read', function(KEYS, ARGV)
  return redis.call('MGET', unpack(KEYS))
end)
redis.register_function('pr158_lua_recovery_r1_write', function(KEYS, ARGV)
  local args = {}
  for i = 1, #KEYS do
    args[2 * i - 1] = KEYS[i]
    args[2 * i] = ARGV[i]
  end
  redis.call('MSET', unpack(args))
  return redis.call('MGET', unpack(KEYS))
end)
redis.register_function('pr158_lua_recovery_r1_set_value', function(KEYS, ARGV)
  redis.call('SET', KEYS[1], ARGV[1])
  return ARGV[1]
end)
redis.register_function('pr158_lua_recovery_r1_compute', function(KEYS, ARGV)
  local total = 0
  for i = 1, 100 do total = total + i end
  return total
end)
