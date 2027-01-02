"""Stage both pub.dev packages with one release version and a standalone native build."""
from pathlib import Path
import os
import re
import shutil
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
RUNTIME = "nazo_state"
GENERATOR = "nazo_state_generator"


def stage(dest):
    cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    workspace = tomllib.loads(cargo)["workspace"]
    version = workspace["package"]["version"]
    if os.getenv("GITHUB_REF_TYPE") == "tag" and os.environ["GITHUB_REF_NAME"] != f"v{version}":
        raise SystemExit(f"Expected tag v{version}")

    # Use only tracked files. Neither a developer's target/ nor pub cache belongs in a release.
    paths = subprocess.check_output([
        "git", "ls-files", "-z", "--", f"packages/{RUNTIME}", f"packages/{GENERATOR}", "Cargo.lock",
        "crates/nazo-state/Cargo.toml", "crates/nazo-state/src", "crates/nazo-state/bindings",
        "crates/nazo-linux-io/Cargo.toml", "crates/nazo-linux-io/src",
    ], cwd=ROOT).decode().split("\0")
    dest.mkdir()
    native = dest / RUNTIME / "native"
    for path in filter(None, paths):
        source = Path(path)
        if source.name == ".gitignore":
            continue
        target = dest / source.relative_to("packages") if source.parts[0] == "packages" else native / source
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / source, target)

    # Retain the workspace's metadata, dependency pins, lints and release profile.
    # Cargo automatically includes the local path dependencies as members.
    shared = cargo[cargo.index("[workspace.package]"):]
    shared = re.sub(r"(?m)^nazo-regex = .*\n", "", shared)
    shared = shared.replace('readme = "README.md"', 'readme = "../README.md"')
    with (native / "Cargo.toml").open("a", encoding="utf-8", newline="\n") as manifest:
        manifest.write(f'\n[workspace]\nresolver = "{workspace["resolver"]}"\n\n{shared}')
    core = native / "crates/nazo-state/Cargo.toml"
    # The workspace's executable examples are not part of the library distribution.
    core.write_text(re.sub(r"(?ms)^\[\[example\]\]\n.*?(?=^\[|\Z)", "", core.read_text(encoding="utf-8")),
                    encoding="utf-8")
    lib = native / "src/lib.rs"
    lib.write_text(lib.read_text(encoding="utf-8").replace("../../../../crates/", "../crates/"),
                   encoding="utf-8")

    repo = workspace["package"]["repository"]
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    for name in (RUNTIME, GENERATOR):
        package = dest / name
        shutil.copyfile(ROOT / "LICENSE", package / "LICENSE")
        spec = package / "pubspec.yaml"
        data = spec.read_text(encoding="utf-8")
        if (f"name: {name}" not in data.splitlines() or data.count("publish_to: none") != 1
                or re.search(r"(?m)^version:", data)):
            raise SystemExit(f"Expected a private, unversioned {name} checkout")
        data = data.replace("publish_to: none", f"version: {version}")
        if name == GENERATOR:
            local = "nazo_state:\n    path: ../nazo_state"
            if local not in data:
                raise SystemExit("Expected a local runtime dev dependency")
            data = data.replace(local, f"nazo_state: ^{version}")
            # Test the exact runtime before it is available on pub.dev. Pub excludes
            # this local override from the uploaded archive.
            (package / "pubspec_overrides.yaml").write_text(
                "dependency_overrides:\n  nazo_state:\n    path: ../nazo_state\n", encoding="utf-8")
        spec.write_text(data, encoding="utf-8")
        (package / "CHANGELOG.md").write_text(
            f"## {version}\n\nSee the [NazoState v{version} release notes]({repo}/releases/tag/v{version}).\n",
            encoding="utf-8")

    readme = dest / RUNTIME / "README.md"
    text = readme.read_text(encoding="utf-8").replace("](../../", f"]({repo}/blob/{revision}/")
    text = text.replace("](../nazo_state_generator/", f"]({repo}/blob/{revision}/packages/nazo_state_generator/")
    readme.write_text(text, encoding="utf-8")


if __name__ == "__main__":
    stage(Path(sys.argv[1]))
