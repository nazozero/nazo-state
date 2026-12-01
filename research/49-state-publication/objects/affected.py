"""Count actual work when maintenance revisits only previous owners of changed keys."""
import hashlib
import json
import os
import pathlib
import sys
import tempfile
from check import put, read, require
from store import Store, KEEP, ENTRY, HEADER, decode


class Affected(Store):
    def change_receipt(self, keys, transform):
        keys = tuple(keys)
        # Capture previous owner identities under the already held declared-key locks.
        def observed(old):
            updates, result = transform(old)
            updates = tuple(updates)
            names = {self.state[k][2] for k, value, before in zip(keys, updates, old)
                     if k in self.state and value is not KEEP and (value is not None or before is not None)}
            return updates, (result, tuple(sorted(names)))
        return self.transaction(keys, observed)

    def reclaim(self, names):
        # A separate, synchronous maintenance outcome. If this fails, an already
        # returned change receipt still means that its update was durably installed.
        stats = dict(visited=0, bytes_read=0, projected=0, copied=0)
        for name in dict.fromkeys(names):
            if len(name)!=68 or not name.endswith(".obj") or any(c not in "0123456789abcdef" for c in name[:64]):
                raise ValueError("invalid object name")
            self.healthy()
            try:
                self._reclaim_one(name, stats)
            except BaseException:
                self.failed = True
                raise
        return stats

    def _reclaim_one(self, name, stats):
        src = self.path / name
        stats["visited"] += 1
        try:
            data = src.read_bytes()
        except FileNotFoundError:
            # A different completed collector may have retired this exact name.
            return
        stats["bytes_read"] += len(data)
        if hashlib.sha256(data).hexdigest()+".obj" != name:
            raise ValueError("damaged affected object")
        items = list(decode(memoryview(data)))
        # These locks cover every member of the old image. A concurrent transfer
        # through a file containing one of them must hold the same member lock.
        with self.locked([k % len(self.locks) for k,_,_ in items]):
            if not src.exists():
                return
            live = [r for r in items if self.state[r[0]][2] == name]
            live_weight = sum(ENTRY.size+(len(v) if v is not None else 0) for _,_,v in live)
            if not live:
                src.unlink()
                os.fsync(self.dirfd)
                return
            if len(data)-HEADER.size-live_weight < live_weight:
                return
            # Delegate installation and retirement to the already tested protocol.
            # Reuse its input image so one candidate inspection costs one data read.
            n = self._project_locked(name, lambda stage: None, checked=(data, items))
            if n:
                stats["projected"] += 1
                stats["copied"] += n-HEADER.size


def summarize(root):
    result = {}
    for schema in ("wide","hot-cold"):
        totals = dict(visited=0,bytes_read=0,projected=0,copied=0)
        with tempfile.TemporaryDirectory(dir=root) as path:
            db=Affected(path)
            if schema=="wide":
                put(db,range(64),(b"0",)*64)
            for i in range(63 if schema=="wide" else 64):
                if schema=="wide":
                    keys,changes=(i,),(b"1",)
                else:
                    keys,changes=(0,i+1),(i.to_bytes(4,"little")*1024, b"v")
                _, receipt=db.change_receipt(keys,lambda old:(changes,None))
                stats=db.reclaim(receipt)
                for k in totals:
                    totals[k]+=stats[k]
            kept=sum(p.stat().st_size-HEADER.size for p in pathlib.Path(path).glob("*.obj"))
            db.close()
            db=Affected(path)
            expected=(b"1",)*63+(b"0",) if schema=="wide" else (int(63).to_bytes(4,"little")*1024,)+(b"v",)*64
            require(read(db,range(len(expected)))==expected)
            db.close()
            result[schema]=dict(totals,final_retained_component_bytes=kept)
    return result


if __name__=="__main__":
    print(json.dumps(summarize(sys.argv[1]),indent=2,sort_keys=True))
