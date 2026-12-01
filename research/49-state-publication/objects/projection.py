"""Check survivor-only compaction, duplicate visibility, durable retirement and retries."""
import json
import hashlib
import pathlib
import sys
import tempfile
from check import kill_at, kill_child, put, read, require
from store import Store, encode


def seed(path):
    db=Store(path)
    # Third component is an actual tombstone: its predecessor is kept alive by key 4.
    put(db,(3,4),(b"do not resurrect",b"pinned"))
    put(db,(1,2,3),(bytes(1024*1024),b"cold",None))
    source=db.state[2][2]
    for i in range(1,65):
        put(db,(1,),(bytes([i]),))
    db.collect()
    db.close()
    return source


def sizes(path):
    files=list(pathlib.Path(path).glob("*.obj"))
    return dict(objects=len(files), file_bytes=sum(p.stat().st_size for p in files),
                allocated_bytes=sum(p.stat().st_blocks*512 for p in files))


def verify(db):
    require(read(db,(1,2,3,4)) == (bytes([64]),b"cold",None,b"pinned"))
    require(db.state[3][0]==2)


def main():
    root=sys.argv[1]
    result={"cuts":{}}
    with tempfile.TemporaryDirectory(dir=root) as path:
        source=seed(path)
        db=Store(path)
        bef=sizes(path)
        n=db.project(source)
        require(n==56)
        verify(db)
        after=sizes(path)
        db.close()
        db=Store(path)
        verify(db)
        db.close()
        result["clean"]={"before":bef,"after":after,"replacement_bytes":n}
    for stage in ("created","written","file-synced","linked","temp-unlinked","dir-synced",
                  "reassigned","old-unlinked","retired"):
        with tempfile.TemporaryDirectory(dir=root) as path:
            source=seed(path)
            kill_child(lambda: Store(path).project(source,kill_at(stage)))
            db=Store(path)
            verify(db)
            middle=sizes(path)
            if (pathlib.Path(path)/source).exists():
                db.project(source)
            db.collect()
            require(sizes(path)["file_bytes"]==after["file_bytes"])
            put(db,(3,),(b"reborn",))
            require(db.state[3][0]==3)
            db.close()
            db=Store(path)
            require(read(db,(2,3))==(b"cold",b"reborn"))
            db.close()
            result["cuts"][stage]=middle
    with tempfile.TemporaryDirectory(dir=root) as path:
        db=Store(path)
        put(db,(2,), (b"old",))
        put(db,(2,), (b"new",))
        db.close()
        fake=encode([(2,1,b"bad")])
        (pathlib.Path(path)/(hashlib.sha256(fake).hexdigest()+".obj")).write_bytes(fake)
        try:
            Store(path)
            raise AssertionError("conflicting older component was accepted")
        except ValueError as e:
            require("conflicting values" in str(e))
        result["conflict_at_superseded_revision_rejected"]=True
    print(json.dumps(result,indent=2,sort_keys=True))


if __name__=="__main__":
    main()
