#!/usr/bin/env python3
"""Compare the standalone Lua 5.1 and RESP conversion boundary with Redis 8.12.0.

This is a targeted differential, not a statement of complete scripting parity.
"""
from pathlib import Path

from compat_support import compare_modes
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
        ("unpack", b"return unpack({17})", ()),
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
        return rows
    finally:
        client.close()


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
