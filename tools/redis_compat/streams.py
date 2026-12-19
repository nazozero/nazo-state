"""Compare Stream replies, blocking wakeups, and durable directory edits on real sockets."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from matrix import reference, running
from wire import Connection


def server(binary, directory, mode=None, extra_args=(), clients=32, *, port=0):
    cmd = [binary, f"127.0.0.1:{port}", str(clients)]
    if mode:
        cmd.extend([directory / "data", "--appendfsync", {"write":"no", "sync":"always"}[mode]])
    cmd.extend(extra_args)
    return running(cmd, directory)


def exchange(port, version):
    results = []
    with closing(Connection(port, version)) as conn:
        def query(*args):
            response = conn.request(*args)
            results.append((args[0], response))
            return response

        key = f"stream:{version}"
        clock = key + ':clock'
        conn.request('MULTI')
        for cmd in [('XGROUP','CREATE',clock,'clock-group','0','MKSTREAM'),
                    ('XADD',clock,'*','field','first'), ('XADD',clock,'*','field','second'),
                    ('XREADGROUP','GROUP','clock-group','consumer','STREAMS',clock,'>'),
                    ('XPENDING',clock,'clock-group','-','+',10), ('XINFO','CONSUMERS',clock,'clock-group')]:
            assert conn.request(*cmd) == ['+', 'QUEUED']
        reply = conn.request('EXEC')
        assert reply[0] == '*' and all(r[0] != '-' for r in reply[1]), reply
        ids = [bytes.fromhex(item[1]).split(b'-') for item in reply[1][1:3]]
        assert ids[0][0] == ids[1][0] and int(ids[1][1]) == int(ids[0][1]) + 1
        assert all(entry[1][2] == [':','0'] for entry in reply[1][4][1])
        results.append(('fixed transaction clock', True))
        for i in range(1, 5):
            query("XADD", key, i, "f", "v")
        query("XGROUP", "CREATE", key, "g", "0")
        query("XREADGROUP", "GROUP", "g", "", "COUNT", 3, "STREAMS", key, ">")
        query("XNACK", key, "g", "silent", "IDS", 2, 3, 1)
        query("XNACK", key, "g", "fatal", "IDS", 1, 4, "FORCE")
        query("XNACK", key, "g", "FAIL", "IDS", 1, 9, "FORCE")
        query("XNACK", key, "g", "FAIL", "IDS", 2, 3, 3, "RETRYCOUNT", 7)
        query("XPENDING", key, "g")
        rows = query("XPENDING", key, "g", "-", "+", 10)
        # Live owners have an elapsed duration; unowned entries must be exactly -1.
        for _, fields in rows[1]:
            if fields[2] != [":", "-1"]:
                assert int(fields[2][1]) >= 0
                fields[2][1] = "owned idle"
        res = query("XREADGROUP", "GROUP", "g", "new", "CLAIM", 999999,
                    "COUNT", 3, "STREAMS", key, ">")
        entries = res[1][0][1][1][1] if version == 2 else res[1][0][1][1]
        for _, fields in entries:
            assert int(fields[2][1]) >= 999999
            fields[2][1] = "eligible"
        query("XACK", key, "g", "2-0", "1-0")
        query("XTRIM", key, "MINID", "=", "3", "ACKED")
        query("XRANGE", key, "-", "+")
        query("XTRIM", key, "DELREF", "MAXLEN", 0)
        query("XPENDING", key, "g")
        query("XADD", key, "MAXLEN", "=", 0, "9", "f", "v")
        query("XLEN", key)
        query("XADD", key + ":absent", "NOMKSTREAM", "*", "f", "v")
        query("XSETID", key, "9-5", "ENTRIESADDED", 5)
        query("XSETID", key, 1, "MAXDELETEDID", 2)
        for size, quantity in ((3, 205), (81, 110), (1970, 8)):
            trimkey = key + ":nodes:" + str(size)
            for i in range(1, quantity+1):
                f = "one" if i % 3 else "02"
                query("XADD", trimkey, i, f, b"x"*size)
            query("XDEL", trimkey, 2)
            query("XTRIM", trimkey, "MAXLEN", "~", 3, "LIMIT", 1)
            query("XTRIM", trimkey, "MINID", "~", quantity//2)
            query("XTRIM", trimkey, "MAXLEN", "~", 3, "LIMIT", 0)
            query("XLEN", trimkey)
            query("XINFO", "STREAM", trimkey)
            query("XINFO", "STREAM", trimkey, "FULL", "COUNT", 1)
            query("XRANGE", trimkey, "-", "+", "COUNT", 1)
            query("XADD", trimkey, "MAXLEN", "~", "0", "LIMIT", 0, quantity+1, "f", "v")
            query("XLEN", trimkey)
        for policy in ("ACKED", "DELREF", "KEEPREF"):
            t = key + ":" + policy
            for i in range(1,8):
                query("XADD", t, i, "f", "v")
            query("XGROUP", "CREATE", t, "g", 2)
            query("XREADGROUP", "GROUP", "g", "c", "COUNT", 3, "STREAMS", t, ">")
            query("XACK", t, "g", 4)
            query("XTRIM", t, "MAXLEN", "~", 1, policy)
            query("XRANGE", t, "-", "+")
            query("XPENDING", t, "g")
        idem=key+":idem"
        first=query("XADD",idem,"IDMPAUTO","p","*","a","1","b","2")
        duplicate=query("XADD",idem,"IDMPAUTO","p","*","b","2","a","1")
        assert first==duplicate and first[0]=="$"
        first[1]=duplicate[1]="generated ID, duplicate"
        query("XLEN",idem)
        query("XCFGSET",idem,"IDMP-DURATION",100,"IDMP-MAXSIZE",2)
        first=query("XADD",idem,"IDMP","p","chosen","*","f","a")
        duplicate=query("XADD",idem,"IDMP","p","chosen","*","f","b")
        assert first==duplicate and first[0]=="$"
        id_text=bytes.fromhex(first[1]).decode()
        query("XIDMPRECORD",idem,"p","chosen",id_text)
        first[1]=duplicate[1]="generated ID, explicit duplicate"
        query("XCFGSET",idem,"IDMP-MAXSIZE",1)
        query("XLEN",idem)
        query("XIDMPRECORD", idem,"p","other",999)
        query("XCFGSET",idem)
        left, right = key+":first", key+":second"
        for item in (left,right):
            for i in range(1,8):
                query("XADD",item,i,"f","v")
            query("XGROUP","CREATE",item,"g",0)
        for cap in range(1, 190):
            query("XREAD","COUNT",2,"MAXSIZE",cap,"STREAMS",left,right,0,0)
        for limit in [("MAXCOUNT",1),("MAXCOUNT",3,"COUNT",2),("MAXSIZE",1),("MAXSIZE",60),("COUNT",4,"MAXCOUNT",2),("MAXCOUNT",0),("MAXSIZE",-1)]:
            query("XREAD",*limit,"STREAMS",left,right,0,0)
            query("XGROUP","SETID",left,"g",0)
            query("XGROUP","SETID",right,"g",0)
            query("XREADGROUP","GROUP","g","c",*limit,"STREAMS",left,right,">",">")
            query("XPENDING",left,"g")
            query("XPENDING",right,"g")
        query("MULTI")
        query("XREAD","BLOCK",0,"STREAMS",left,right,"$","$")
        query("XADD",left,8,"f","new")
        query("XREAD","BLOCK",0,"MAXSIZE",1,"STREAMS",left,right,"7","7")
        query("XREADGROUP","GROUP","g","inside","BLOCK",0,"MAXCOUNT",2,"STREAMS",left,right,">",">")
        query("XREADGROUP","GROUP","g","inside","STREAMS",left, key+":missing",">",">")
        query("XREADGROUP","GROUP","g","inside","STREAMS",left,"0")
        query("EXEC")
        blockkey=key+":claim-block"
        query("XADD", blockkey, 1, "f", "x")
        query("XGROUP", "CREATE", blockkey, "g", 0)
        query("XREADGROUP", "GROUP", "g", "c", "STREAMS", blockkey, ">")
        claim=query("XREADGROUP", "BLOCK", 900, "GROUP", "g", "next", "CLAIM", 35, "STREAMS", blockkey, ">")
        rows=claim[1][0][1][1][1] if version==2 else claim[1][0][1][1]
        assert int(rows[0][1][2][1])>=35
        rows[0][1][2][1]="timed"
        query("XREAD", "COUNT", 1, "BLOCK", 5, "STREAMS", key + ":absent", "$")
        with ThreadPoolExecutor(max_workers=2) as pool, closing(Connection(port, version)) as first, closing(Connection(port, version)) as second:
            waiting = [pool.submit(c.request, "XREAD", "BLOCK", 1000, "STREAMS", key, "$") for c in (first, second)]
            for future in waiting:
                assert not future.done()
            time.sleep(.05)
            query("XADD", key, 10, "f", "wake")
            results.extend(("broadcast XREAD", future.result()) for future in waiting)
    return results


def wal(binary, mode, count):
    with TemporaryDirectory() as tmp:
        directory = Path(tmp)
        with server(binary, directory, mode) as port, closing(Connection(port)) as c:
            for i in range(1, count + 1):
                assert c.request("XADD", "s", i, "f", b"v" * 1024)[0] == "$"
            assert c.request("XGROUP", "CREATE", "s", "g", 0)[0] == "+"
            assert c.request("XREADGROUP", "GROUP", "g", "c", "COUNT", 16, "STREAMS", "s", ">")[0] == "*"
            path = directory / "data/state.wal"
            before = path.stat().st_size
            for i in range(1, 17):
                assert c.request("XACK", "s", "g", i) == [":", "1"]
            delta = path.stat().st_size - before
            assert 0 < delta < 16 * 2048, delta
            assert c.request("XNACK", "s", "g", "SILENT", "FORCE", "IDS", 2, 2, 1) == [":", "2"]
        with server(binary, directory, mode) as port, closing(Connection(port)) as c:
            assert c.request("XLEN", "s") == [":", str(count)]
            assert c.request("XPENDING", "s", "g")[1][0] == [":", "2"]
            response = c.request("XREADGROUP", "GROUP", "g", "c", "CLAIM", 999999, "COUNT", 2, "STREAMS", "s", ">")
            entries = response[1][0][1][1][1]
            assert [fields[0][1] for _, fields in entries] == [b"2-0".hex(), b"1-0".hex()]
        return {"mode": mode, "entries": count, "xack_calls": 16, "wal_bytes": delta, "reopen": True}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--redis-server", required=True, type=lambda v: Path(v).resolve())
    ap.add_argument("--nazo-server", required=True, type=lambda v: Path(v).resolve())
    args = ap.parse_args()
    with reference(args, "bare") as rp, TemporaryDirectory() as tmp, server(args.nazo_server, Path(tmp)) as np:
        for protocol in (2, 3):
            expected, actual = exchange(rp, protocol), exchange(np, protocol)
            for (cmd, a), (_, b) in zip(expected, actual, strict=True):
                if a != b:
                    raise AssertionError((protocol, cmd, a, b))
            print(json.dumps({"resp": protocol, "matched": len(expected)}), flush=True)
    for mode in ("write", "sync"):
        for count in (16, 512):
            print(json.dumps(wal(args.nazo_server, mode, count)), flush=True)


if __name__ == "__main__":
    main()
