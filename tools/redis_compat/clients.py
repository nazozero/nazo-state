"""Exercise real redis-py/NazoAuth and node-redis clients on both standalone endpoints."""
import argparse
import hashlib
import json
import os
import re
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
    parser.add_argument("--rust-contracts", action="store_true")
    a = parser.parse_args()
    source = scripts(a.nazoauth)
    with reference(a, "distribution") as rp, tempfile.TemporaryDirectory() as tmp, running(
            [a.candidate, "127.0.0.1:0", "128"], Path(tmp)) as np:
        cases = [row for v in (2, 3) for row in compare(rp, np, source, v)]
        rust={}
        if a.rust_contracts:
            for name,port in (("reference",rp),("candidate",np)):
                log=a.output.with_name(a.output.stem+"-"+name+"-fred.log")
                with log.open("w") as output:
                    env={**os.environ,"VALKEY_URL":f"redis://127.0.0.1:{port}","CI":"1"}
                    proc=subprocess.run(["cargo","test","-p","nazo-valkey","--locked","--no-fail-fast"],
                        cwd=a.nazoauth,env=env,stdout=output,stderr=subprocess.STDOUT,timeout=900)
                counts=re.findall(r"test result: (\w+)\. (\d+) passed; (\d+) failed",log.read_text())
                rust[name]={"exit":proc.returncode,"passed":sum(int(r[1]) for r in counts),
                            "failed":sum(int(r[2]) for r in counts),"log":log.name}
        node = {}
        for name, port in (("reference", rp), ("candidate", np)):
            proc = subprocess.run(["node", Path(__file__).parent / "clients/node.cjs", str(port)],
                                  capture_output=True, timeout=30, text=True)
            node[name] = {"exit":proc.returncode, "stdout":proc.stdout, "stderr":proc.stderr}
    evidence = {"redis_py":redis.__version__, "nazoauth_commit":subprocess.check_output(
        ["git","-C",a.nazoauth,"rev-parse","HEAD"],text=True).strip(), "scripts":{
        name:hashlib.sha1(text.encode()).hexdigest() for name,text in source.items()}, "redis_py_cases":cases,
        "node_redis":node,"fred_application_tests":rust}
    a.output.write_text(json.dumps(evidence, indent=2)+"\n")
    matched = sum(r["equal"] for r in cases)
    print(f"NazoAuth {matched}/{len(cases)}, node-redis exits {[v['exit'] for v in node.values()]}")
    return len(source)==6 and matched==len(cases) and all(r["exit"]==0 for r in node.values()) and all(r["exit"]==0 for r in rust.values())


if __name__ == "__main__":
    raise SystemExit(0 if main() else 1)
