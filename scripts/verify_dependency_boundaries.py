"""Check local Cargo dependency direction and direct memory backend imports."""
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
packages = json.loads(subprocess.check_output([
    "cargo", "metadata", "--offline", "--locked", "--format-version", "1",
    "--all-features", "--no-deps"], cwd=ROOT))["packages"]
workspace = {p["name"]: p for p in packages}
core = workspace["nazo-state"]
errors = []


def closure(graph, start):
    seen = set()
    pending = [start]
    while pending:
        item = pending.pop()
        if item not in seen:
            seen.add(item)
            pending.extend(graph.get(item, []))
    return seen


edges = {name: [dep["name"] for dep in p["dependencies"]]
         for name, p in workspace.items()}
if "nazo-state-server" in closure(edges, core["name"]):
    errors.append("storage core depends on the server")
features = closure(core["features"], "default")
if features & {"persistence", "sharded-bytes"}:
    errors.append("default storage features enable persistence")
for dep in core["dependencies"]:
    alias = dep["rename"] or dep["name"]
    if dep["name"] in {"rtrb", "crc32fast", "nazo-shard-journal", "nazo-shard-persistence"}:
        if not dep["optional"] or {"dep:" + alias, alias} & features:
            errors.append(f"default storage pulls in {alias}")

core_src = Path(core["manifest_path"]).parent / "src"
for path in core_src.rglob("*.rs"):
    if re.search(r"\bnazo_state_server\b", path.read_text(encoding="utf8")):
        errors.append(f"{path.relative_to(ROOT)}: server reference in storage core")

memory = core_src / "byte_memory"
server = Path(workspace["nazo-state-server"]["manifest_path"]).parent / "src"
snapshot_gate = re.search(r'#\[cfg\(feature = "sharded-bytes"\)\]\s*pub\(crate\) mod snapshot;',
                          (memory / "mod.rs").read_text(encoding="utf8"))
forbidden = re.compile(
    r"\b(?:nazo_shard_journal|nazo_shard_persistence|rtrb|crc32fast|PersistentStore|"
    r"DurableStore|CommitPort|Committer|OrderedBatch|AppendFsync|PublishFirstStore|"
    r"DurablePreparedRead|WritePreparedRead|WriteStore|WrittenPrefix|Journal|Durability)\b|"
    r"::\s*(?:durable|commit|journal|persistence|sharded_bytes)\b|"
    r"\b(?:durable|commit|journal|persistence|sharded_bytes)\s*::|"
    r"\buse\s+[^;]*?\b(?:durable|commit|journal|persistence|sharded_bytes)\b")
for path in [server / "memory.rs", *memory.rglob("*.rs"), *(server / "memory").rglob("*.rs")]:
    code = path.read_text(encoding="utf8")
    if path == memory / "snapshot.rs" and snapshot_gate:
        code = code.replace("use nazo_shard_journal::{ShardState, SnapshotRow as Row};", "", 1)
    code = re.sub(r"//[^\n]*", "", code)
    for match in forbidden.finditer(code):
        line = code.count("\n", 0, match.start()) + 1
        errors.append(f"{path.relative_to(ROOT)}:{line}: persistence in Memory: {match[0]}")
if errors:
    raise SystemExit("\n".join(errors))
print("Dependency boundaries passed")
