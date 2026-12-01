#!/usr/bin/env python3
"""Underfilled durable image with a good queried key must never answer the request."""
import argparse
import json
import os
import pathlib
import signal
import subprocess
import tempfile
import time
from panel import child, read_reply


def main():
    p = argparse.ArgumentParser()
    p.add_argument("binary"); p.add_argument("store"); p.add_argument("out")
    a = p.parse_args()
    with open(a.out, "x") as out:
        for engine in ["nazo", "kevy"]:
            with tempfile.TemporaryDirectory(dir=a.store) as path:
                with child([a.binary,"seed",engine,path,"8","0","false","0"]) as seed:
                    ack = read_reply(seed)
                    seed.kill()
                    assert seed.wait() == -signal.SIGKILL
                    assert time.time_ns()//1_000_000 < ack["short_ms"]
                time.sleep(max(0, (ack["short_ms"]+25)/1000-time.time()))
                # Open can recover this internally valid state. Service expects sixteen
                # keys, including a cold key numbered eight never committed to this image.
                cmd = [a.binary,"serve",engine,path,"16","0","false",str(ack["long_ms"])]
                res=subprocess.run(cmd,input=b"GET 3\n",capture_output=True,timeout=20)
                text = res.stderr.decode()
                assert res.returncode and not res.stdout and "oracle value mismatch, key 8" in text
                print(json.dumps({"engine":engine,"seed_keys":8,"service_keys":16,
                                  "query":3,"missing_key":8,"returncode":res.returncode,
                                  "response_bytes":len(res.stdout),"stderr_terminal":text.splitlines()[-1],
                                  "affinity":sorted(os.sched_getaffinity(0))}),file=out,flush=True)


if __name__ == "__main__":
    main()
