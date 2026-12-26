"""Check versioned files and nonignored additions, including unstaged removals."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = re.compile(
    r"^(?:research|wlab|bench-results|benchmark-results|native-results|receipts|target|"
    r"acceptance)/|"
    r"\.(?:csv|jsonl|gz|tgz|zip|patch|log|profraw|profdata)$|"
    r"(?:^|/)(?:perf\.data.*|(?:bench(?:mark)?[-_]results|pairs|metrics)\.json)$", re.I)
TEST = re.compile(r"#\s*\[\s*(?:\w+\s*::\s*)*test\s*\]")
MODULE = re.compile(
    r"\bmod\s+(?:tests?|\w+_tests?)\s*\{|"
    r"#\s*\[\s*cfg\s*\([^]]*\btest\b[^]]*\)\s*\]\s*(?:#\s*\[[^]]*\]\s*)*"
    r"(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+\w+\s*\{")
TEST_PATH = re.compile(r"(?:^|/)(?:tests?/|(?:\w+_)?tests?(?:_\w+)?\.rs$)")


def files():
    raw = subprocess.check_output(["git", "ls-files", "-z", "--cached", "--others",
                                   "--exclude-standard"], cwd=ROOT)
    return [name for name in raw.decode().split("\0") if name and (ROOT / name).is_file()]


def contains_tests(relative, text):
    text = re.sub(r"//[^\n]*", "", text)
    return bool(TEST_PATH.search(relative) or TEST.search(text) or MODULE.search(text))


def broken_links(path, text):
    """Check local inline links and the HTML navigation used by both READMEs."""
    text = re.sub(r"^```.*?^```", "", text, flags=re.M | re.S)
    for link in re.findall(r'(?:\]\(|(?:href|src)=")([^\s")]+)', text):
        url = urlsplit(link)
        if url.scheme or url.netloc or not url.path:
            continue
        base = ROOT if url.path.startswith("/") else path.parent
        target = (base / unquote(url.path.lstrip("/"))).resolve()
        if not target.is_relative_to(ROOT) or not target.exists():
            yield link


def main():
    limits = json.loads((ROOT / "scripts/legacy_contracts.json").read_text(encoding="utf8"))
    errors = []
    # Even ignored scratch data must stay outside the historical research root.
    if (ROOT / "research").exists():
        errors.append("remove the local research/ directory")
    for name in files():
        if name.endswith(".md"):
            path = ROOT / name
            for link in broken_links(path, path.read_text(encoding="utf8")):
                errors.append(f"{name}: broken link {link}")
        if OUTPUT.search(name):
            if limits["evidence"].get(name) != hashlib.sha256((ROOT / name).read_bytes()).hexdigest():
                errors.append(f"{name}: keep generated output outside the repository")
        if name.endswith(".rs") and "src" in Path(name).parts and not name.startswith("third_party/diskann/"):
            relative = name.split("src/", 1)[1]
            if contains_tests(relative, (ROOT / name).read_text(encoding="utf8")):
                errors.append(f"{name}: move tests to tests/unit/ or fixtures to tests/support/")
    if errors:
        raise SystemExit("\n".join(errors))
    print("Static contracts passed")


if __name__ == "__main__":
    main()
