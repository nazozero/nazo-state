"""Exercise a single long-lived TCP process and verify acknowledged data after SIGKILL."""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import random
import sys
import tempfile
import time

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("repo", type=Path)
    p.add_argument("server", type=Path)
    p.add_argument("device", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("mode", choices=["memory", "write", "sync"])
    p.add_argument("--seconds", type=int, default=1800)
    p.add_argument("--period", type=float, default=0.5)
    args = p.parse_args()
    sys.path.insert(0, str(args.repo / "research/encoded-engine/tcp"))
    from churn import metric, service, step, take, verify
    keys = [i.to_bytes(4,"big") + bytes([i % 251]) * (i % 41) for i in range(1024)]
    model = {}
    rng = random.Random(133)
    sentinel = b"naturally-expiring-marker"
    elapsed = 0
    epoch = 0
    args.output.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=args.device) as temp:
        directory = Path(temp)/"db"
        with (args.output/(args.mode+".csv")).open("w") as output, service(args.server, directory, args.mode) as (process, sock, wire):
            rows = csv.writer(output, lineterminator="\n")
            rows.writerow(["epoch","elapsed_s","pid","commands","live_keys","live_bytes","pss_kib","rss_high_kib","fds","threads","directory_bytes"])
            start = time.monotonic()
            while elapsed < args.seconds:
                tick = time.monotonic()
                if epoch:
                    take(sock, wire, [([b"GET", sentinel], None)])
                # Refresh a short independent deadline every epoch; observe actual expiry at the next one.
                take(sock, wire, [([b"PSETEX",sentinel,b"5",b"marker"],b"OK")])
                for _ in range(16):
                    take(sock,wire,[step(rng,keys,model) for _ in range(64)])
                if args.mode != "memory" and epoch % 8 == 0:
                    take(sock,wire,[([b"NZSYNC"],b"OK"),([b"NZCHECKPOINT"],b"OK")])
                take(sock,wire,[step(rng,keys,model) for _ in range(64)])
                verify(sock,wire,keys,model)
                elapsed = time.monotonic()-start
                pid = process.pid
                rows.writerow([epoch,round(elapsed,6),pid,1088,len(model),sum(len(v) for v,_ in model.values()),
                               metric(pid,'smaps_rollup','Pss:'),metric(pid,'status','VmHWM:'),
                               len(list(Path(f'/proc/{pid}/fd').iterdir())),len(list(Path(f'/proc/{pid}/task').iterdir())),
                               sum(p.stat().st_size for p in directory.glob('*') if p.is_file())])
                output.flush()
                epoch += 1
                remaining = args.period-(time.monotonic()-tick)
                if remaining > 0:
                    time.sleep(remaining)
            verify(sock,wire,keys,model)
        if args.mode != "memory":
            with service(args.server,directory,args.mode) as (_,sock,wire):
                verify(sock,wire,keys,model)
                take(sock,wire,[([b"GET",sentinel],None)])
        result = {"mode":args.mode, "seconds":elapsed,"epochs":epoch,"data_commands":epoch*1088,
                  "natural_expiry_verified":epoch-1,"final_reopen":args.mode!="memory",
                  "process":pid,"affinity":sorted(os.sched_getaffinity(0)),
                  "server_sha256":hashlib.sha256(args.server.read_bytes()).hexdigest()}
        (args.output/(args.mode+".json")).write_text(json.dumps(result,indent=2)+"\n")
        print(result)

if __name__ == '__main__':
    main()
