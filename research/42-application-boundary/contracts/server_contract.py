"""Exercise stock command-line clients on private Unix sockets; no timing."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import time


COMMANDS = [
    "SET a hello",
    "LPUSH l item",
    "MGET a absent l a",
    "MULTI",
    "SET before one",
    "INCR l",
    "SET after two",
    "EXEC",
    "MGET before after",
]


def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def run(kind, server, cli, version):
    with tempfile.TemporaryDirectory(prefix="nazo42-", dir="/tmp") as tmp:
        socket = str(Path(tmp) / "kv.sock")
        server_command = [
            str(server), "--port", "0", "--unixsocket", socket,
            "--unixsocketperm", "700", "--dir", tmp, "--save", "",
            "--appendonly", "no",
        ]
        info = subprocess.check_output([str(server), "--version"], text=True).strip()
        assert f"v={version}" in info, info
        identity = {
            "server": info,
            "client": subprocess.check_output([str(cli), "--version"], text=True).strip(),
            "server_sha256": sha(server), "client_sha256": sha(cli),
            "server_config": {"port": 0, "unixsocketperm": "700", "save": "", "appendonly": "no"},
        }
        log = Path(tmp) / "startup.log"
        with log.open("wb") as sink, subprocess.Popen(
            server_command, stdout=sink, stderr=subprocess.STDOUT,
        ) as process:
            try:
                client = [str(cli), "-s", socket, "--json", "-2"]
                for attempt in range(150):
                    if process.poll() is not None:
                        messages = log.read_text().splitlines()
                        socket_errors = [line for line in messages
                                         if "socket" in line.lower() and "permitted" in line.lower()]
                        if socket_errors:
                            return identity | {"status": "blocked_before_ready",
                                               "process_returncode": process.returncode,
                                               "error": socket_errors[-1], "commands_executed": 0}
                        raise RuntimeError(f"{kind} failed to start: {messages[-3:]}")
                    if Path(socket).exists():
                        ping = subprocess.run(client + ["PING"], capture_output=True, text=True, timeout=2)
                        if ping.stdout.strip() == '"PONG"':
                            break
                    time.sleep(0.02)
                else:
                    raise RuntimeError(f"{kind} readiness check failed")
                checked = subprocess.run(client, input="\n".join(COMMANDS) + "\n",
                                         capture_output=True, text=True, timeout=10, check=True)
                lines = checked.stdout.strip().splitlines()
                if len(lines) != len(COMMANDS):
                    raise ValueError((lines, checked.stderr))
                assert [json.loads(v) for v in lines[:7]] == [
                    "OK", 1, ["hello", None, None, "hello"], "OK", "QUEUED", "QUEUED", "QUEUED",
                ], lines
                # The stock CLI emits RESP errors in its extended JSON representation.
                # Normalize the error marker only to verify its position in the EXEC reply.
                err = 'WRONGTYPE Operation against a key holding the wrong kind of value'
                exec_reply = lines[7].replace('error:"' + err + '"', '"' + err + '"')
                assert json.loads(exec_reply) == ["OK", err, "OK"], lines
                assert json.loads(lines[8]) == ["one", "two"], lines
            finally:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
        return identity | {"commands": COMMANDS, "stock_cli_replies": lines, "status": "passed"}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--redis-dir", type=Path, required=True)
    parser.add_argument("--valkey-dir", type=Path, required=True)
    args = parser.parse_args()
    out = {}
    for name, folder, version in [("redis", args.redis_dir, "8.12.0"),
                                  ("valkey", args.valkey_dir, "9.2.1")]:
        out[name] = run(name, folder.resolve() / (name + "-server"),
                        folder.resolve() / (name + "-cli"), version)
    print(json.dumps(out, indent=2))
    if any(row["status"] != "passed" for row in out.values()):
        raise SystemExit(2)
