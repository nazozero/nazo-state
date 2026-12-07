"""Exercise both byte WAL versions as real independent server processes."""
import argparse
import hashlib
import itertools
import json
import random
import tempfile
from pathlib import Path

from churn import service, step, take, verify


def run(main, candidate, scratch):
    receipts = []
    modes = ("write", "sync")
    for first, second in ((main, candidate), (candidate, main)):
        for initial, reopened, checkpoint in itertools.product(modes, modes, (False, True)):
            with tempfile.TemporaryDirectory(dir=scratch) as work:
                directory = Path(work) / "db"
                keys = [b"", b"a\x00b", b"long" * 1_024] + [
                    number.to_bytes(2, "big") for number in range(61)
                ]
                model = {}
                rng = random.Random(702113)
                large = bytes(range(256)) * 2_048
                with service(first, directory, initial) as (_, sock, reader):
                    take(sock, reader, [step(rng, keys, model) for _ in range(128)])
                    if checkpoint:
                        take(sock, reader, [([b"NZCHECKPOINT"], b"OK")])
                    take(sock, reader, [step(rng, keys, model) for _ in range(64)])
                    take(sock, reader, [([b"SET", keys[2], large], b"OK"),
                                        ([b"PSETEX", keys[0], b"3600000", b""], b"OK"),
                                        ([b"NZSYNC"], b"OK")])
                    model[keys[2]] = large, False
                    model[keys[0]] = b"", True
                with service(second, directory, reopened) as (_, sock, reader):
                    verify(sock, reader, keys, model)
                    take(sock, reader, [step(rng, keys, model) for _ in range(128)])
                    take(sock, reader, [([b"NZSYNC"], b"OK")])
                with service(first, directory, initial) as (_, sock, reader):
                    verify(sock, reader, keys, model)
            receipts.append(dict(writer="main" if first == main else "candidate",
                                 initial=initial, reopened=reopened, checkpoint=checkpoint))
    return receipts


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for argument in ("main", "candidate", "scratch", "output"):
        parser.add_argument(argument, type=Path)
    args = parser.parse_args()
    paths = {k: getattr(args, k).resolve() for k in ("main", "candidate")}
    result = {"executables": {k: hashlib.sha256(p.read_bytes()).hexdigest() for k, p in paths.items()},
              "passed": run(**paths, scratch=args.scratch)}
    args.output.write_text(json.dumps(result, indent=2) + "\n")
