#!/usr/bin/env python3
"""Compare Redis host/RESP behavior and explicit Lua 5.1 versus 5.5 language semantics.

This is a targeted differential, not a statement of complete scripting parity.
"""
from pathlib import Path

from compat_support import compare_modes, wire_array, wire_integer, wire_text
from matrix import reference, running
from wire import Connection


def server(binary, directory, mode):
    cmd = [str(Path(binary).resolve()), "127.0.0.1:0", "32"]
    if mode is not None:
        cmd.append(str(directory / "store"))
        if mode == "write":
            cmd += ["--appendfsync", "no", "--ack-after-write", "yes"]
    return running(cmd, directory)


def exercise(port, version):
    cases = (
        ("version", b"return _VERSION", ()),
        ("unpack", b"return (table.unpack or unpack)({17})", ()),
        ("numbers", b"return {2.9,-2.9,9007199254740992==9007199254740993 and 1 or 0}", ()),
        ("binary", b"return {ARGV[1],string.len(ARGV[1])}", (b"a\x00\xff",)),
        ("default resp", b"return {true,false,'tail'}", ()),
        ("script resp3", b"redis.setresp(3); return {true,false}", ()),
        ("tagged map", b"redis.setresp(3); return {map={answer=42}}", ()),
        ("tagged set", b"redis.setresp(3); return {set={answer=true}}", ()),
        ("tagged double", b"return {double=2.5}", ()),
        ("tagged bignum", b"return {big_number='123456789012345678901234567890'}", ()),
        ("tagged verbatim", b"return {verbatim_string={format='txt',string='answer'}}", ()),
        ("status", b"return redis.status_reply('ready')", ()),
        ("error", b"return redis.error_reply('ERR scripted')", ()),
        ("sha1hex", b"return redis.sha1hex('abc')", ()),
        ("reset script protocol", b"return {true,false}", ()),
    )
    client = Connection(port, version)
    try:
        rows = [(label, client.request("EVAL", source, 0, *args)) for label, source, args in cases]
        rows.append(("prepare list", client.request("LPUSH", "lua:oracle:list", "item")))
        rows.append(("protected error tag", client.request(
            "EVAL", "local e=redis.pcall('GET',KEYS[1]); return string.sub(e.err,1,9)",
            1, "lua:oracle:list",
        )))
        rows.extend([
            ("prepare binary string", client.request("SET", "lua:present", b"a\x00\xff")),
            ("prepare expiration", client.request("SET", "lua:timed", "a", "PXAT", 4102444800123)),
            ("readonly scalar host replies", client.request("EVAL_RO", """
                return {redis.call('STRLEN',KEYS[1]), redis.call('TYPE',KEYS[1]).ok,
                        redis.call('TYPE',KEYS[2]).ok, redis.call('STRLEN',KEYS[2]),
                        redis.call('TTL',KEYS[1]), redis.call('PTTL',KEYS[1]),
                        redis.call('TTL',KEYS[2]), redis.call('PTTL',KEYS[2]),
                        redis.call('EXISTS',KEYS[1],KEYS[2],KEYS[1])}
            """, 2, "lua:present", "lua:missing")),
            ("absolute expiration host replies", client.request("EVAL_RO", """
                return {redis.call('EXPIRETIME',KEYS[1]),redis.call('PEXPIRETIME',KEYS[1]),
                        redis.call('EXPIRETIME',KEYS[2]),redis.call('PEXPIRETIME',KEYS[3])}
            """, 3, "lua:timed", "lua:present", "lua:missing")),
            ("strlen wrong type", client.request("EVAL_RO", """
                local err=redis.pcall('STRLEN',KEYS[1]); return string.sub(err.err,1,9)
            """, 1, "lua:oracle:list")),
            ("expiry edit visible to script", client.request("EVAL", """
                redis.call('EXPIRE',KEYS[1],60)
                return {redis.call('TTL',KEYS[1])>0 and 1 or 0,redis.call('PTTL',KEYS[1])>0 and 1 or 0}
            """, 1, "lua:present")),
        ])
        key = "lua:condition"
        missing = "lua:condition-missing"
        rows.extend([
            ("nx with pxat", client.request("EVAL", """
                return {redis.call('SET',KEYS[1],'first','NX','PXAT',4102444800123).ok,
                        redis.call('PEXPIRETIME',KEYS[1])}
            """, 1, key)),
            ("nx miss does not change expiry", client.request("EVAL", """
                return {redis.call('SET',KEYS[1],'rejected','NX','PX',10000),
                        redis.call('GET',KEYS[1]), redis.call('PEXPIRETIME',KEYS[1])}
            """, 1, key)),
            ("xx miss remains absent", client.request("EVAL", """
                return {redis.call('SET',KEYS[1],'rejected','XX','EX',10),redis.call('EXISTS',KEYS[1])}
            """, 1, missing)),
            ("xx get keepttl", client.request("EVAL", """
                return {redis.call('SET',KEYS[1],'second','XX','GET','KEEPTTL'),
                        redis.call('GET',KEYS[1]),redis.call('PEXPIRETIME',KEYS[1])}
            """, 1, key)),
            ("nx get on existing key", client.request("EVAL", """
                return {redis.call('SET',KEYS[1],'rejected','NX','GET'),
                        redis.call('GET',KEYS[1]),redis.call('PEXPIRETIME',KEYS[1])}
            """, 1, key)),
            ("xx with exat", client.request("EVAL", """
                return {redis.call('SET',KEYS[1],'third','XX','EXAT',4102444801).ok,
                        redis.call('PEXPIRETIME',KEYS[1])}
            """, 1, key)),
            ("ex and px ttl", client.request("EVAL", """
                local ex=redis.call('SET',KEYS[1],'third','EX',3600).ok
                local a=redis.call('PTTL',KEYS[1])
                local px=redis.call('SET',KEYS[1],'third','PX',30000).ok
                local b=redis.call('PTTL',KEYS[1])
                return {ex,px,a>3590000 and a<=3600000,b>25000 and b<=30000}
            """, 1, key)),
            ("conflict pcall keeps original", client.request("EVAL", """
                local e=redis.pcall('SET',KEYS[1],'rejected','NX','XX')
                return {string.sub(e.err,1,3),redis.call('GET',KEYS[1])}
            """, 1, key)),
            ("set get wrong type stays list", client.request("EVAL", """
                local e=redis.pcall('SET',KEYS[1],'rejected','GET')
                return {string.sub(e.err,1,9),redis.call('TYPE',KEYS[1]).ok}
            """, 1, "lua:oracle:list")),
            ("readonly cannot set even when nx would fail", client.request("EVAL_RO", """
                local ok=pcall(redis.call,'SET',KEYS[1],'rejected','NX')
                return {ok,redis.call('GET',KEYS[1])}
            """, 1, key)),
        ])
        rows.append(("mget order duplicates absent and wrong type", client.request("EVAL_RO", """
            local a=redis.call('MGET',KEYS[1],KEYS[2],KEYS[3],KEYS[1])
            return {a[1],type(a[2]),type(a[3]),a[4]}
        """, 3, "lua:present", "lua:missing", "lua:oracle:list")))
        rows.append(("mget resp3 sparse result", client.request("EVAL_RO", """
            redis.setresp(3)
            local a=redis.call('MGET',KEYS[1],KEYS[2],KEYS[1],KEYS[3])
            return {a[1],type(a[2]),a[3],type(a[4])}
        """, 3, "lua:present", "lua:missing", "lua:oracle:list")))
        rows.append(("mget at argument budget", client.request("EVAL_RO", """
            local ks={}
            for i=1,127 do ks[i]=KEYS[1] end
            local a=redis.call('MGET',(table.unpack or unpack)(ks))
            return {#a,a[1],a[127]}
        """, 1, "lua:present")))
        rows.append(("mget sees staged edits", client.request("EVAL", """
            redis.call('SET',KEYS[1],'new')
            redis.call('DEL',KEYS[2])
            return redis.call('MGET',KEYS[2],KEYS[1],KEYS[1])
        """, 2, "lua:mget", "lua:timed")))
        rows.append(("multikey delete and staged visibility", client.request("EVAL", """
            redis.call('SET',KEYS[1],'first')
            redis.call('SET',KEYS[2],'second')
            return {redis.call('DEL',KEYS[1],KEYS[3],KEYS[1],KEYS[2]),
                    redis.call('EXISTS',KEYS[1],KEYS[2],KEYS[3])}
        """, 3, "lua:delete-a", "lua:delete-b", "lua:delete-miss")))
        rows.append(("mixed-type delete and duplicate", client.request("EVAL", """
            redis.call('SET', KEYS[1], 'text')
            return {redis.call('DEL', KEYS[1], KEYS[2], KEYS[2]),redis.call('TYPE',KEYS[2]).ok}
        """, 2, "lua:delete-a", "lua:oracle:list")))
        rows.append(("prepare readonly delete probe", client.request("SET", "lua:delete-a", "kept")))
        rows.append(("readonly rejects variadic delete", client.request("EVAL_RO", """
            local ok=pcall(redis.call,'DEL',KEYS[1],KEYS[2])
            return {ok,redis.call('GET',KEYS[1])}
        """, 2, "lua:delete-a", "lua:delete-b")))
        for mode in ((), ("sYnC",), ("aSyNc",)):
            label = " ".join(mode) or "default"
            seed = client.request("SCRIPT", "LOAD", "return 172")
            digest = bytes.fromhex(seed[1])
            rows.extend([
                (f"load before {label} flush", seed),
                (f"invalid {label} flush", client.request("SCRIPT", "FLUSH", "invalid")),
                (f"survives invalid {label} flush", client.request("SCRIPT", "EXISTS", digest)),
                (f"{label} flush", client.request("SCRIPT", "FLUSH", *mode)),
                (f"absent after {label} flush", client.request("SCRIPT", "EXISTS", digest)),
                (f"miss after {label} flush", client.request("EVALSHA", digest, 0)),
                (f"reload after {label} flush", client.request("EVAL", "return 172", 0)),
                (f"reloaded digest after {label} flush", client.request("EVALSHA", digest, 0)),
            ])
        return rows
    finally:
        client.close()


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise, language_differences={
        "version": (wire_text("Lua 5.1"), wire_text("Lua 5.5")),
        "numbers": (
            wire_array(wire_integer(2), wire_integer(-2), wire_integer(1)),
            wire_array(wire_integer(2), wire_integer(-2), wire_integer(0)),
        ),
    })
