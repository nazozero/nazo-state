"""Sparse-array values, unsigned indexes, ring state, aggregation and errors."""


def cases(version):
    key, other, wrong = (f'p{version}:array:{suffix}' for suffix in ('a', 'b', 'wrong'))
    label = 'sparse array and ring semantics'
    for cmd in (["DEL", key, other, wrong], ["SET", wrong, "string"], ["ARINFO", key],
                ["ARLEN", key], ["ARCOUNT", key], ["ARNEXT", key], ["ARGET", key, 0],
                ["ARMGET", key, 0, 5], ["ARGETRANGE", key, 2, 0], ["ARSEEK", key, 42],
                ["ARSCAN", key, 0, 100], ["ARLASTITEMS", key, 5], ["ARDEL", key, 0],
                ["ARDELRANGE", key, 0, 100], ["ARSET", key, 3, "a", "", b'\x00\xff'],
                ["TYPE", key], ["ARINFO", key, "FULL"], ["ARGETRANGE", key, 8, 0],
                ["ARMSET", key, 1000, "far", 3, "changed", 3, "last"], ["ARCOUNT", key],
                ["ARLEN", key], ["ARSCAN", key, 1001, 0, "LIMIT", 3],
                ["ARINSERT", key, "zero", "one"], ["ARNEXT", key], ["ARLASTITEMS", key, 6],
                ["ARSEEK", key, 1000], ["ARINSERT", key, "updated", "new"],
                ["ARLASTITEMS", key, 5, "REV"], ["ARDEL", key, 1001, 1001, 0],
                ["ARLEN", key], ["ARNEXT", key], ["ARLASTITEMS", key, 4],
                ["ARDELRANGE", key, 1000, 4, 0, 1], ["ARSCAN", key, 0, 10000],
                ["ARINFO", key, "FULL"], ["ARDEL", key, 3], ["TYPE", key]):
        yield label, cmd
    for index in ('01', '+1', '-0', '-01', ' 2', '2 ', '1\x00ignored', '-1', '-2',
                  '9223372036854775808', '18446744073709551614', '18446744073709551615',
                  '18446744073709551616', '-9223372036854775809', '', 'nan', '1.0'):
        for cmd in (["ARSET", other, index, "v"], ["ARGET", other, index], ["ARLEN", other],
                    ["ARGET", wrong, index], ["ARDEL", other, index]):
            yield label, cmd
    for cmd in (["ARSET", key, 0, *[str(i) for i in range(33)]], ["ARINFO", key, "FULL"],
                ["ARDELRANGE", key, 0, 28], ["ARINFO", key, "FULL"],
                ["ARSET", key, 4096, "slice"], ["ARINFO", key, "FULL"],
                ["ARSET", key, 4294967296, "super"], ["ARINFO", key, "FULL"],
                ["ARDEL", key, 4294967296], ["ARINFO", key, "FULL"],
                ["ARSET", key, 18446744073709551614, "end"], ["ARLEN", key],
                ["ARSCAN", key, 18446744073709551614, 4096],
                ["ARSEEK", key, 18446744073709551615], ["ARNEXT", key],
                ["ARINSERT", key, "overflow"], ["ARINFO", key],
                ["ARSET", key, 18446744073709551614, "one", "two"],
                ["ARLASTITEMS", key, 1000001], ["ARGETRANGE", key, 0, 1000000],
                ["ARDELRANGE", key, 0, 18446744073709551614], ["TYPE", key]):
        yield label, cmd
    for size, values in ((4,['a','b','c']), (4,['d','e']), (7,['f']), (3,['g','h']),
                         (8,['i','j']), (2,['k','l','m']), (9,['n'])):
        for cmd in (["ARRING", key, size, *values], ["ARINFO", key, "FULL"],
                    ["ARLASTITEMS", key, 20], ["ARLASTITEMS", key, 20, "REV"],
                    ["ARSCAN", key, 0, 100], ["ARNEXT", key]):
            yield label, cmd
    for cmd in (["ARSEEK", key, 0], ["ARRING", key, 20, "first"], ["ARLASTITEMS", key, 20],
                ["ARDEL", key, 0], ["ARRING", key, 2, "after-hole"], ["ARLASTITEMS", key, 20],
                ["DEL", key], ["ARSET", key, 0, "hello", "HELLO world", "123", "abbb", b'\x00\xff'],
                ["ARMSET", key, 100, "tail", 1000000000, "HELLO"]):
        yield label, cmd
    for pattern in (["EXACT", "hello"], ["EXACT", "hello", "NOCASE", "WITHVALUES"],
                    ["MATCH", "ll"], ["GLOB", "h*o", "NOCASE", "WITHVALUES"],
                    ["RE", "^h.*o$", "NOCASE"], ["RE", "[[:digit:]]+"], ["RE", r'\d+'],
                    ["RE", "a(b)+"], ["RE", b'\x00.'], ["EXACT", "hello", "MATCH", "world", "OR"],
                    ["MATCH", "ll", "MATCH", "world", "AND", "WITHVALUES"],
                    ["MATCH", "", "LIMIT", 2], ["RE", "["], ["RE", "("], ["RE", "*"],
                    ["RE", "[z-a]"], ["RE", r'(a)\1'], ["RE", ""], ["RE", "x"*2049],
                    ["MATCH", "x", "LIMIT", 0], ["LIMIT", 1]):
        yield label, ["ARGREP", key, "-", "+", *pattern]
        yield label, ["ARGREP", key, "+", "-", *pattern]
    for values in (["1", "2", "3.5", "x", "01", "-2.7"],
                   ["1.1", "2.2", "1e300", "-1e300"], ["nan", "inf", "-inf", "-0.0"],
                   ["9223372036854775807", "9223372036854775808", "-9223372036854775808"],
                   ["1e4932", "-1e4932", "0.00000000000000001"]):
        yield label, ["DEL", key]
        yield label, ["ARINSERT", key, *values]
        for op in ('SUM','MIN','MAX','AND','OR','XOR','USED','MATCH'):
            extra=['1'] if op=='MATCH' else []
            yield label, ["AROP",key,0,100,op,*extra]
            yield label, ["AROP",key,100,0,op,*extra]
    for cmd in (["ARSCAN",key,0,1,"LIMIT"], ["ARSCAN",key,0,1,"LIMIT",0],
                ["ARLASTITEMS",wrong,0,"invalid"], ["ARLASTITEMS",wrong,1,"bad"],
                ["AROP",wrong,0,1,"BAD"], ["AROP",key,0,1,"MATCH"],
                ["AROP",key,0,1,"SUM","extra"], ["ARINFO",key,"EXTRA"],
                ["ARRING",key,0,"x"], ["ARRING",key,"x","x"],
                ["ARSET",key,0,"same"], ["WATCH",key], ["ARSET",key,0,"same"],
                ["MULTI"], ["PING"], ["EXEC"], ["MULTI"], ["ARINSERT",key,"transaction"],
                ["ARSEEK",key,0], ["ARRING",key,4,"one","two"], ["ARLASTITEMS",key,4],
                ["EXEC"], ["EVAL","return redis.call('ARCOUNT',KEYS[1])",1,key],
                ["COPY",key,other,"REPLACE"], ["ARLASTITEMS",other,4],
                ["PEXPIREAT",other,4102444800000], ["ARSET",other,1,"ttl"],
                ["PEXPIRETIME",other], ["DEL",key,other,wrong]):
        yield label, cmd
