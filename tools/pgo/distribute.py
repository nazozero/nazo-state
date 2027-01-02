"""Prepare and exercise the exact files shipped by a native release job."""
from contextlib import closing, contextmanager
from pathlib import Path
from threading import Timer
import os
import shlex
import shutil
import ssl
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile

if not __debug__:
    raise SystemExit("Acceptance checks require Python assertions. Disable optimization.")

from notices import ROOT, SERVER, generate

sys.path.insert(0, str(ROOT / "tools/redis_compat"))
from tls_transport import HOST, OK, Peer, authority, identity
from wire import Connection


@contextmanager
def connect(command, root, *args, tls=None):
    # The listener binds before recovery. The server prints its address once workers are ready.
    proc = subprocess.Popen([*command, f"{HOST}:0", *args], cwd=root, stdout=subprocess.PIPE)
    timeout = Timer(30, proc.kill)
    try:
        timeout.start()
        address = proc.stdout.readline()
        timeout.cancel()
        if not address:
            raise RuntimeError(f"startup failed ({proc.poll()})")
        port = int(address.rsplit(b":", 1)[1])
        with closing(Peer(port, tls) if tls else Connection(port)) as client:
            assert client.request("PING") == ["+", "PONG"]
            yield client
    finally:
        proc.stdout.close()
        if proc.poll() is None:
            proc.kill()
        proc.wait(timeout=15)


def verify(raw, unpacked, root, runner):
    assert raw.read_bytes() == unpacked.read_bytes()
    raw = [*runner, raw]
    unpacked = [*runner, unpacked]
    with connect(raw, root) as c:
        assert c.request("SET", "test", "memory") == OK
        assert c.request("GET", "test") == ["$", b"memory".hex()]
        assert c.request("ZADD", "z", 1, "a") == [":", "1"]
        assert c.request("ZRANGEBYSCORE", "z", 0, 3, "LIMIT", 1 << 32, 1) == ["*", []]
        assert c.request("ZINTERCARD", 1, "z", "LIMIT", 1 << 32) == [":", "1"]
        assert c.request("ZSCAN", "z", 1 << 32) == ["*", [["$", b"0".hex()], ["*", []]]]
        assert c.request("RPUSH", "l", "a") == [":", "1"]
        assert c.request("LMPOP", 1, "l", "LEFT", "COUNT", 1 << 32) == [
            "*", [["$", b"l".hex()], ["*", [["$", b"a".hex()]]]]
        ]
        assert c.request("ZPOPMIN", "z", 1 << 32) == ["*", [["$", b"a".hex()], ["$", b"1".hex()]]]
        assert c.request("XADD", "s", "MAXLEN", 1 << 32, "9007199254740993-1", "f", "v")[0] == "$"
        assert c.request("JSON.SET", "j", "$", '{"n":1}') == OK
        # Both stream IDs and module IDs must survive the RDB length encoding.
        for key in ("s", "j"):
            payload = c.request("DUMP", key)
            assert c.request("RESTORE", "copy", 0, bytes.fromhex(payload[1]), "REPLACE") == OK
            assert c.request("DUMP", "copy") == payload
        assert c.request("XGROUP", "CREATE", "s", "g", 0) == OK
        assert c.request("XAUTOCLAIM", "s", "g", "c", 0, "0-0", "COUNT", 1 << 32)[0] == "*"
        assert c.request("XCFGSET", "s", "IDMP-MAXSIZE", (1 << 32) + 1)[0] == "-"
    db = root / "db"
    with connect(raw, root, db) as c:
        assert c.request("SET", "test", "wal") == OK
        assert c.request("NZSYNC") == OK
    with connect(unpacked, root, db) as c:
        assert c.request("GET", "test") == ["$", b"wal".hex()]
    # Disk and tiered share a file format. Each process is killed after the
    # acknowledged write, before the next process reopens the same directory.
    values = root / "values"
    with connect(unpacked, root, values, "disk") as c:
        assert c.request("SET", "counter", "41") == OK
    with connect(unpacked, root, values, "tiered", "1mb") as c:
        assert c.request("INCR", "counter") == [":", "42"]
        assert c.request("MEMORY", "PURGE") == OK
        assert c.request("GET", "counter") == ["$", b"42".hex()]
    with connect(unpacked, root, values, "disk") as c:
        assert c.request("GET", "counter") == ["$", b"42".hex()]
    ca = authority(root)
    cert, key = identity(root, "node", HOST)
    ctx = ssl.create_default_context(cafile=ca)
    ctx.load_cert_chain(cert, key)
    with connect(unpacked, root, "--tls-cert-file", cert, "--tls-key-file", key,
                 "--tls-ca-cert-file", ca, tls=ctx):
        pass


def main(platform, target, binary):
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    dest = ROOT / "dist"
    dest.mkdir()
    windows = "windows" in target
    ext = ".exe" if windows else ""
    raw = dest / f"{SERVER}-{platform}{ext}"
    name = f"nazo-state-{version}-{platform}"
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        folder = root / name
        folder.mkdir()
        exe = folder / (SERVER + ext)
        shutil.copy2(binary, exe)
        shutil.copyfile(ROOT / "LICENSE", folder / "LICENSE")
        (folder / "THIRD_PARTY_NOTICES").write_bytes(generate(target, tls=True))
        if "-linux-musl" in target:
            elf = subprocess.check_output(["readelf", "-lWd", exe], text=True)
            assert "INTERP" not in elf and "NEEDED" not in elf, "musl server must be static"
        shutil.copy2(exe, raw)
        shutil.copyfile(folder / "THIRD_PARTY_NOTICES", dest / f"THIRD_PARTY_NOTICES-{platform}.txt")
        for doc in ("README.md", "README.zh-CN.md"):
            shutil.copyfile(ROOT / doc, folder / doc)
        check = root / "check"
        if windows:
            archive = dest / (name + ".zip")
            with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, strict_timestamps=False) as f:
                for item in sorted(folder.iterdir()):
                    f.write(item, item.relative_to(root))
            with zipfile.ZipFile(archive) as f:
                f.extractall(check)
        else:
            archive = shutil.make_archive(str(dest / name), "gztar", root, name)
            with tarfile.open(archive) as f:
                f.extractall(check, filter="data")
        for item in folder.iterdir():
            assert (check / name / item.name).read_bytes() == item.read_bytes()
        runner = os.getenv("CARGO_TARGET_" + target.upper().replace("-", "_") + "_RUNNER", "")
        verify(raw, check / name / exe.name, root, shlex.split(runner))
        print(f"{platform} passed archive, TCP, WAL restart, disk/tiered reopen and mTLS checks")


if __name__ == "__main__":
    raise SystemExit("Use release.py --distribute PLATFORM --target TARGET to build and verify a distribution.")
