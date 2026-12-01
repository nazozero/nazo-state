#!/usr/bin/env python3
"""Long fixed-work replication for low-arity service CPU with single-key sentinels."""
import argparse
import contextlib
import hashlib
import json
import os
from pathlib import Path
import socket
import sys
from service import templates, groups, exchange, run_case


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("base", "candidate", "harness", "out"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--rounds", type=int, default=6)
    parser.add_argument("--ops", type=int, default=262144)
    parser.add_argument("--server-core", type=int, default=5)
    parser.add_argument("--client-core", type=int, default=6)
    parser.add_argument("--same-only", action="store_true", help="run the repeated 63-key diagnostic only")
    a = parser.parse_args()
    sys.path.insert(0, str(Path(a.harness).resolve()))
    from server_harness import server, frame
    os.sched_setaffinity(0, {a.client_core})
    arms = {"baseline": str(Path(a.base).resolve()), "dynamic": str(Path(a.candidate).resolve())}
    cases = ("same_x63",) if a.same_only else ("get1", "exists1", "two", "eight")
    batched = {case: groups(templates(frame, case), 32) for case in cases}
    with Path(a.out).open("x") as out:
        def emit(d):
            print(json.dumps(d, separators=(",", ":")), file=out, flush=True)
        emit({"record": "long_panel", "case_order": cases, "args": vars(a),
              "binary_sha256": {arm:hashlib.sha256(Path(file).read_bytes()).hexdigest() for arm,file in arms.items()}})
        for rnd in range(a.rounds):
            sequence = cases[rnd % len(cases):] + cases[:rnd % len(cases)]
            for imode, mode in enumerate(("memory", "sync")):
                order = ("baseline", "dynamic") if (rnd + imode) % 2 == 0 else ("dynamic", "baseline")
                for arm in order:
                    with contextlib.ExitStack() as stack:
                        addr, srv = stack.enter_context(server("nazo", arms[arm], a.server_core, sync=mode=="sync"))
                        sock = stack.enter_context(socket.create_connection(addr,8))
                        sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
                        inp = stack.enter_context(sock.makefile("rb"))
                        for n in range(0,128,2):
                            exchange(sock,inp,(frame(b"SET", f"k{n:03d}".encode(), b"v"), b"+OK\r\n"))
                        for case in sequence:
                            for _ in range(2):
                                for cmd in batched[case]:
                                    exchange(sock, inp, cmd)
                            data = run_case(sock, inp, batched[case], a.ops, 32, srv.pid, False)
                            emit({"record":"timed", "round":rnd+1, "arm":arm, "mode":mode, "case":case, **data})


if __name__ == "__main__":
    main()
