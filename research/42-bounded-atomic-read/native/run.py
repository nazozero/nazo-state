"""Run paired measurements in two builds on one Linux guest CPU."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

def fingerprint(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def p10_control(root, temp, harness, dynamic_name):
    """Install the exact P10 memory method into a private copy of the candidate."""
    control = temp / "control"
    control.mkdir()
    for name in ("Cargo.toml","Cargo.lock","README.md"):
        shutil.copyfile(root/name,control/name)
    shutil.copytree(root/"src",control/"src")
    patch = (source / "p10-core.patch").read_text().split("diff --git a/src/store.rs b/src/store.rs\n")[1]
    added = "\n".join(line[1:] for line in patch.splitlines() if line.startswith("+") and not line.startswith("+++"))+"\n"
    assert added.count("pub fn read_many<") == 1
    added = added.replace("pub fn read_many<","pub fn static_read_many<").replace("store.read_many([&1]","store.static_read_many([&1]")
    store = control/"src/store.rs"
    marker = "    /// Hash and route a stable query once"
    code = store.read_text()
    assert code.count(marker) == 1
    store.write_text(code.replace(marker, added+marker))
    subprocess.run(["git","apply",str(source/"p10-harness.patch")],cwd=harness,check=True)
    main=harness/"src/main.rs"
    main.write_text(main.read_text().replace(".read_many(",f".{dynamic_name}("))
    return control

p = argparse.ArgumentParser()
p.add_argument("--crate", type=Path, required=True)
p.add_argument("--output", type=Path, required=True)
p.add_argument("--cpu", type=int, default=3)
p.add_argument("--rounds", type=int, default=6)
p.add_argument("--with-p10", action="store_true")
p.add_argument("--dynamic-name", choices=("read_many","read_many_dyn"), default="read_many")
a = p.parse_args()
source = Path(__file__).resolve().parent
a.output.mkdir(parents=True, exist_ok=True)
root = a.crate.resolve()
with tempfile.TemporaryDirectory() as tmp:
    temp = Path(tmp)
    work = temp / "harness"
    (work / "src").mkdir(parents=True)
    shutil.copyfile(source / "main.rs", work / "src/main.rs")
    crate = p10_control(root,temp,work,a.dynamic_name) if a.with_p10 else root
    (work / "Cargo.toml").write_text((source / "Cargo.toml.in").read_text().replace("@ROOT@", json.dumps(str(crate))))
    shutil.copyfile(crate / "Cargo.lock", work / "Cargo.lock")
    env = dict(os.environ, RUSTUP_TOOLCHAIN="1.100.0")
    env.setdefault("CARGO_TARGET_DIR", str(work / "target"))
    target = Path(env["CARGO_TARGET_DIR"]).resolve()
    env["CARGO_TARGET_DIR"] = str(target)
    stamp = {
        "logical_cpu": a.cpu,
        "rustc": subprocess.check_output(["rustc","-Vv"], text=True,env=env),
        "harness_sha256": fingerprint(work/"src/main.rs"),
        "store_sha256": fingerprint(root/"src/store.rs"),
    }
    if a.with_p10:
        stamp["p10_core_patch_sha256"] = fingerprint(source/"p10-core.patch")
        stamp["store_with_p10_sha256"] = fingerprint(crate/"src/store.rs")
    if not stamp["rustc"].startswith("rustc 1.100.0 "):
        raise RuntimeError(stamp["rustc"])
    for alloc in (False, True):
        build = ["cargo", "build", "--offline", "--release"]
        if alloc:
            build.extend(["--features", "count-alloc"])
        subprocess.run(build, cwd=work, check=True, env=env)
        binary = target / "release/f82-native-reads"
        phase = "allocation" if alloc else "timing"
        stamp[phase+"_elf_sha256"] = fingerprint(binary)
        with (a.output/(phase+".jsonl")).open("w") as f:
            for r in range(1 if alloc else a.rounds):
                subprocess.run(["taskset","-c",str(a.cpu),str(binary),str(r)], stdout=f, check=True, env=env)
                f.flush()
    (a.output/"identity.json").write_text(json.dumps(stamp,indent=2)+"\n")
