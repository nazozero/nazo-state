"""Inputs for Linux preparation jobs and the complete service test matrix."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

from capabilities.run_capability_ci import (
    SERVICE, manifests, rust_channel, service_cases, verify_service_log,
)


ROOT = Path(__file__).resolve().parents[1]


def test_service(name, features):
    options = [] if name == "default" else ["--no-default-features"]
    if features:
        options.extend(["--features", ",".join(sorted(features))])
    command = ["cargo", "test", "-p", SERVICE, *options, "--locked", "--message-format=json",
               "--", "--test-threads=1"]
    directory = ROOT / "target/capability"
    directory.mkdir(parents=True, exist_ok=True)
    with (directory / "service.log").open("wb") as log, subprocess.Popen(
        command, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT
    ) as child:
        for line in child.stdout:
            log.write(line)
            sys.stdout.buffer.write(line)
    if child.returncode:
        raise SystemExit(child.returncode)
    verify_service_log(ROOT, directory, name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--services", action="store_true", help="also emit the service job inputs")
    group.add_argument("--test-service", metavar="CASE", help="test and verify one named service build")
    args = parser.parse_args()
    if args.test_service is None:
        print("channel=" + rust_channel(ROOT))
        if not args.services:
            return
    service = manifests(ROOT)[SERVICE]
    cases = service_cases(service)
    if args.services:
        print("services=" + json.dumps(list(cases)))
        print("glibc=" + ",".join(f for f in service["features"]["default"] if f != "server-jemalloc"))
    elif args.test_service in cases:
        test_service(args.test_service, cases[args.test_service])
    else:
        parser.error(f"unknown service case: {args.test_service!r}")


if __name__ == "__main__":
    main()
