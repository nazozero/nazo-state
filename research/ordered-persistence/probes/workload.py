"""P16 audit requests, seeds and checked replies shared by both executables."""

COMMANDS = (
    "INCR",
    "DEL",
    "GETDEL",
    "EXPIRE",
    "GETEX",
    "PERSIST",
    "DEL-miss",
    "GETEX_ro",
    "NX-noop",
    "NX",
    "XX",
    "MSET",
)
VALUE = b"x" * 16384
KEYS = [("k%02d" % i).encode() for i in range(16)]


def case(cmd):
    val, keys = VALUE, KEYS
    seeds = (
        [("SET", k, val) for k in keys]
        if cmd
        in [
            "DEL",
            "GETDEL",
            "GETEX",
            "EXPIRE",
            "PERSIST",
            "NX-noop",
            "XX",
            "GETEX_ro",
        ]
        else []
    )
    if cmd == "PERSIST":
        seeds = [("SET", k, val, "EX", 3600) for k in keys]
    tx = {
        "INCR": [("INCR", b"c" + k) for k in keys],
        "GETEX": [("GETEX", k, "EX", 2000) for k in keys],
        "GETEX_ro": [("GETEX", k) for k in keys],
        "EXPIRE": [("EXPIRE", k, 3000) for k in keys],
        "PERSIST": [("PERSIST", k) for k in keys],
        "DEL": [("DEL", k) for k in keys],
        "GETDEL": [("GETDEL", k) for k in keys],
        "DEL-miss": [("DEL", b"z" + k) for k in keys],
        "NX": [("SET", b"x" + k, val, "NX") for k in keys],
        "NX-noop": [("SET", k, val, "NX") for k in keys],
        "XX": [("SET", k, b"y" * 16384, "XX") for k in keys],
        "MSET": [("MSET", b"a" + k, val, b"b" + k, val) for k in keys],
    }[cmd]
    if cmd in ["DEL", "PERSIST", "INCR", "EXPIRE"]:
        want = 1
    elif cmd == "DEL-miss":
        want = 0
    elif cmd == "NX-noop":
        want = None
    elif cmd.startswith("GET"):
        want = val
    else:
        want = b"OK"
    return seeds, tx, [want] * len(keys)
