"""Frozen representative semantic sources; never a product implementation."""
import hashlib

MARKER = bytes([0, 255, 13, 10, 127, 128, 1, 254]) * 4
SEED = 7
MODULUS = 1000003
STEPS = (8, 128, 512)


def shape(workload):
    for count in STEPS:
        if workload == f"evalsha_read_{count}":
            return count, False, False
        if workload == f"evalsha_ro_{count}":
            return count, True, False
    if workload == "evalsha_write_128":
        return 128, False, True
    return None


def source(workload):
    spec = shape(workload)
    if spec is None:
        raise ValueError("not an identity-study source workload")
    steps, readonly, writes = spec
    text = "#!lua flags=no-writes\n" if readonly else ""
    text += "local x=tonumber(ARGV[1])\n"
    for step in range(1, steps + 1):
        text += f"x=(x*33+{step})%1000003\n"
    operation = "INCR" if writes else "GET"
    text += "return {x,redis.call('" + operation + "',KEYS[1]),ARGV[2]}"
    return text


def checksum(steps):
    value = SEED
    for step in range(1, steps + 1):
        value = (value * 33 + step) % MODULUS
    return value


def proof(workload):
    steps, readonly, writes = shape(workload)
    text = source(workload)
    return {"source_utf8": text, "source_bytes": len(text.encode()),
        "source_sha1": hashlib.sha1(text.encode()).hexdigest(),
        "semantic_steps": steps, "expected_checksum": checksum(steps),
        "seed": SEED, "marker_hex": MARKER.hex(),
        "verb": "EVALSHA_RO" if readonly else "EVALSHA",
        "native_command": "INCR" if writes else "GET",
        "script_exists_before_cold": True,
        "timing_scope": "every public cached request includes engine preparation, fresh VM compilation, execution, native command and response; SCRIPT LOAD only establishes the cache hit before cold/warmup"}


WORKLOADS = [f"evalsha_read_{count}" for count in STEPS] + [f"evalsha_ro_{count}" for count in STEPS] + ["evalsha_write_128", "eval_const", "fcall_const", "get"]
ERROR_SOURCE = "redis.call('INCR',KEYS[1]);error('pr158_evalsha_recovery_expected_error')"
