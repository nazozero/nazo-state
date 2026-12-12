"""Run only the Nazo half of f1b59373's executable pause contract."""
from pathlib import Path
import json
import sys
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(sys.argv[1]).resolve() / "tools" / "redis_compat"))
from client_pause import TIMING_ROW, observed_flow, server

for arm in sys.argv[2:]:
    for mode in (None, "write-group", "sync-group"):
        with TemporaryDirectory() as folder, server(Path("bin",arm).resolve(), Path(folder), mode) as port:
            for v in (2,3):
                rows, observed = observed_flow(port,v,"nazo",mode or "memory")
                assert [flag for name,flag in rows if name==TIMING_ROW] == [False]
                print(json.dumps(dict(arm=arm,mode=mode or "memory",protocol=v,rows=len(rows),
                                      timing=observed["all_unpause"])),flush=True)
