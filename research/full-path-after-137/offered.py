"""Repeat the 4 KiB GET and SETEX arrival-rate experiment against two fresh baseline processes."""
import argparse
from contextlib import contextmanager
import hashlib
import itertools
import json
import os
from pathlib import Path
import random
import socket
import subprocess
import sys
import tempfile
import time


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def cpu_mask(cores):
    return ",".join(map(str, cores))


def build_client(repo, build, rate):
    driver = repo / "research/command-panel-267/driver/paced.rs"
    original = driver.read_bytes()
    marker = b")*2500)"
    assert original.count(marker) == 1
    source = original.replace(marker, f")*{1_000_000_000 // rate})".encode())
    (build / "src").mkdir()
    (build / "src/main.rs").write_bytes(source)
    (build / "Cargo.toml").write_text(
        '[package]\nname="offered"\nversion="0.0.0"\nedition="2024"\n'
        '[dependencies]\nhdrhistogram={version="=7.6.0",default-features=false}\n'
        'libc="=0.2.191"\nserde_json="1"\n'
    )
    (build / "Cargo.lock").write_bytes((repo / "acceptance/Cargo.lock").read_bytes())
    subprocess.run(["cargo", "build", "--release", "--manifest-path", build / "Cargo.toml"], check=True)
    return build / "target/release/offered", {
        "driver": digest(driver),
        "compiled_source": hashlib.sha256(source).hexdigest(),
    }


@contextmanager
def server(binary, cores):
    with socket.socket() as available:
        available.bind(("127.0.0.1", 0))
        port = available.getsockname()[1]
    address = ("127.0.0.1", port)
    endpoint = f"127.0.0.1:{port}"
    process = subprocess.Popen(
        ["taskset", "-c", cpu_mask(cores), binary, endpoint, "64"],
        stdout=subprocess.DEVNULL,
    )
    try:
        start = time.monotonic()
        while True:
            try:
                sock = socket.create_connection(address, 2)
                break
            except OSError:
                if process.poll() is not None or time.monotonic() - start > 15:
                    raise
                time.sleep(0.01)
        with sock, sock.makefile("rb") as reader:
            sock.settimeout(20)
            yield endpoint, sock, reader
    finally:
        process.kill()
        process.wait()


def window(client, binary, server_cpus, client_cpus, verb, seed, corpus, keys, values, updated):
    from churn import frame, reply

    with server(binary, server_cpus) as (endpoint, sock, reader):
        def pipeline(commands):
            sock.sendall(b"".join(frame(args) for args in commands))
            return [reply(reader) for _ in commands]

        for i in range(0, len(keys), 16):
            pairs = zip(keys[i:i + 16], values[i:i + 16])
            assert pipeline([[b"SET", key, value] for key, value in pairs]) == [b"OK"] * 16

        row = json.loads(subprocess.check_output(
            [client, endpoint, verb, "4096", str(seed), cpu_mask(client_cpus), corpus, "16"],
            timeout=45, text=True,
        ))
        for i in range(0, len(keys), 16):
            batch = keys[i:i + 16]
            stored = pipeline([[b"GET", key] for key in batch])
            ttl = pipeline([[b"PTTL", key] for key in batch])
            if verb == "GET":
                assert stored == values[i:i + 16] and ttl == [-1] * len(batch)
            else:
                assert stored == [updated] * len(batch) and all(0 < t <= 300000 for t in ttl)
        assert row["ops"] == 131072
        return row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--rate", type=int, choices=(100000, 200000, 400000), default=400000)
    args = parser.parse_args()
    repo = Path(__file__).resolve().parents[2]
    sys.path.insert(0, str(repo / "research/encoded-engine/tcp"))
    available = sorted(os.sched_getaffinity(0))
    if len(available) < 8:
        raise ValueError("The historical 4+4 CPU allocation requires eight logical CPUs")
    server_cpus, client_cpus = available[:4], available[4:8]
    bins = {"A": args.baseline.resolve(), "AA": args.baseline.resolve(), "C": args.candidate.resolve()}
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        build = Path(tmp)
        client, identity = build_client(repo, build, args.rate)
        identity.update(
            baseline=digest(bins["A"]), candidate=digest(bins["C"]), client=digest(client),
            rate=args.rate, server_cpus=server_cpus, client_cpus=client_cpus,
            rustc=subprocess.check_output(["rustc", "-Vv"], text=True),
        )
        (out / "identity.json").write_text(json.dumps(identity, indent=2))
        (out / "Cargo.lock").write_bytes((build / "Cargo.lock").read_bytes())
        keys = [b"k:%012d" % i for i in range(1024)]
        with (out / "windows.jsonl").open("w", buffering=1) as dest:
            for rnd, order in enumerate(itertools.permutations(bins), 1):
                seed = 99191 + rnd
                rng = random.Random(seed)
                values = [b"0" + rng.randbytes(4095) for _ in keys]
                updated = b"1" + rng.randbytes(4095)
                corpus = build / "values"
                corpus.write_bytes(b"".join(values) + updated)
                verbs = ("GET", "SETEX") if rnd % 2 else ("SETEX", "GET")
                for verb in verbs:
                    for pos, arm in enumerate(order, 1):
                        row = window(client, bins[arm], server_cpus, client_cpus, verb, seed,
                                     corpus, keys, values, updated)
                        row.update(round=rnd, arm=arm, position=pos, command=verb, verified_keys=len(keys))
                        print(json.dumps(row), file=dest)


if __name__ == "__main__":
    main()
