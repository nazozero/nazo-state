"""Apply the direct-driver RESP research candidate to a disposable #153 checkout."""
import json
from pathlib import Path
import subprocess as sp
import sys

HERE = Path(__file__).resolve().parent
tree, compio = (Path(x).resolve() for x in sys.argv[1:])
sha = "9be8021cc66f75e1a346a0c6e839cb588310dc5c"
assert sp.check_output(["git", "rev-parse", "HEAD"], cwd=compio, text=True).strip() == sha
if sp.check_output(["git", "status", "--porcelain", "--untracked-files=no"], cwd=compio):
    raise RuntimeError("Compio checkout contains modified tracked files")
sp.run(["git", "apply", str(HERE / "server.patch")], cwd=tree, check=True)
manifest = tree / "crates/nazo-state-server/Cargo.toml"
text = manifest.read_text()
needle = 'git = "https://github.com/compio-rs/compio", rev = "' + sha + '"'
assert text.count(needle) == 2
for name in ("compio-driver", "compio-buf"):
    text = text.replace(name + " = { " + needle,
                        name + " = { path = " + json.dumps((compio / name).as_posix()))
manifest.write_text(text.replace('features = ["polling"]', 'features = ["polling", "io-uring"]'))
