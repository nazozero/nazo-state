"""Exercise real redis-py/NazoAuth and node-redis clients on both standalone endpoints."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

import redis
from matrix import reference, running
from nazoauth import compare, scripts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("redis-server", "modules", "candidate", "nazoauth", "output"):
        parser.add_argument("--" + arg, required=True, type=lambda arg:Path(arg).resolve())
    a = parser.parse_args()
    source = scripts(a.nazoauth)
    with reference(a, "distribution") as rp, tempfile.TemporaryDirectory() as tmp, running(
            [a.candidate, "127.0.0.1:0", "16"], Path(tmp)) as np:
        cases = [row for v in (2, 3) for row in compare(rp, np, source, v)]
        node = {}
        for name, port in (("reference", rp), ("candidate", np)):
            proc = subprocess.run(["node", Path(__file__).parent / "clients/node.cjs", str(port)],
                                  capture_output=True, timeout=30, text=True)
            node[name] = {"exit":proc.returncode, "stdout":proc.stdout, "stderr":proc.stderr}
    evidence = {"redis_py":redis.__version__, "nazoauth_commit":subprocess.check_output(
        ["git","-C",a.nazoauth,"rev-parse","HEAD"],text=True).strip(), "scripts":{
        name:hashlib.sha1(text.encode()).hexdigest() for name,text in source.items()}, "redis_py_cases":cases,
        "node_redis":node}
    a.output.write_text(json.dumps(evidence, indent=2)+"\n")
    matched = sum(r["equal"] for r in cases)
    print(f"NazoAuth {matched}/{len(cases)}, node-redis exits {[v['exit'] for v in node.values()]}")
    return len(source)==6 and matched==len(cases) and all(r["exit"]==0 for r in node.values())


if __name__ == "__main__":
    raise SystemExit(0 if main() else 1)
