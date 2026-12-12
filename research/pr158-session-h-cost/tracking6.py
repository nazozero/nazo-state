"""Use the existing Nazo tracking suite and compare every returned row with the PR."""
import hashlib
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path("prf1/tools/redis_compat").resolve()))
from client_tracking import server, suite
expected = {}
for arm in ("prf1","lone","hclean","hread"):
    for mode in (None,"write-group","sync-group"):
        with TemporaryDirectory() as folder, server(Path("bin",arm).resolve(),Path(folder),mode) as port:
            for version in (2,3):
                rows = suite(port,version)
                ref = expected.setdefault((mode,version), rows)
                bad = [i for i,(a,b) in enumerate(zip(ref,rows,strict=True)) if a!=b]
                digest=hashlib.sha256(json.dumps(rows,sort_keys=True).encode()).hexdigest()
                print(json.dumps(dict(arm=arm,mode=mode or "memory",resp=version,rows=len(rows),sha256=digest,bad=bad)),flush=True)
                assert not bad, (arm, mode, version, bad[:3])
