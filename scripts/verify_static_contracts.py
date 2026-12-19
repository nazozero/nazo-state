"""Check versioned files and nonignored additions, including unstaged removals."""
import hashlib
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = re.compile(
    r"^(?:research|wlab|bench-results|benchmark-results|native-results|receipts|target|"
    r"acceptance/(?:target|work|results))/|"
    r"\.(?:csv|jsonl|gz|tgz|zip|patch|log|profraw|profdata)$|"
    r"(?:^|/)(?:perf\.data.*|(?:bench(?:mark)?[-_]results|pairs|metrics)\.json)$", re.I)
TEST = re.compile(r"#\s*\[\s*(?:\w+\s*::\s*)*test\s*\]")
MODULE = re.compile(r"\bmod\s+(?:tests|\w+_tests)\s*\{|"
                    r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]\s*(?:pub\s+)?mod\s+(?!tests\b|\w+_tests\b)\w+\s*\{")


def files():
    raw = subprocess.check_output(["git", "ls-files", "-z", "--cached", "--others",
                                   "--exclude-standard"], cwd=ROOT)
    return [name for name in raw.decode().split("\0") if name and (ROOT / name).is_file()]


def counts(name):
    text = (ROOT / name).read_text(encoding="utf8")
    text = re.sub(r"//[^\n]*", "", text)
    return [len(TEST.findall(text)), len(MODULE.findall(text))]


def main():
    limits = json.loads((ROOT / "scripts/legacy_contracts.json").read_text(encoding="utf8"))
    errors = []
    # Even ignored scratch data must stay outside the historical research root.
    if (ROOT / "research").exists():
        errors.append("remove the local research/ directory")
    for name in files():
        if OUTPUT.search(name):
            if limits["evidence"].get(name) != hashlib.sha256((ROOT / name).read_bytes()).hexdigest():
                errors.append(f"{name}: keep generated output outside the repository")
        if name.endswith(".rs") and re.match(r"^(?:crates/[^/]+/)?src/", name):
            ceiling = limits["tests"].get(name, [0, 0])
            if any(a > b for a, b in zip(counts(name), ceiling)):
                errors.append(f"{name}: put new unit tests under tests/unit/")
    if errors:
        raise SystemExit("\n".join(errors))
    print("Static contracts passed")


if __name__ == "__main__":
    main()
