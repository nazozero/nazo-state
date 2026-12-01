"""Stale receipts, concurrent collections and crash-overlap controls, independent oracle."""
import json
import pathlib
import sys
import tempfile
import threading
from concurrent.futures import ThreadPoolExecutor
from types import SimpleNamespace
from affected import Affected
from check import put, read, require
from overlap_test import STAGES, check_cut, names
from store import KEEP, encode, Store


class FullReadCount(Store):
    source_bytes = 0
    def _project_locked(self, name, hook, checked=None):
        require(checked is None)
        self.source_bytes += (self.path/name).stat().st_size
        return super()._project_locked(name,hook)


def reference(root, schema):
    with tempfile.TemporaryDirectory(dir=root) as path:
        db=FullReadCount(path)
        if schema=="wide":
            put(db,range(64),(b"0",)*64)
        for i in range(63 if schema=="wide" else 64):
            if schema=="wide":
                put(db,(i,),(b"1",))
            else:
                put(db,(0,i+1),(i.to_bytes(4,"little")*1024,b"v"))
            db.collect(weighted=True)
        db.close()
        return db.source_bytes


def main(root):
    out={"overlap_retries":0}
    for order in ("S<T","T<S"):
        _,source,target = names(SimpleNamespace(encode=encode),order)
        for receipt in ((source,target),(target,source)):
            class ReceiptReplay(Affected):
                def collect(self, **unused):
                    return self.reclaim(receipt)
            for stage in STAGES:
                with tempfile.TemporaryDirectory(dir=root) as d:
                    check=check_cut(SimpleNamespace(Store=ReceiptReplay,KEEP=KEEP,encode=encode),d,order,stage)
                    require(check["verified_collection_restart_cycles"]==3)
                    out["overlap_retries"]+=1
    with tempfile.TemporaryDirectory(dir=root) as d:
        db=Affected(d)
        put(db,(1,2,3),(bytes(4096), bytes(4096), b"cold"))
        sync=threading.Barrier(2)
        def replace(key):
            _,receipt=db.change_receipt((key,),lambda _:((bytes([key]),),None))
            sync.wait(timeout=8)
            return receipt, db.reclaim(receipt)
        with ThreadPoolExecutor(2) as pool:
            a,b=list(pool.map(replace,[1,2]))
        require(a[0]==b[0] and len(a[0])==1)
        db.reclaim(a[0])
        db.close()
        db=Affected(d)
        require(read(db,(1,2,3))==(bytes([1]),bytes([2]),b"cold"))
        db.close()
        out["concurrent_shared_previous_owner"]=True
    with tempfile.TemporaryDirectory(dir=root) as d:
        db=Affected(d)
        keys=[1]
        put(db,[2],(b"prior",))
        def change(old):
            keys[0]=2
            return [b"declared"],None
        db.transaction(keys,change)
        db.close()
        db=Affected(d)
        require(read(db,(1,2))==(b"declared",b"prior"))
        src=db.state[1][2]
        path=pathlib.Path(d)/src
        b=bytearray(path.read_bytes()); b[-1]^=1;path.write_bytes(b)
        try:
            db.project(src)
            raise AssertionError("damage ignored")
        except ValueError:
            require(db.failed)
        try:
            read(db,[2])
            raise AssertionError("poisoned handle served a read")
        except OSError:
            pass
        db.close()
        out["declared_set_frozen_and_maintenance_corruption_poisons"]=True
    with tempfile.TemporaryDirectory(dir=root) as d:
        a=Affected(d)
        put(a,(3,),(b"old",))
        a.close()
        b=Affected(d)
        a.close()
        try:
            put(a,(3,),(b"late",))
            raise AssertionError("closed handle accepted a mutation")
        except OSError as e:
            require("closed" in str(e))
        put(b,(3,),(b"new",))
        b.close()
        b=Affected(d)
        require(read(b,(3,))==(b"new",))
        b.close()
        out["closed_handle_cannot_mutate_or_close_reopened_store"]=True
    out["full_sweep_project_source_read_bytes"]={s:reference(root,s) for s in ("wide","hot-cold")}
    print(json.dumps(out,indent=2,sort_keys=True))


if __name__=="__main__":
    main(sys.argv[1])
