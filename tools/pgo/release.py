"""Package native xtask builds or standard Cargo builds for other targets."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory

from notices import ROOT, SERVER, package, server_features


def output(*args):
    return subprocess.check_output(args, text=True, cwd=ROOT)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", default=os.environ.get("CARGO_BUILD_TARGET"))
    parser.add_argument("--p1", action="store_true", help="Skip ordering and relinking")
    parser.add_argument("--tls", action="store_true", help="Build the optional AWS-LC transport")
    parser.add_argument("--single-tls", action="store_true", help="Ship TLS in one standalone executable")
    parser.add_argument("--distribute", metavar="PLATFORM", help="Build and verify the public single-file TLS distribution")
    args = parser.parse_args()
    if args.distribute:
        args.single_tls = True
    if args.single_tls:
        args.tls = True
    host = re.search(r"^host: (.+)$", output("rustc", "-vV"), re.M)[1]
    target = args.target or host
    if args.distribute:
        platforms = json.loads((ROOT / "tools/pgo/platforms.json").read_text())
        if not any(p["platform"] == args.distribute and p["target"] == target for p in platforms):
            parser.error("distribution platform and Rust target do not match")
        from distribute import main as distribute
    tools = Path(output("rustc", "--print", "sysroot").strip()) / "lib/rustlib" / host / "bin"
    custom = ["RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_TARGET_" + target.upper().replace("-", "_") + "_LINKER"]
    official = ROOT / "target/official"
    if args.tls:
        official /= "single-tls" if args.single_tls else "tls"
    if (target != host or host != "x86_64-unknown-linux-gnu" or any(os.getenv(k) for k in custom)
            or not all((tools / k).is_file() for k in ("rust-lld", "llvm-profdata"))):
        print("Standard Cargo fallback (no native PGO)", file=sys.stderr)
        # Use the actual Cargo artifact even with a custom target directory.
        features = server_features(target, args.tls)
        messages = output("cargo", "build", "--release", "--locked", "-p", SERVER, "--bin", SERVER,
                          *features, "--target", target, "--message-format=json-render-diagnostics")
        artifacts = [json.loads(line) for line in messages.splitlines()]
        binary, = [Path(m["executable"]) for m in artifacts if m["reason"] == "compiler-artifact"
                   and m["target"]["name"] == SERVER and m.get("executable")]
        if args.distribute:
            distribute(args.distribute, target, binary)
        else:
            print(package(binary, target, official, args.tls))
        return
    official.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=official) as tmp:
        staging = Path(tmp)
        command = ["cargo", "xtask", "pgo", "--out-dir", tmp]
        if args.p1:
            command.append("--p1")
        if args.tls:
            command.append("--single-tls" if args.single_tls else "--tls")
        subprocess.run(command, cwd=ROOT, check=True)
        binary = staging / SERVER
        if args.distribute:
            return distribute(args.distribute, target, binary)
        bundled = args.tls and not args.single_tls
        archive = package(binary, target, official, tls=args.tls, bundled=bundled)
        if bundled:
            companion = staging / (SERVER + "-tls")
            companion.replace(official / companion.name)
        binary.replace(official / SERVER)
    print(official / SERVER)
    print(archive)


if __name__ == "__main__":
    main()
