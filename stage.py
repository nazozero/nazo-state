"""Stage a crates.io workspace from the original tagged sources and pinned DiskANN fork."""
from pathlib import Path
import shutil
import sys
import tomllib
import tomli_w

fork = Path(sys.argv[1])
parts = ["diskann-vector", "diskann-utils", "diskann", "diskann-inmem"]


def read(directory):
    return tomllib.loads((directory / "Cargo.toml").read_text())


def write(directory, manifest):
    (directory / "Cargo.toml").write_text(tomli_w.dumps(manifest))


root = read(Path("."))
ws = root["workspace"]
upstream = read(fork)["workspace"]
version = upstream["package"]["version"]
ws["members"] = ["crates/nazo-linux-io", "crates/nazo-state", *parts]
ws["package"]["publish"] = ["crates-io"]
ws["dependencies"]["nazo-linux-io"]["version"] = "=" + ws["package"]["version"]
for name in ("nazo-state", "nazo-regex"):
    del ws["dependencies"][name]
write(Path("."), root)


def registry_dependency(name, spec, prefix):
    if name in parts:
        spec.update(package="nazo-" + name, version="=" + version, path=prefix + name)
    elif name == "diskann-wide":
        spec.pop("path", None)
        spec["version"] = "=" + version


for name in parts:
    src, dst = fork / name, Path(name)
    shutil.copytree(src / "src", dst / "src")
    for notice in ("LICENSE.txt", "NOTICE.txt"):
        shutil.copyfile(fork / notice, dst / notice)
    crate = read(src)
    package = dict(upstream["package"])
    package.update({k: v for k, v in crate["package"].items() if not isinstance(v, dict)})
    package.update(name="nazo-" + name, repository="https://github.com/nazozero/DiskANN",
                   description=f"NazoState's fork of {name} for native Vector Sets (internal dependency).")
    # Ship the library only. DiskANN's benchmarks and optional spherical
    # quantizer are unrelated to NazoState's own Q8/BIN representations.
    features = crate.get("features", {})
    deps = {}
    for key, dep in crate["dependencies"].items():
        if name == "diskann-inmem" and dep.get("optional") and key != "tokio":
            continue
        if isinstance(dep, dict) and dep.get("workspace"):
            base = upstream["dependencies"][key]
            options = {"version": base} if isinstance(base, str) else dict(base)
            options.update({k: v for k, v in dep.items() if k != "workspace"})
        else:
            options = {"version": dep} if isinstance(dep, str) else dict(dep)
        if key == "diskann-linalg":
            options.pop("path")
        registry_dependency(key, options, "../")
        deps[key] = options
    if name == "diskann-inmem":
        del features["quantization"], features["integration-test"]
    lints = crate.get("lints", {})
    if lints.get("workspace"):
        lints = upstream["lints"]
    write(dst, {"package": package, "lib": {"name": name.replace("-", "_")},
                "dependencies": deps, "features": features, "lints": lints})

core = Path("crates/nazo-state")
manifest = read(core)
for key in ("diskann-wide", "diskann-inmem"):
    spec = manifest["dependencies"][key]
    assert spec.pop("git") == "https://github.com/nazozero/DiskANN"
    assert spec.pop("rev") == "9de63228d0ed8d179845908246c246773e953c19"
    registry_dependency(key, spec, "../../")
write(core, manifest)
for name in ("nazo-linux-io", "nazo-state"):
    shutil.copyfile("LICENSE", f"crates/{name}/LICENSE")
