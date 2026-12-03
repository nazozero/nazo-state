#!/usr/bin/env python3
"""Offline, single-owner String/TTL migration. Linux, private local filesystem."""

import argparse
import contextlib
import fcntl
import hashlib
import json
import os
import re
import shutil
import signal
import socket
import stat
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import redis
from redis.backoff import NoBackoff
from redis.retry import Retry

PROFILES = ("redis", "valkey", "kevy", "write", "sync")
NAZO = {"write", "sync"}
RELIABILITY = dict(
    redis="aof-always",
    valkey="aof-always",
    kevy="memory-clean-snapshot",
    write="write-final-barrier",
    sync="sync-before-publish",
)
FORMS = {
    "PING",
    "GET",
    "SET",
    "SET PXAT",
    "DEL",
    "MGET",
    "PTTL",
    "TTL",
    "PERSIST",
    "PEXPIREAT",
    "PIPELINE NONTRANSACTIONAL",
}
VERSIONS = {"redis": "8.12.0", "valkey": "9.2.1"}
BASELINE_ELF = "82554e1ccb7917bacac9db0ce4932814757972fc57b26718f42fdd291c7cf963"


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def json_unique(pairs):
    out = {}
    for key, val in pairs:
        require(key not in out, f"duplicate field: {key}")
        out[key] = val
    return out


def load(path):
    with path.open("rb") as f:
        raw = f.read(65537)
    require(len(raw) <= 65536, "input JSON limit")
    return json.loads(raw, object_pairs_hook=json_unique)


def syncdir(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def save_state(root, state):
    # The rename is the only publication point. Re-read status after an ambiguous error.
    with tempfile.NamedTemporaryFile(dir=root, delete=False, prefix=".state-") as f:
        f.write((json.dumps(state, sort_keys=True) + "\n").encode())
        f.flush()
        os.fsync(f.fileno())
    os.replace(f.name, root / "active.json")
    syncdir(root)


def filehash(path, sync=False):
    with path.open("rb") as f:
        value = hashlib.file_digest(f, "sha256").hexdigest()
        if sync:
            os.fsync(f.fileno())
        return value


def identity(folder, sync=False):
    # Bind complete closed contents: opening an empty directory must never silently
    # recreate a previously non-empty database. Exclude no engine files.
    require(folder.is_dir() and not folder.is_symlink(), "missing generation")
    h = hashlib.sha256()
    for p in sorted(folder.rglob("*")):
        mode = p.lstat().st_mode
        require(stat.S_ISREG(mode) or stat.S_ISDIR(mode), "unexpected generation entry")
        relative = os.fsencode(p.relative_to(folder))
        h.update(relative + b"\0")
        if stat.S_ISREG(mode):
            h.update(filehash(p, sync).encode())
        elif sync:
            syncdir(p)
        h.update(b"\0")
    if sync:
        syncdir(folder)
    return h.hexdigest()


@contextlib.contextmanager
def lease(root, create=False):
    require(
        root.is_dir()
        and not root.is_symlink()
        and root.stat().st_uid == os.geteuid()
        and root.stat().st_mode & 0o077 == 0,
        "workspace must be a private owner directory",
    )
    flags = os.O_RDWR | os.O_NOFOLLOW
    if create:
        flags |= os.O_EXCL | os.O_CREAT
    fd = os.open(root / "owner.lock", flags, 0o600)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield fd
    finally:
        os.close(fd)


def client(**address):
    return redis.Redis(
        **address, db=0, protocol=2, socket_timeout=5, retry=Retry(NoBackoff(), 0)
    )


@contextlib.contextmanager
def server(kind, directory, fd):
    with tempfile.TemporaryDirectory(prefix="nz-io-") as private:
        if kind in NAZO:
            require(
                {name for _, name in socket.if_nameindex()} == {"lo"},
                "Nazo business session requires a dedicated loopback-only network namespace",
            )
            binary = shutil.which("nazo-state-server")
            require(
                binary
                and filehash(Path(binary))
                == os.environ.get("NAZO_SERVICE_SHA256", BASELINE_ELF),
                "unqualified Nazo service ELF",
            )
            argv = [binary, "127.0.0.1:0", "16", str(directory), kind]
        else:
            binary = kind + "-server"
            version = subprocess.check_output([binary, "--version"], text=True)
            require(
                re.search(r"\bv=" + re.escape(VERSIONS[kind]) + r"(?:\s|$)", version),
                "server version mismatch",
            )
            sock = private + "/service.sock"
            argv = [
                binary,
                "--bind",
                "127.0.0.1",
                "--port",
                "0",
                "--unixsocket",
                sock,
                "--unixsocketperm",
                "700",
                "--dir",
                str(directory),
                "--databases",
                "1",
                "--appendonly",
                "yes",
                "--appendfsync",
                "always",
                "--aof-load-truncated",
                "no",
                "--save",
                "",
                "--auto-aof-rewrite-percentage",
                "0",
                "--logfile",
                "",
            ]
        proc = subprocess.Popen(
            argv,
            stdout=subprocess.PIPE if kind in NAZO else subprocess.DEVNULL,
            pass_fds=(fd,),
            start_new_session=True,
        )
        db = None
        try:
            if kind in NAZO:
                import select

                require(
                    select.select([proc.stdout], [], [], 10)[0],
                    "Nazo startup timed out",
                )
                endpoint = proc.stdout.readline().strip().decode()
                host, port = endpoint.split(":")
                require(host == "127.0.0.1", "unexpected listen address")
                db = client(host=host, port=int(port))
                env = {"NAZO_PORT": port}
            else:
                db = client(unix_socket_path=sock)
                env = {"NAZO_SOCKET": sock}
            for _ in range(500):
                require(proc.poll() is None, "server exited during startup")
                try:
                    if db.ping():
                        break
                except redis.ConnectionError:
                    time.sleep(0.01)
            else:
                raise ValueError("server failed readiness")
            yield db, env
            require(proc.poll() is None, "unexpected server exit")
            if kind in NAZO:
                # PING/response drains this control socket. Every business socket
                # must have closed before the final barrier may seal the session.
                require(db.ping(), "control connection failed")
                connections = [
                    fields
                    for line in Path("/proc/net/tcp").read_text().splitlines()[1:]
                    if (fields := line.split())
                    and int(fields[1].split(":")[1], 16) == int(port)
                    and fields[3] not in ("0A", "06")
                ]
                require(
                    len(connections) == 1 and connections[0][3] == "01",
                    "Nazo business connections have not drained",
                )
                require(
                    db.execute_command("NZSYNC") == b"OK", "terminal barrier failed"
                )
            else:
                require(len(db.client_list()) == 1, "undrained clients")
                require(
                    db.execute_command("WAITAOF", 1, 0, 5000) == [1, 0],
                    "local AOF barrier failed",
                )
                # A new maintenance connection need not own the business connection's
                # last offset. Orderly shutdown and fsync of the closed generation also apply.
        finally:
            if db:
                db.close()
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
                    raise ValueError("server did not close cleanly")
            if proc.stdout:
                proc.stdout.close()
        require(
            proc.returncode in ((-signal.SIGTERM,) if kind in NAZO else (0,)),
            "unclean server stop",
        )


def now():
    return time.time_ns() // 1_000_000


def encode(rows):
    return "".join(
        k.hex() + "\t" + v.hex() + "\t" + ("-" if t is None else str(t)) + "\n"
        for k, (v, t) in sorted(rows.items())
    ).encode()


def add(rows, k, v, t):
    require(len(k) <= 128 and len(v) <= 4096, "record size limit")
    require(t is None or 0 < t < 2**63, "deadline range")
    if k in rows:
        require(rows[k] == (v, t), "conflicting duplicate")
    else:
        rows[k] = v, t
        require(
            len(rows) <= 32
            and sum(len(key) + len(value) for key, (value, _) in rows.items()) <= 65536,
            "dataset budget",
        )


def helper(action, kind, path, data, fd):
    return subprocess.run(
        ["nazo-migrate-native", action, kind, str(path)],
        input=data,
        stdout=subprocess.PIPE,
        check=True,
        pass_fds=(fd,),
    ).stdout


def read_rows(kind, folder, domain, fd):
    rows = {}
    if kind in VERSIONS:
        with server(kind, folder, fd) as (db, _):
            require(db.dbsize() <= 32, "key count limit")
            for n, k in enumerate(db.scan_iter(count=32), 1):
                require(n <= 128 and len(k) <= 128, "scan input budget")
                typ = db.type(k)
                if typ == b"none":
                    continue
                require(typ == b"string", "unsupported source type")
                require(db.strlen(k) <= 4096, "value size limit")
                value = db.get(k)
                t = db.execute_command("PEXPIRETIME", k)
                if t == -2:
                    continue
                require(value is not None, "expiry crossed read")
                add(rows, k, value, None if t == -1 else t)
    else:
        keys = "".join(k.hex() + "\n" for k in sorted(domain)).encode()
        raw = helper("read", kind, folder, keys, fd)
        for line in raw.decode("ascii").splitlines():
            k, v, t = line.split("\t")
            add(rows, bytes.fromhex(k), bytes.fromhex(v), None if t == "-" else int(t))
    require(rows.keys() <= domain, "unlisted source key")
    return rows


def write_rows(kind, folder, rows, fd):
    if kind not in VERSIONS:
        helper("write", kind, folder, encode(rows), fd)
        return
    folder.mkdir()
    with server(kind, folder, fd) as (db, _):
        require(db.dbsize() == 0, "target is not empty")
        for key, (value, t) in rows.items():
            if t is None or t > now():
                require(db.set(key, value, pxat=t), "SET failed")


def policy(path, active):
    p = load(path)
    require(
        set(p)
        == {
            "source",
            "target",
            "generation",
            "commands",
            "client",
            "keys_hex",
            "source_ack",
            "required_ack",
        },
        "unknown or missing contract fields",
    )
    src, dst = p["source"], p["target"]
    require(
        (src, p["generation"]) == (active["kind"], active["name"]),
        "stale source identity",
    )
    require(dst in PROFILES and (src in NAZO) != (dst in NAZO), "unsupported direction")
    require(p["source_ack"] == RELIABILITY[src], "source reliability mismatch")
    require(p["required_ack"] == RELIABILITY[dst], "target reliability mismatch")
    forms = p["commands"]
    require(
        isinstance(forms, list)
        and forms
        and all(isinstance(x, str) and x in FORMS for x in forms),
        "unsupported client command, option, or transaction",
    )
    require(
        p["client"] in ("redis-py-6.4.0-resp2-db0-noauth", "rust-permanent-bytes"),
        "client profile",
    )
    require(
        (p["client"] == "rust-permanent-bytes") == ("kevy" in (src, dst)),
        "client contract mismatch",
    )
    if "kevy" in (src, dst):
        require(
            set(forms) <= {"GET", "SET", "DEL"}, "unsupported Kevy client operation"
        )
    keys = p["keys_hex"]
    require(isinstance(keys, list) and len(keys) <= 32, "key domain count")
    domain = set()
    for key in keys:
        require(
            isinstance(key, str)
            and re.fullmatch(r"(?:[\da-fA-F]{2}){0,128}", key, re.ASCII),
            "invalid hex key",
        )
        b = bytes.fromhex(key)
        require(b not in domain, "duplicate domain key")
        domain.add(b)
    return dst, domain


def compare(expected, actual, before, after):
    require(after >= before, "wall clock moved backwards")
    require(actual.keys() <= expected.keys(), "unexpected destination key")
    for k, row in expected.items():
        _, t = row
        if k in actual:
            require(
                actual[k] == row and (t is None or t > before),
                "mismatched value or deadline",
            )
        else:
            require(t is not None and t <= after, "missing live key")


def activity(root):
    a = load(root / "active.json")
    require(
        a["phase"] == "clean",
        "previous business session unresolved; preserve generation",
    )
    require(
        identity(root / a["name"]) == a["digest"], "closed generation identity mismatch"
    )
    return a


def move(root, path, name, fd):
    active = activity(root)
    dst, domain = policy(path, active)
    require(
        re.fullmatch(r"g-[a-zA-Z0-9_-]{1,60}", name), "generation name must be g-NAME"
    )
    dest = root / name
    require(
        not os.path.lexists(dest), "target already exists; choose a fresh generation"
    )
    # Offline opens may replay, repair an incomplete tail, or refresh engine housekeeping.
    # Only inspect a copy. The authoritative source stays byte-identical until publication.
    with tempfile.TemporaryDirectory(dir=root, prefix=".source-") as temp:
        source = Path(temp) / "copy"
        shutil.copytree(root / active["name"], source)
        rows = read_rows(active["kind"], source, domain, fd)
    if dst == "kevy":
        require(all(t is None for _, t in rows.values()), "Kevy permanent bytes only")
    write_rows(dst, dest, rows, fd)
    before = now()
    actual = read_rows(dst, dest, domain, fd)
    compare(rows, actual, before, now())
    digest = identity(dest, sync=True)
    receipt = dict(
        source=active["name"],
        source_digest=active["digest"],
        captured=len(rows),
        verified=len(actual),
        logical_sha256=hashlib.sha256(encode(actual)).hexdigest(),
    )
    save_state(
        root, dict(kind=dst, name=name, phase="clean", digest=digest, transfer=receipt)
    )
    return receipt


def business(root, argv, fd):
    a = activity(root)
    directory = root / a["name"]
    require(argv, "business command required")
    save_state(root, dict(a, phase="session-in-progress"))

    def execute(environment):
        child = subprocess.Popen(
            argv,
            env={**os.environ, **environment},
            start_new_session=True,
            pass_fds=(fd,),
        )
        require(
            child.wait() == 0,
            "business returned failure; outcome requires reconciliation",
        )
        try:
            os.killpg(child.pid, 0)
        except ProcessLookupError:
            return
        raise ValueError("business subprocesses still present")

    if a["kind"] == "kevy":
        with tempfile.TemporaryDirectory() as tmp:
            seal = Path(tmp) / "saved"
            execute({"NAZO_KEVY_DIR": str(directory), "NAZO_KEVY_SEAL": str(seal)})
            require(seal.is_file(), "embedded host did not save its clean snapshot")
    else:
        with server(a["kind"], directory, fd) as (_, env):
            execute(env)
    a["digest"] = identity(directory, sync=True)
    save_state(root, a)
    return {"sealed": a["name"], "digest": a["digest"]}


def main():
    os.umask(0o077)
    require(redis.__version__ == "6.4.0", "redis-py 6.4.0 required")
    cli = argparse.ArgumentParser(description=__doc__)
    groups = cli.add_subparsers(dest="op", required=True)
    for op in ("init", "take-docker", "status", "session", "move"):
        p = groups.add_parser(op)
        p.add_argument("root", type=Path)
        if op == "take-docker":
            p.add_argument("kind", choices=sorted(VERSIONS))
            p.add_argument("container")
            p.add_argument("contract", type=Path)
        if op == "init":
            p.add_argument("kind", choices=PROFILES)
        if op == "session":
            p.add_argument("expected_generation")
            p.add_argument("command", nargs=argparse.REMAINDER)
        if op == "move":
            p.add_argument("contract", type=Path)
            p.add_argument("new_generation")
    args = cli.parse_args()
    root = args.root.absolute()
    if args.op == "take-docker":
        from docker_source import intake

        _, domain = policy(args.contract, {"kind": args.kind, "name": "g-initial"})
        return intake(root, args.kind, args.container, domain)
    if args.op == "status":
        return load(root / "active.json")
    if args.op == "init":
        root.mkdir(mode=0o700)
        syncdir(root.parent)
    with lease(root, args.op == "init") as fd:
        if args.op == "init":
            path = root / "g-initial"
            write_rows(args.kind, path, {}, fd)
            state = dict(
                kind=args.kind,
                name=path.name,
                phase="clean",
                digest=identity(path, sync=True),
            )
            save_state(root, state)
            return state
        if args.op == "session":
            cmd = args.command
            require(
                load(root / "active.json")["name"] == args.expected_generation,
                "retired generation",
            )
            return business(root, cmd[1:] if cmd[:1] == ["--"] else cmd, fd)
        return move(root, args.contract, args.new_generation, fd)


if __name__ == "__main__":
    try:
        print(json.dumps(main(), sort_keys=True))
    except (
        ValueError,
        RuntimeError,
        KeyError,
        OSError,
        subprocess.SubprocessError,
        redis.RedisError,
    ) as err:
        print(
            json.dumps(
                {
                    "result": "refused-or-incomplete",
                    "reason": str(err),
                    "action": "inspect status; retain source and any unpublished generation",
                }
            ),
            file=sys.stderr,
        )
        sys.exit(1)
