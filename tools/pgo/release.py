"""Build the native Linux release without changing Cargo's default build."""
import argparse
from itertools import pairwise
import json
from collections import Counter
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory

from notices import package, server_features
from residency import MappingUnavailable, refine
from train import ROOT, StartupTimeout, smoke, train, train_layout

BIN = "nazo-state-server"
CARGO = ["cargo", "build", "--release", "--locked", "-p", BIN, "--bin", BIN]


def output(*args):
    return subprocess.check_output(args, text=True, cwd=ROOT)


def counts(path):
    # IR profiles need not instrument the entry edge. Maximum block count
    # estimates intensity without summing all the blocks in a long function.
    rows = output("llvm-profdata", "show", "--text", "--all-functions", "--counts", path).splitlines()
    result = Counter()
    for i, line in enumerate(rows):
        if line == "# Counter Values:":
            name = rows[i - 5].split(";")[-1]
            result[name] += max(map(int, rows[i + 1:i + 1 + int(rows[i - 1])]))
    if not any(result.values()):
        raise ValueError(f"Empty profile: {path}")
    return result


def addresses(binary):
    result = {}
    for line in output("llvm-nm", "--defined-only", "-S", binary).splitlines():
        parts = line.split()
        if len(parts) == 4 and parts[2] in ("t", "T") and int(parts[1], 16):
            result[parts[3]] = int(parts[0], 16)
    return result


def relink(work, first):
    # Keep point operations and startup together, then group shared writes
    # before the extra WAL paths. Bulk and infrequent operations follow.
    phases = ("point", "startup", "writers", "everysec", "hot", "common", "journal", "warm")
    profiles = {k: counts(work / (k + ".profraw")) for k in phases if k != "journal"}
    profiles["journal"] = counts(work / "write.profraw") + counts(work / "sync.profraw")
    ranks = []
    symbols = addresses(first)
    for name, addr in symbols.items():
        key = re.sub(r"\.llvm\.\d+$", "", name)
        for zone, phase in enumerate(phases):
            hits = profiles[phase][key]
            if hits > (profiles["startup"][key] if phase == "point" else 0):
                ranks.append((zone, -hits, addr, name))
                break
    zones = Counter(phases[r[0]] for r in ranks)
    if not all(zones[k] for k in phases):
        raise ValueError(f"Missing profile zone: {zones}")
    # An alias may occur in multiple zones. Only order each address once.
    names = {}
    for _, _, addr, name in sorted(ranks):
        names.setdefault(addr, name)
    with tarfile.open(work / "repro.tar") as archive:
        archive.extractall(work, filter="data")
    link_dir = work / "repro"
    response = (link_dir / "response.txt").read_text().splitlines()
    lines = [s for s in response if not s.startswith(("-o ", "--call-graph-profile-sort="))]
    (link_dir / "pass.rsp").write_text("\n".join(lines) + "\n")
    second = work / "optimized"
    ordering = link_dir / "temporary.order"

    def link(sequence):
        ordering.write_text("\n".join(sequence) + "\n")
        try:
            subprocess.run(["rust-lld", "-flavor", "gnu", "@pass.rsp",
                            "--symbol-ordering-file=temporary.order", "--warn-symbol-ordering",
                            "-o", "../optimized"], check=True, cwd=link_dir)
        finally:
            ordering.unlink(missing_ok=True)
        return second

    try:
        sequence = refine(work, symbols, names, link, addresses)
    except (MappingUnavailable, StartupTimeout, subprocess.TimeoutExpired) as err:
        print(f"Resident layout unavailable, using profile order: {err}", file=sys.stderr)
        sequence = list(names.values())
    link(sequence)
    actual = addresses(second)
    offsets = [actual[n] for n in sequence]
    if any(a >= b for a, b in pairwise(offsets)):
        raise ValueError("LLD did not preserve profile order")
    print(f"P2: {len(sequence)} distinct addresses verified, {dict(zones)}")
    return second


def build(work, target, simple, tls=False, *, entry=False):
    env = dict(os.environ, NAZO_DISABLE_LAYOUT_SCRIPT="1")
    command = CARGO + ["--target", target] + (["--features", "tls"] if tls else [])

    def compile_to(directory, flags):
        if entry:
            flags = [*flags, "--cfg=nazo_tls_entry"]
        dest = work / directory
        subprocess.run(command, cwd=ROOT, check=True,
                       env=dict(env, CARGO_TARGET_DIR=str(dest), CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags)))
        return dest / target / "release" / BIN

    generator = compile_to("instrument", [f"-Cprofile-generate={work}"])
    train(generator, work)
    profile = work / "train.profdata"
    subprocess.run(["llvm-profdata", "merge", f"-weighted-input=16,{work}/hot.profraw",
                    work / "common.profraw", work / "warm.profraw", work / "startup.profraw",
                    work / "write.profraw", work / "sync.profraw", "-o", profile], check=True)
    flags = [f"-Cprofile-use={profile}", "-Clink-arg=-Wl,--call-graph-profile-sort=cdsort"]
    if tuple(map(int, platform.libc_ver()[1].split(".")[:2])) >= (2, 36):
        flags.append("-Clink-arg=-Wl,-z,pack-relative-relocs")
    if not simple:
        flags.append(f"-Clink-arg=-Wl,--reproduce={work}/repro.tar")
    first = compile_to("use", flags)
    if not simple:
        try:
            train_layout(generator, work)
        except (StartupTimeout, subprocess.TimeoutExpired) as err:
            print(f"P2 training timed out, using P1: {err}", file=sys.stderr)
        else:
            try:
                return relink(work, first)
            except (OSError, ValueError, KeyError, subprocess.CalledProcessError,
                    tarfile.TarError) as err:
                print(f"P2 unavailable, using P1: {err}", file=sys.stderr)
    print("P1: profile-use")
    return first


def bundle(directory, target, official):
    entry = directory / BIN
    companion = directory / (BIN + "-tls")
    (directory / "plain" / BIN).replace(entry)
    (directory / "tls" / BIN).replace(companion)
    smoke(entry, directory)
    archive = package(entry, target, official, tls=True, bundled=True)
    companion.replace(official / companion.name)
    entry.replace(official / BIN)
    return archive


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
        messages = output(*CARGO, *features, "--target", target, "--message-format=json-render-diagnostics")
        artifacts = [json.loads(line) for line in messages.splitlines()]
        binary, = [Path(m["executable"]) for m in artifacts if m["reason"] == "compiler-artifact"
                   and m["target"]["name"] == BIN and m.get("executable")]
        if args.distribute:
            distribute(args.distribute, target, binary)
        else:
            print(package(binary, target, official, args.tls))
        return
    os.environ["PATH"] = str(tools) + os.pathsep + os.environ["PATH"]
    dest = official / BIN
    dest.parent.mkdir(parents=True, exist_ok=True)
    simple = args.p1 or not (tools / "llvm-nm").is_file()
    with TemporaryDirectory(dir=official) as tmp:
        staging = Path(tmp)
        variants = ("plain", "tls") if args.tls else ("plain",)
        if args.single_tls:
            variants = ("tls",)
        for variant in variants:
            directory = staging / variant
            directory.mkdir()
            with TemporaryDirectory(dir=directory) as scratch:
                work = Path(scratch)
                binary = build(work, target, simple, variant == "tls",
                               entry=args.tls and variant == "plain")
                smoke(binary, work)
                binary.replace(directory / BIN)
        if args.single_tls:
            binary = staging / "tls" / BIN
            if args.distribute:
                return distribute(args.distribute, target, binary)
            archive = package(binary, target, official, tls=True)
            binary.replace(dest)
        elif args.tls:
            archive = bundle(staging, target, official)
        else:
            binary = staging / "plain" / BIN
            archive = package(binary, target, official)
            binary.replace(dest)
    print(dest)
    print(archive)


if __name__ == "__main__":
    main()
