#!/usr/bin/env python3
"""Cursor flow in RESP2/3, including page exhaustion and source mutation."""
import argparse
from copy import deepcopy
import json
import pathlib
import tempfile
from contextlib import ExitStack
from matrix import reference, running
from wire import Connection


def flow(a, b, version):
    cursor = [None, None]
    failed = False
    name = f"i{version}"
    prefix = f"cursor{version}/"
    def command(left, right=None, page=False):
        nonlocal failed
        actual = [a.request(*left), b.request(*(right or left))]
        raw = deepcopy(actual)
        if page:
            for i, response in enumerate(actual):
                assert response[0] == "*" and response[1][1][0] == ":", response
                cursor[i] = response[1][1][1]
                response[1][1][1] = "1" if int(cursor[i]) else "0"
        if left[:2] == ["FT.CURSOR", "READ"] and actual[0][0] == "-":
            for i in range(2):
                actual[i][1] = actual[i][1].replace(str(cursor[i]), "<cursor>")
        equal = actual[0] == actual[1]
        failed |= not equal
        print(json.dumps({"protocol":version,"request":left,"reference_request":right or left,
                          "candidate":raw[0],"reference":raw[1],"equal":equal,
                          "comparison":"cursor IDs mapped by returned page; other fields exact"}),flush=True)
    command(["FT.CREATE",name,"PREFIX",1,prefix,"SCHEMA","n","NUMERIC"])
    for i in range(4):
        command(["HSET",prefix+str(i),"n",i])
    command(["FT.AGGREGATE",name,"*","LOAD",1,"@n","SORTBY",2,"@n","ASC","WITHCURSOR","COUNT",1],page=True)
    command(["HSET",prefix+"1","n",99])
    command(["DEL",prefix+"2"])
    while int(cursor[0]):
        command(["FT.CURSOR","READ",name,cursor[0]],["FT.CURSOR","READ",name,cursor[1]],page=True)
    command(["FT.CURSOR","READ",name,cursor[0]],["FT.CURSOR","READ",name,cursor[1]])
    command(["FT.AGGREGATE",name,"*","LOAD",1,"@n","SORTBY",2,"@n","ASC","WITHCURSOR","COUNT",1],page=True)
    command(["FT.CURSOR","DEL",name,cursor[0]],["FT.CURSOR","DEL",name,cursor[1]])
    command(["FT.CURSOR","DEL",name,cursor[0]],["FT.CURSOR","DEL",name,cursor[1]])
    command(["FT.CURSOR","GC",name,0])
    command(["FT.AGGREGATE",name,"*","LOAD",1,"@n","SORTBY",2,"@n","ASC","WITHCURSOR","COUNT",100],page=True)
    command(["FT.DROPINDEX",name])
    return not failed


def main():
    p=argparse.ArgumentParser()
    p.add_argument("--candidate",required=True)
    p.add_argument("--redis-server",required=True)
    p.add_argument("--modules",type=pathlib.Path,required=True)
    args=p.parse_args()
    with ExitStack() as stack:
        tmp=pathlib.Path(stack.enter_context(tempfile.TemporaryDirectory()))
        rp=stack.enter_context(reference(args,"distribution"))
        np=stack.enter_context(running([args.candidate,"127.0.0.1:0","16"],tmp))
        passed = []
        for version in (2,3):
            a,b=Connection(np,version),Connection(rp,version)
            stack.callback(a.close);stack.callback(b.close);passed.append(flow(a,b,version))
    raise SystemExit(not all(passed))

if __name__=="__main__":
    main()
