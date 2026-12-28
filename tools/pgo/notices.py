"""Collect the locked release's build and runtime notices for one release target."""
import argparse
from collections import defaultdict
import io
import json
from pathlib import Path
import re
import subprocess
import tarfile
import tomllib
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[2]
SERVER = "nazo-state-server"
NATIVE = ROOT / "crates/nazo-state/src/native"
# Exact expressions only. New combinations (especially AND) require review.
CHOICES = {
    "Apache-2.0": {"Apache-2.0", "Apache-2.0 OR MIT", "MIT OR Apache-2.0", "MIT/Apache-2.0",
                   "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT",
                   "BSD-2-Clause OR Apache-2.0 OR MIT", "Zlib OR Apache-2.0 OR MIT",
                   "MIT OR Apache-2.0 OR LGPL-2.1-or-later", "Apache-2.0 OR BSL-1.0",
                   "CC0-1.0 OR MIT-0 OR Apache-2.0", "Apache-2.0 OR ISC OR MIT"},
    "ISC AND Apache-2.0": {"ISC AND (Apache-2.0 OR ISC)"},
    "ISC AND Apache-2.0 AND MIT AND BSD-3-Clause": {
        "ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND "
        "(Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)"
    },
    "MIT": {"MIT", "Unlicense OR MIT"},
    "Apache-2.0 AND Unicode-3.0": {"(MIT OR Apache-2.0) AND Unicode-3.0"},
    **{x: {x} for x in ("ISC", "BSD-3-Clause", "Apache-2.0 WITH LLVM-exception", "0BSD", "BSL-1.0", "Zlib")},
}


def cargo(*args):
    return subprocess.check_output(["cargo", *args], cwd=ROOT, encoding="utf-8")


def packages(target, crate, features, edges):
    # Cargo tree selects just this binary's package, features and target, including
    # host build dependencies. Metadata supplies the local source paths.
    data = json.loads(cargo("metadata", "--format-version=1", "--locked", *features))
    index = {(p["name"], p["version"]): p for p in data["packages"]}
    if len(index) != len(data["packages"]):
        raise ValueError("ambiguous crate version from multiple sources")
    tree = cargo("tree", "--locked", "-p", crate, "--target", target,
                 "--edges", edges, "--prefix", "none", "--format", "{p}", *features)
    for name, version in sorted({tuple(line.split()[:2]) for line in tree.splitlines() if line}):
        p = index[name, version.removeprefix("v")]
        if p["id"] in data["workspace_members"]:
            if p["license"] != "Apache-2.0":
                raise ValueError(f"Review local license for {name}")
            continue
        yield p


def read(path):
    text = path.read_text(encoding="utf-8-sig").strip()
    if not text:
        raise ValueError(f"Empty notice: {path}")
    return text


def dependency(p):
    label = f"{p['name']}-{p['version']}"
    choice = next((x for x, expressions in CHOICES.items() if p["license"] in expressions), None)
    source = p["source"] or ""
    root = Path(p["manifest_path"]).parent
    if p["license"] == "MIT" and re.fullmatch(
            r"git\+https://github\.com/nazozero/DiskANN\?rev=([0-9a-f]{40})#\1", source):
        # DiskANN crates share the license and NSG attribution at the checkout root.
        files = [root.parent / "LICENSE.txt", root.parent / "NOTICE.txt"]
    elif choice and source.startswith("registry+https://github.com/rust-lang/crates.io-index"):
        files = sorted(f for f in root.rglob("*") if f.is_file() and
                       re.match(r"^(license|licence|copying|notice|copyright|third[-_]party)([._-]|$)", f.name, re.I))
    else:
        raise ValueError(f"Review {label}: {p['source']} {p['license']}")
    if not files and label in {"i_key_sort-0.10.3", "pagefind_stem-0.2.0"}:
        files = [Path(__file__).parent / "licenses" / (label + ".txt")]
    # These packages publish an Apache option but omit a separate license file.
    if not files and label not in {"geo-0.33.1", "i_overlay-4.5.2", "rstar-0.12.2",
                                    "r-efi-5.3.0", "r-efi-7.2.0"}:
        raise ValueError(f"Missing upstream notice files for {label}")
    texts = [read(f) for f in files]
    if "Apache-2.0" in choice:
        texts.append(read(ROOT / "LICENSE"))
    required = {"MIT": "permission is hereby granted", "BSL-1.0": "boost software license",
                "0BSD": "permission to use", "Zlib": "as-is",
                "Apache-2.0 WITH LLVM-exception": "llvm exceptions",
                "Apache-2.0 AND Unicode-3.0": "unicode license"}
    if choice in required and not any(required[choice] in t.lower() for t in texts):
        raise ValueError(f"Missing {choice} license text for {label}")
    return f"{label} ({choice})", texts


def collect(packages):
    sections = defaultdict(set)
    for package in packages:
        name, texts = dependency(package)
        for text in texts:
            sections[text].add(name)
    if not sections:
        raise ValueError("Empty dependency graph")
    return sections


def source_notice(file, marker):
    comment = read(NATIVE / file).split("/*", 1)[1].split("*/", 1)[0]
    if marker not in comment or "Copyright" not in comment:
        raise ValueError(f"Review {file} attribution")
    return re.sub(r"^ *\* ?", "", comment, flags=re.M).strip()


def server_features(target, tls):
    # Build and attribution must resolve the same features. Only DiskANN requires 64 bits.
    flags = []
    features = []
    if target.startswith(("armv7-unknown-linux-", "i686-unknown-linux-")):
        flags.append("--no-default-features")
        manifest = tomllib.loads((ROOT / "crates" / SERVER / "Cargo.toml").read_text())
        features = manifest["features"]["default"]
        features.remove("vector")
        features.remove("search")
    if tls:
        features.append("tls")
    if features:
        flags.extend(["--features", ",".join(f"{SERVER}/{name}" for name in features)])
    return flags


def search_notices(sections):
    for name, file in [
        ("Friso vocabulary", "search/text/chinese/LICENSE"),
        ("TongWen character mappings", "search/text/chinese/LICENSE-TONGWEN"),
        ("Snowball runtime and algorithms (including pagefind_stem)", "search/text/snowball/LICENSE"),
        ("Boost.Geometry", "search/geometry/LICENSE-BOOST"),
    ]:
        sections[read(NATIVE / file)].add(name)
    winding = read(NATIVE / "search/geometry/winding.rs").splitlines()
    attribution = "\n".join(x[3:] for x in winding if x.startswith("// "))
    if "Copyright (c)" not in attribution:
        raise ValueError("Missing Boost.Geometry attribution")
    sections[attribution].add("Boost.Geometry")


def generate(target, tls=False):
    features = server_features(target, tls)
    sections = collect(packages(target, SERVER, features, "normal,build"))
    if "-linux-musl" in target:
        sections[read(Path(__file__).with_name("LICENSE-musl"))].add("musl libc")
    search_notices(sections)
    sections[source_notice("suggest/fold.rs", "UNICODE LICENSE")].add("Unicode case folding")
    sections[source_notice("number/fpconv.rs", "Boost Software License")].add("fpconv")
    variant = "TLS" if tls else "default"
    return render(sections, "server", target, variant)


def browser(search=False):
    targets = ("wasm32-unknown-unknown", "wasm64-unknown-unknown")
    features = ["persistence", "timeseries", "probabilistic"]
    if search:
        features.append("search")
    flags = ["--no-default-features", "--features", ",".join(f"nazo-state/{f}" for f in features)]
    # The browser example also links the package's JS dev dependencies.
    crates = {p["id"]: p for target in targets for p in packages(
        target, "nazo-state", flags, "normal,build,dev")}
    sections = collect(crates.values())
    if search:
        search_notices(sections)
    sections[source_notice("number/fpconv.rs", "Boost Software License")].add("fpconv")
    return render(sections, "browser", ", ".join(targets), ",".join(features))


def render(sections, product, target, variant):
    result = [f"NazoState {product} | {target}\nThird-party notices for the {variant} build, including build tools.\n"
              "Crate labels indicate the license selected for distribution. Additional upstream texts are retained."]
    for text, names in sections.items():
        result.append("\n".join(sorted(names)) + "\n\n" + text)
    return ("\n\n" + "-" * 72 + "\n\n").join(result).encode() + b"\n"


def package(binary, target, output, tls=False, *, bundled=False):
    output.mkdir(parents=True, exist_ok=True)
    name = f"{SERVER}-{'tls-' if tls else ''}{target}.tar.gz"
    executable = SERVER + (".exe" if "windows" in target else "")
    files = {"LICENSE": (ROOT / "LICENSE").read_bytes(), "THIRD_PARTY_NOTICES": generate(target, tls)}
    with TemporaryDirectory(dir=output) as tmp:
        path = Path(tmp) / name
        with tarfile.open(path, "w:gz") as archive:
            entries = [executable]
            if bundled:
                entries.append(f"{executable}-tls")
            for entry in entries:
                source = binary if entry == executable else binary.parent / entry
                info = tarfile.TarInfo(entry)
                info.size = source.stat().st_size
                info.mode = 0o755
                with source.open("rb") as stream:
                    archive.addfile(info, stream)
            for entry, data in files.items():
                info = tarfile.TarInfo(entry)
                info.size = len(data)
                archive.addfile(info, io.BytesIO(data))
        path.replace(output / name)
    return output / name


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("target")
    parser.add_argument("binary", type=Path, nargs="?")
    parser.add_argument("--tls", action="store_true")
    parser.add_argument("--search", action="store_true")
    args = parser.parse_args()
    if args.target == "browser":
        (ROOT / "target/web/THIRD_PARTY_NOTICES").write_bytes(browser(args.search))
    elif args.binary:
        print(package(args.binary, args.target, ROOT / "target/official", args.tls))
    else:
        print(f"{args.target}: {len(generate(args.target, args.tls))} notice bytes")
