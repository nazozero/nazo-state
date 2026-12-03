"""Exercise first enrollment of two existing official containers, retaining their named volumes."""

import json
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path

from docker_source import IMAGES, docker

tool = Path(__file__).resolve().parents[1] / "migration.py"


def cli(*args, success=True):
    r = subprocess.run(
        [sys.executable, tool, *map(str, args)], text=True, capture_output=True
    )
    if (r.returncode == 0) != success:
        raise RuntimeError((args, r.stdout, r.stderr))
    return r


with tempfile.TemporaryDirectory() as temp:
    for kind in ("redis", "valkey"):
        name = "nz-intake-test-" + uuid.uuid4().hex
        vol = name + "-data"
        docker("volume", "create", vol)
        try:
            cid = docker(
                "run",
                "-d",
                "--rm",
                "--name",
                name,
                "--network",
                "none",
                "--mount",
                f"type=volume,src={vol},dst=/data",
                "--entrypoint",
                "/usr/local/bin/" + kind + "-server",
                IMAGES[kind],
                "--appendonly",
                "yes",
                "--appendfsync",
                "always",
                "--databases",
                "1",
            )
            for _ in range(100):
                if (
                    subprocess.run(
                        ["docker", "exec", cid, kind + "-cli", "PING"],
                        capture_output=True,
                    ).returncode
                    == 0
                ):
                    break
                time.sleep(0.05)

            def query(*args):
                return docker("exec", cid, kind + "-cli", *args)

            assert (
                query(
                    "SET",
                    "customer-key",
                    "previous-bytes",
                    "PXAT",
                    str(int(time.time() * 1000) + 600000),
                )
                == "OK"
            )
            p = dict(
                source=kind,
                target="write",
                generation="g-initial",
                client="redis-py-6.4.0-resp2-db0-noauth",
                keys_hex=[],
                commands=["SET", "GET"],
                source_ack="aof-always",
                required_ack="write-final-barrier",
            )
            policy = Path(temp) / "policy"
            policy.write_text(json.dumps(p))
            root = Path(temp) / kind
            failed = cli("take-docker", root, kind, cid, policy, success=False)
            assert (
                "unlisted live source key" in failed.stderr
                and query("PING") == "PONG"
                and not root.exists()
            ), failed.stderr
            print(
                json.dumps(
                    dict(
                        control="incomplete live enrollment",
                        engine=kind,
                        source_running=True,
                        reason=failed.stderr.strip(),
                    )
                ),
                flush=True,
            )
            p["keys_hex"] = [b"customer-key".hex()]
            policy.write_text(json.dumps(p))
            state = json.loads(cli("take-docker", root, kind, cid, policy).stdout)
            assert state["phase"] == "clean" and state["volume"] == vol
            assert not docker("ps", "-aq", "--filter", "id=" + cid)
            receipt = json.loads(cli("move", root, policy, "g-cut").stdout)
            assert receipt["verified"] == 1
            print(
                json.dumps(
                    dict(
                        control="existing live source intake and migration",
                        engine=kind,
                        source_retired=True,
                        original_volume_retained=bool(docker("volume", "inspect", vol)),
                        verified=1,
                    )
                ),
                flush=True,
            )
        finally:
            if docker("ps", "-aq", "--filter", "name=^/" + name + "$"):
                docker("rm", "-f", name)
            docker("volume", "rm", vol)
