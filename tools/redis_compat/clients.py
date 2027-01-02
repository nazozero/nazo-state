"""Exercise real redis-py and node-redis clients on both standalone endpoints."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

import redis
from servers import reference, running


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("redis-server", "modules", "candidate", "output"):
        parser.add_argument("--" + arg, required=True, type=lambda arg:Path(arg).resolve())
    a = parser.parse_args()
    with reference(a, "distribution") as rp, tempfile.TemporaryDirectory() as tmp, running(
            [a.candidate, "127.0.0.1:0", "128"], Path(tmp)) as np:
        cases = []
        for protocol in (2, 3):
            for role, port in (("reference", rp), ("candidate", np)):
                with redis.Redis(port=port, protocol=protocol, db=1) as client:
                    key = b"binary\0" + bytes([protocol])
                    assert client.set(key, b"first")
                    assert client.get(key) == b"first"
                    assert client.pipeline().set(key, b"second").get(key).execute() == [True, b"second"]
                    assert client.mget([key, key + b":missing"]) == [b"second", None]
                    cases.append({"role": role, "protocol": protocol})
        node = {}
        for name, port in (("reference", rp), ("candidate", np)):
            proc = subprocess.run(["node", Path(__file__).parent / "clients/node.cjs", str(port)],
                                  capture_output=True, timeout=30, text=True)
            node[name] = {"exit":proc.returncode, "stdout":proc.stdout, "stderr":proc.stderr}
    evidence = {"redis_py": redis.__version__, "redis_py_cases": cases, "node_redis": node}
    a.output.write_text(json.dumps(evidence, indent=2)+"\n")
    print(f"redis-py {len(cases)} cases, node-redis exits {[v['exit'] for v in node.values()]}")
    return all(r["exit"] == 0 for r in node.values())


if __name__ == "__main__":
    raise SystemExit(0 if main() else 1)
