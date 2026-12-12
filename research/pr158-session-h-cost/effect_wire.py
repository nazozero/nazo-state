"""Active replication test. Reuse the PR's actual replica handshake and WAIT controls."""
from pathlib import Path
import json
import sys
import tempfile

sys.path.insert(0, str(Path(sys.argv[1]).resolve() / "tools/redis_compat"))
from replication_offsets import exercise, server

for arm in sys.argv[2:]:
    for mode in (None, "write-group", "sync-group"):
        with tempfile.TemporaryDirectory() as folder, server(Path("bin", arm).resolve(), Path(folder), mode) as port:
            for version in (2, 3):
                checks, frames = exercise(port, version)
                values = [value for _, value in checks]
                print(json.dumps(dict(arm=arm, mode=mode or "memory", protocol=version,
                                      results=values, frames=[bytes.fromhex(x[0]).decode("ascii") for x in frames])), flush=True)
                assert len(values) == 14
                assert all(x == [":", "1"] for x in values[:5])
                assert all(x == [":", "0"] for x in values[5:7])
                assert all(x is True for x in values[7:13])
                assert values[-1] == [":", "1"]
