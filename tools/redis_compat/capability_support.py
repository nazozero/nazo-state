"""Shared checks for full and reduced server builds."""
from contextlib import contextmanager
import hashlib
import json
import subprocess

from wire import recording


@contextmanager
def capability_report(output, report):
    try:
        with recording() as requests:
            report["observations"] = requests
            yield
        report["complete"] = True
    except BaseException as error:
        report["failure"] = {"type": type(error).__name__, "message": str(error)}
        raise
    finally:
        (output / "report.json").write_text(json.dumps(report, indent=2) + "\n")


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def require(actual, expected, context):
    if actual != expected:
        raise AssertionError((context, "expected", expected, "actual", actual))
    return actual


def rejected(reply, context, text=None):
    if reply[0] != "-" or text is not None and text not in reply[1]:
        raise AssertionError((context, "expected an error", text, reply))
    return reply


def bulk(reply):
    if reply[0] != "$" or reply[1] is None:
        raise AssertionError(("expected bulk bytes", reply))
    return bytes.fromhex(reply[1])


def info_text(reply):
    """INFO is bulk text in RESP2, and txt:-tagged verbatim text in RESP3."""
    if reply[0] == "$":
        return bulk(reply)
    if reply[0] == "=" and reply[1] is not None:
        value = bytes.fromhex(reply[1])
        if value.startswith(b"txt:"):
            return value[4:]
    raise AssertionError(("expected INFO text", reply))


def command(binary, native, mode, rdb):
    args = [str(binary), "127.0.0.1:0", "8"]
    if native is not None:
        args += [str(native), "--appendfsync", {"write":"no", "sync":"always"}[mode]]
    return args + ["--dir", str(rdb.parent), "--dbfilename", rdb.name]


def native_images(probe, native, keys, directory, label):
    args = [str(probe), str(native), *keys]
    receipt = directory / f"{label}.command.json"
    receipt.write_text(json.dumps({"command": args, "complete": False}, indent=2) + "\n")
    run = subprocess.run(args, capture_output=True, timeout=10)
    (directory / f"{label}.stdout.json").write_bytes(run.stdout)
    (directory / f"{label}.stderr.log").write_bytes(run.stderr)
    receipt.write_text(json.dumps({"command": args, "complete": True,
                                   "exit_code": run.returncode}, indent=2) + "\n")
    if run.returncode != 0:
        raise AssertionError(("native image probe failed", args, run.returncode, run.stderr))
    value = json.loads(run.stdout)
    rows = value["rows"]
    require([row["key_hex"] for row in rows], [key.encode().hex() for key in keys],
            "native probe observed every requested key in order")
    return {key: {name: field for name, field in row.items() if name != "key_hex"}
            for key, row in zip(keys, rows)}


def failed_memory_import(args, directory, expected):
    """Require the reduced build to reject an unsupported RDB before readiness."""
    directory.mkdir()
    with (directory / "stdout.bin").open("wb") as out, (directory / "server.log").open("wb") as log:
        try:
            process = subprocess.run(args, cwd=directory, stdout=out, stderr=log, timeout=10)
        except subprocess.TimeoutExpired as exc:
            raise AssertionError("reduced Memory startup did not reject the RDB") from exc
    stdout = (directory / "stdout.bin").read_bytes()
    stderr = (directory / "server.log").read_bytes()
    if process.returncode == 0 or stdout or expected not in stderr:
        raise AssertionError(("RDB startup must fail before readiness", process.returncode, stdout, stderr))
    return {"command": args, "exit_code": process.returncode,
            "stdout_hex": stdout.hex(), "stderr_hex": stderr.hex()}
