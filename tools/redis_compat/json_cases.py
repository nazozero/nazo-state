"""Probe legacy and JSONPath reply shapes with fresh documents per command."""
def json_cases(key):
    doc = '{"v":[{"a":4},[1,3],2,true,"abc",null],"n":4,"s":"ß"}'
    for cmd, tail in (
        ("JSON.TYPE", []), ("JSON.ARRLEN", []), ("JSON.OBJLEN", []), ("JSON.STRLEN", []),
        ("JSON.OBJKEYS", []), ("JSON.RESP", []), ("JSON.ARRINDEX", ["3"]),
        ("JSON.NUMINCRBY", ["3"]), ("JSON.NUMMULTBY", ["2"]), ("JSON.NUMPOWBY", ["2"]),
        ("JSON.TOGGLE", []), ("JSON.CLEAR", []), ("JSON.STRAPPEND", ['"q"']),
        ("JSON.ARRAPPEND", ["3", "4"]), ("JSON.ARRINSERT", ["0", "3"]),
        ("JSON.ARRPOP", []), ("JSON.ARRTRIM", ["1", "-1"]), ("JSON.DEL", []),
    ):
        for path in ("$.v[*]", ".v[2]", "$.absent", ".absent"):
            yield "JSON document setup", ["JSON.SET", key, "$", doc]
            yield "JSON typed path", [cmd,key,path,*tail]
            yield "JSON state after command", ["JSON.GET", key]
    for cmd in (
        ["JSON.SET",key,"$",doc], ["JSON.SET",key,"$.x",'{"e":[0,1,2]}',"NX"],
        ["JSON.SET",key,"$.x",'0',"NX"], ["JSON.SET",key,"$.z","0","XX"],
        ["JSON.GET",key,"$..e"], ["JSON.GET",key,"$.v[1:3]"],
        ["JSON.MGET",key,key+"absent","$.v[-1]"],
        ["MULTI"], ["JSON.SET",key,"$.n","11"], ["JSON.GET",key,"$.n"], ["EXEC"],
        ["EXPIRE",key,"600"], ["JSON.DEL",key,"$.x"], ["PERSIST",key],
        ["SET",key,"s"], ["JSON.GET",key], ["JSON.SET",key,"$","bad"], ["GET",key]
    ):
        yield "JSON selection and atomicity",cmd

    other = key + "/second"
    for cmd in (
        ["DEL", key, other], ["JSON.MSET", key,"$","{}",key,"$.x","5"], ["JSON.MGET",key,other,"$"],
        ["JSON.MSET",key,"$",'{"x":1}',other,"$","{}"], ["JSON.MSET",key,"$.y","3",key,"$.y","4"],
        ["JSON.MSET",key,"$","{}",key,"$.x","8"], ["JSON.MSET",key,"$.void.missing","2",other,"$","9"],
        ["JSON.MGET",key,other,"$"], ["MULTI"],["JSON.MSET",key,"$","{}",other,"$","{}"],
        ["JSON.MERGE",other,"$",'{"x":null,"y":{"a":1,"b":2}}'],["JSON.MGET",key,other,"$"],["EXEC"],
        ["JSON.MERGE",other,"$",'{"y":{"a":null,"b":3},"z":true}'],["JSON.GET",other],
        ["JSON.MERGE",other,"$.absent","null"],["JSON.GET",other],["JSON.MERGE",other,"$[*]","0"],
        ["EXPIRE",key,"300"],["JSON.MSET",key,"$","0",other,"$","invalid"],["JSON.GET",key],
        ["PERSIST",key],["SET",other,"wrong"],["JSON.MSET",key,"$","2",other,"$","1"],["JSON.GET",key]
    ):
        yield "JSON merge and multi-key updates",cmd
