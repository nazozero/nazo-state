#!/usr/bin/env python3
"""Freeze actual unmodified default release binaries and linked public drivers."""
import hashlib, json, os, pathlib, re, shutil, subprocess as sp, sys

P = pathlib.Path
source, output, target, role = map(P, sys.argv[1:])
source, output, target = source.resolve(), output.resolve(), target.resolve()
role = str(role)
harness = P(__file__).resolve().parent
embedded = harness.parents[2] / "research/pr158-session-a/resume-20261213/embedded-sampled.rs"
output.mkdir(parents=True, exist_ok=False)
manifest = {"role": role, "complete": False, "source": {}, "artifacts": {}, "binaries": {}}

def run(args, **kw):
    return sp.check_output(args, text=True, cwd=source, **kw).strip()

def digest(path):
    return hashlib.sha256(P(path).read_bytes()).hexdigest()

def record(path):
    return {"sha256": digest(path), "bytes": P(path).stat().st_size}

def binary(name, path):
    dst = output / name
    shutil.copy2(path, dst)
    assert dst.read_bytes()[:4] == b"\x7fELF"
    note = run(["readelf", "-n", str(dst)])
    manifest["binaries"][name] = {**record(dst), "build_id": re.findall(r"Build ID: (\w+)", note)}

try:
    assert not run(["git", "status", "--porcelain", "--untracked-files=no"]), "dirty source"
    forbidden = {k: v for k, v in os.environ.items() if v and
                 (k.startswith("CARGO_PROFILE_") or k in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER"))}
    assert not forbidden, f"unexpected build overrides: {list(forbidden)}"
    manifest["source"] = {"commit": run(["git", "rev-parse", "HEAD"]),
                          "src_tree": run(["git", "rev-parse", "HEAD:src"]),
                          "crates_tree": run(["git", "rev-parse", "HEAD:crates"]),
                          "cargo_lock": record(source / "Cargo.lock"),
                          "cargo_toml": record(source / "Cargo.toml")}
    manifest["rustc"] = run(["rustc", "-vV"])
    manifest["cargo"] = run(["cargo", "-V"])
    assert "rustc 1.100.0 " in manifest["rustc"]
    manifest["builder"] = {"uname": run(["uname", "-a"]), "meminfo": P("/proc/meminfo").read_text(),
                           "cpus": sorted(os.sched_getaffinity(0)), "swaps": P("/proc/swaps").read_text()}
    env = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS="1", CARGO_INCREMENTAL="0")
    cmd = ["cargo", "build", "--locked", "--release", "-p", "nazo-state-server", "--bin", "nazo-state-server", "--message-format=json", "-vv"]
    manifest["command"] = cmd
    with (output / "cargo.jsonl").open("w") as out, (output / "build.log").open("w") as err:
        rc = sp.run(["/usr/bin/time", "-v", "-o", str(output / "build-resources.txt"), *cmd], cwd=source, env=env, stdout=out, stderr=err).returncode
    manifest["build_exit"] = rc
    # Preserve real products before parsing receipts or compiling drivers.
    # A controller failure must not throw away a successful default build.
    server_path = target / "release/nazo-state-server"
    if server_path.is_file(): binary("server", server_path)
    assert rc == 0, f"default release failed: {rc}"
    artifacts = []
    other_lines = []
    for line in (output / "cargo.jsonl").read_text().splitlines():
        try:
            row = json.loads(line)
        except json.JSONDecodeError:
            # -vv also forwards build-script stdout. Retain it in cargo.jsonl.
            other_lines.append(line)
            continue
        if row.get("reason") == "compiler-artifact": artifacts.append(row)
    manifest["non_json_stdout_lines"] = len(other_lines)
    assert any(row.get("executable") == str(server_path) for row in artifacts)
    inputs = output / "link-inputs"
    inputs.mkdir()
    for row in artifacts:
        for path in row["filenames"]:
            if path.endswith((".rlib", ".so")):
                path = P(path)
                shutil.copy2(path, inputs / path.name)
    manifest["retained_link_inputs"] = {p.name: record(p) for p in inputs.iterdir()}
    libraries = {}
    for row in artifacts:
        name = row["target"]["name"]
        paths = [P(p) for p in row["filenames"] if p.endswith(".rlib")]
        if paths: libraries[name] = paths[0]
        if name in ("nazo_state", "nazo_state_server"):
            key = name + "-" + ",".join(row["target"]["kind"])
            manifest["artifacts"][key] = {k: row[k] for k in ("package_id", "profile", "features", "fresh", "filenames")}
            assert row["profile"]["opt_level"] == "3" and not row["profile"]["test"]
            assert row["fresh"] is False
    commands = []
    log = re.sub(r"\x1b\[[0-9;]*[A-Za-z]", "", (output / "build.log").read_text())
    for line in log.splitlines():
        if "Running `" in line and any(f"--crate-name {name} " in line for name in ("nazo_state", "nazo_state_server")):
            commands.append(line)
    manifest["actual_rustc_commands"] = commands
    assert any("-C lto=thin" in c and "--crate-type lib" not in c for c in commands)
    assert all("-C codegen-units=1" in c and "-C opt-level=3" in c and "-C debuginfo=1" in c for c in commands)
    servers = [row["executable"] for row in artifacts if row["target"]["name"] == "nazo-state-server" and row.get("executable")]
    assert len(servers) == 1
    binary("server", servers[0])
    deps = sorted({str(P(p).parent) for row in artifacts for p in row["filenames"]})
    base = ["rustc", "--edition=2024", "-C", "opt-level=3", "-C", "codegen-units=1", "-C", "lto=thin", "-C", "debuginfo=1"]
    links = []
    for path in deps: links.extend(["-L", "dependency=" + path])
    for mode in ("native", "commands"):
        if role == "main" and mode == "commands": continue
        dst = output / ("embedded-" + mode)
        cmd = base + [str(embedded), *links, "--extern", "nazo_state=" + str(libraries["nazo_state"])]
        if mode == "native": cmd += ["--cfg", "native_only"]
        else: cmd += ["--extern", "nazo_state_server=" + str(libraries["nazo_state_server"])]
        cmd += ["-o", str(dst)]
        with (output / (mode + "-link.log")).open("w") as log:
            sp.run(cmd, cwd=source, stdout=log, stderr=log, check=True)
        manifest.setdefault("driver_commands", {})[mode] = cmd
        manifest["binaries"][dst.name] = record(dst)
    client = output / "tcp-client"
    sp.run(base + [str(harness / "tcp_client.rs"), "-o", str(client)], check=True, cwd=source)
    manifest["binaries"][client.name] = record(client)
    manifest["harness"] = {p.name: record(p) for p in (harness / "build.py", embedded, harness / "tcp_client.rs")}
    manifest["measurement_driver"] = {"source_sha256": digest(embedded),
                                      "reason": "Directly linked sampled complete API operations; no batch P99 division.",
                                      "commands": manifest["driver_commands"]}
    manifest["complete"] = True
except BaseException as error:
    manifest["error"] = repr(error)
    raise
finally:
    (output / "manifest.json").write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n")
    print(json.dumps({k: manifest[k] for k in ("role", "source", "complete", "binaries")}))
