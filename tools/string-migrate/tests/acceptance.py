"""Black-box CLI acceptance. Fault wrappers are exclusive to the temporary test PATH."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOOL = HERE.parent / "migration.py"
PY = sys.executable
DUE = int(time.time() * 1000) + 600000
KEYS = [
    k.hex() for k in (b"\0k\xff", b"empty", b"renew", b"cancel", b"post\0", b"late")
]
ACK = dict(
    redis="aof-always",
    valkey="aof-always",
    kevy="memory-clean-snapshot",
    write="write-final-barrier",
    sync="sync-before-publish",
)


def call(*cmd, fail=False, env=None):
    r = subprocess.run(
        [PY, TOOL, *map(str, cmd)], capture_output=True, text=True, env=env
    )
    if not fail and r.returncode != 0:
        raise RuntimeError((cmd, r.stderr))
    if fail and r.returncode == 0:
        raise RuntimeError(("unexpected success", cmd))
    return r


def receipt(name, **kw):
    print(json.dumps(dict(control=name, **kw)), flush=True)


def reject(name, *cmd, reason=None, env=None):
    r = call(*cmd, fail=True, env=env)
    if reason and reason not in r.stderr:
        raise RuntimeError(("wrong refusal", reason, r.stderr))
    receipt(name, exit=r.returncode, detail=r.stderr.strip()[-600:])
    return r


def status(root):
    return json.loads(call("status", root).stdout)


def contract(root, source, target, gen, keys=KEYS, **over):
    k = "kevy" in (source, target)
    p = dict(
        source=source,
        target=target,
        generation=gen,
        client="rust-permanent-bytes" if k else "redis-py-6.4.0-resp2-db0-noauth",
        commands=["GET", "SET", "DEL"]
        if k
        else ["GET", "MGET", "SET", "SET PXAT", "PERSIST", "PEXPIREAT", "DEL"],
        keys_hex=keys,
        required_ack=ACK[target],
        source_ack=ACK[source],
    )
    p.update(over)
    file = root.parent / "contract.json"
    file.write_text(json.dumps(p))
    return file


def job(root, gen, action, *extra):
    return call(
        "session", root, gen, "--", PY, HERE / "business.py", action, DUE, *extra
    )


def wrapper(base, body):
    d = Path(tempfile.mkdtemp(dir=base))
    f = d / "nazo-migrate-native"
    f.write_text("#!" + PY + "\n" + body)
    f.chmod(0o700)
    return {
        **os.environ,
        "PATH": str(d) + os.pathsep + os.environ["PATH"],
        "ACTUAL_HELPER": shutil.which("nazo-migrate-native"),
    }


def test(source, target, base):
    root = base / source
    call("init", root, source)
    if source == "kevy":
        call("session", root, "g-initial", "--", "kevy-business", "seed")
    else:
        job(root, "g-initial", "seed")
    src = status(root)
    if source == "redis" and target == "write":
        for label, over, why in [
            ("watch pipeline", dict(commands=["MULTI", "EXEC"]), "unsupported client"),
            ("unknown command", dict(commands=["HSET"]), "unsupported client"),
            (
                "unsupported SET option",
                dict(commands=["SET IFEQ"]),
                "unsupported client",
            ),
            ("wrong ACK", dict(required_ack="memory"), "target reliability"),
            ("wrong source contract", dict(source_ack="memory"), "source reliability"),
            ("duplicate declared key", dict(keys_hex=["aa", "AA"]), "duplicate domain"),
        ]:
            policy = contract(root, source, target, "g-initial", **over)
            reject(label, "move", root, policy, "g-no", reason=why)
        policy = contract(root, source, target, "g-initial")
        existing = root / "g-existing"
        existing.mkdir()
        (existing / "unknown").write_text("keep")
        reject(
            "unknown destination",
            "move",
            root,
            policy,
            "g-existing",
            reason="target already exists",
        )
        assert (existing / "unknown").read_text() == "keep"
        flag = base / "holding"
        writer = subprocess.Popen(
            [
                PY,
                TOOL,
                "session",
                root,
                "g-initial",
                "--",
                PY,
                HERE / "business.py",
                "hold",
                str(DUE),
                flag,
            ],
            stdout=subprocess.PIPE,
        )
        try:
            for _ in range(500):
                if flag.exists():
                    break
                time.sleep(0.01)
            assert flag.exists()
            reject(
                "actual live writer", "move", root, policy, "g-no", reason="unavailable"
            )
        finally:
            flag.unlink(missing_ok=True)
            assert writer.wait(timeout=10) == 0
        src = status(root)
        # Store a real successful first row using the production helper, interrupt before publication.
        env = wrapper(
            base,
            """import os,sys,subprocess,signal
b=sys.stdin.buffer.read()
if sys.argv[1]=='write':
    subprocess.run([os.environ['ACTUAL_HELPER'],*sys.argv[1:]],input=b.splitlines(keepends=True)[0],check=True)
    os.kill(os.getppid(),signal.SIGKILL)
else:
    sys.exit(subprocess.run([os.environ['ACTUAL_HELPER'],*sys.argv[1:]],input=b).returncode)
""",
        )
        r = call("move", root, policy, "g-partial", fail=True, env=env)
        assert (
            r.returncode == -9
            and status(root) == src
            and (root / "g-partial/state.wal").is_file()
        )
        raw = subprocess.check_output(
            [
                os.environ.get("ACTUAL_HELPER", "nazo-migrate-native"),
                "read",
                target,
                root / "g-partial",
            ],
            input=("".join(x + "\n" for x in KEYS)).encode(),
        )
        assert len(raw.splitlines()) == 1
        receipt(
            "coordinator SIGKILL after confirmed first row",
            exit=r.returncode,
            partial_rows=1,
            authority=src["name"],
        )
        reject(
            "retry over partial refused",
            "move",
            root,
            policy,
            "g-partial",
            reason="target already exists",
        )
        # Corrupt the staged generation after the real helper closes it.
        env = wrapper(
            base,
            """import os,sys,subprocess,pathlib
b=sys.stdin.buffer.read()
subprocess.run([os.environ['ACTUAL_HELPER'],*sys.argv[1:]],input=b,check=True)
if sys.argv[1]=='write':
    with (pathlib.Path(sys.argv[3])/'state.wal').open('r+b') as f:
        f.seek(-1,2); byte=f.read(1); f.seek(-1,2); f.write(bytes([byte[0]^1]))
""",
        )
        reject("damaged stage on reopen", "move", root, policy, "g-damaged", env=env)
        assert status(root) == src
    policy = contract(root, source, target, "g-initial")
    forward = json.loads(call("move", root, policy, "g-target").stdout)
    reject(
        source + " retired source session",
        "session",
        root,
        "g-initial",
        "--",
        "true",
        reason="retired generation",
    )
    job(root, "g-target", "edit")
    current = status(root)
    bad = contract(
        root, target, source, "g-target", [x for x in KEYS if x != b"post\0".hex()]
    )
    reject(
        source + " omitted live post-cutover key",
        "move",
        root,
        bad,
        "g-bad",
        reason="unlisted",
    )
    assert status(root) == current and not (root / "g-bad").exists()
    good = contract(root, target, source, "g-target")
    reverse = json.loads(call("move", root, good, "g-reverse").stdout)
    if source == "kevy":
        call("session", root, "g-reverse", "--", "kevy-business", "verify")
    else:
        job(root, "g-reverse", "check")
    receipt(
        "complete roundtrip",
        source=source,
        target=target,
        forward=forward,
        reverse=reverse,
    )


with tempfile.TemporaryDirectory() as temp:
    base = Path(temp)
    # SCAN can repeat a key. Exercise the actual collector with deterministic repeats.
    from migration import add

    states = {}
    add(states, b"", b"", None)
    add(states, b"", b"", None)
    assert states == {b"": (b"", None)}
    for name, rows in [
        ("conflicting repeated observation", [(b"", b"changed", None)]),
        ("oversized value", [(b"x", bytes(4097), None)]),
        ("aggregate byte budget", [(bytes([n]), bytes(4096), None) for n in range(17)]),
    ]:
        collected = states.copy()
        try:
            for row in rows:
                add(collected, *row)
        except ValueError as exc:
            receipt(name, detail=str(exc))
        else:
            raise RuntimeError("collector unexpectedly admitted " + name)
    for source, target in [("redis", "write"), ("valkey", "sync"), ("kevy", "write")]:
        test(source, target, base)
    other = base / "alternate-modes"
    other.mkdir()
    for source, target in [("redis", "sync"), ("valkey", "write"), ("kevy", "sync")]:
        test(source, target, other)
    root = base / "wrong"
    call("init", root, "redis")
    job(root, "g-initial", "wrongtype")
    reject(
        "non-string source",
        "move",
        root,
        contract(root, "redis", "write", "g-initial"),
        "g-no",
        reason="unsupported source type",
    )
    root = base / "expiry"
    call("init", root, "redis")
    code = "import os,redis,time;r=redis.Redis(unix_socket_path=os.environ['NAZO_SOCKET']);r.set(b'late',b'v',px=1800);r.set(b'empty',b'')"
    call("session", root, "g-initial", "--", PY, "-c", code)
    env = wrapper(
        base,
        """import sys,subprocess,os,time
b=sys.stdin.buffer.read()
if sys.argv[1]=='write':
    times=[int(line.split(b'\\t')[2]) for line in b.splitlines() if line.split(b'\\t')[2]!=b'-']
    assert len(times)==1
    time.sleep(max(0,times[0]/1000-time.time()+.03))
sys.exit(subprocess.run([os.environ['ACTUAL_HELPER'],*sys.argv[1:]],input=b).returncode)
""",
    )
    moved = json.loads(
        call(
            "move", root, contract(root, "redis", "sync", "g-initial"), "g-exp", env=env
        ).stdout
    )
    assert moved["captured"] == 2 and moved["verified"] == 1
    receipt("expires in transit", **moved)
    reject(
        "peer-to-peer unsupported",
        "move",
        base / "valkey",
        contract(base / "valkey", "valkey", "kevy", "g-reverse"),
        "g-invalid",
        reason="unsupported direction",
    )
    root = base / "ttl"
    call("init", root, "sync")
    job(root, "g-initial", "seed")
    reject(
        "finite TTL cannot migrate to Kevy",
        "move",
        root,
        contract(root, "sync", "kevy", "g-initial"),
        "g-no",
        reason="permanent bytes only",
    )
    root = base / "failed"
    call("init", root, "write")
    reject(
        "business session failed",
        "session",
        root,
        "g-initial",
        "--",
        "false",
        reason="business returned failure",
    )
    reject(
        "unresolved business mutations",
        "move",
        root,
        contract(root, "write", "redis", "g-initial"),
        "g-no",
        reason="unresolved",
    )
