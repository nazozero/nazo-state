import hashlib, itertools, json, subprocess, sys, tempfile
from pathlib import Path
executables = dict(zip(("base", "strong"), map(Path, sys.argv[1:])))
results = []
for prefix, suffix in itertools.product(executables, repeat=2):
    for mode, other in [("write", "sync"), ("sync", "write")]:
        with tempfile.TemporaryDirectory() as d:
            def run(arm, policy, codec, action):
                subprocess.run([executables[arm].resolve(), policy, codec, d, action], check=True)
            run(prefix, mode, "bytes", "prefix")
            run(suffix, other, "generic", "suffix")
            for op in executables:
                for codec in ["bytes", "generic"]:
                    run(op, mode, codec, "verify")
            image = (Path(d) / "state.wal").read_bytes()
            results.append(dict(prefix=prefix, suffix=suffix, prefix_mode=mode, suffix_mode=other,
                                reopen_checks=4, bytes=len(image), sha256=hashlib.sha256(image).hexdigest()))
assert len({r["sha256"] for r in results}) == 1
print(json.dumps(results, indent=2))
