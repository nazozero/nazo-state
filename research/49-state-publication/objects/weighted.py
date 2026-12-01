"""Apply the proved component-byte rule to the real format; no timing claims."""
import json
import pathlib
import sys
import tempfile
from check import put, read, require
from store import Store, ENTRY, HEADER


def charges(db):
    live = sum(ENTRY.size + (0 if value is None else len(value)) for _, value, _ in db.state.values())
    retained = sum(p.stat().st_size - HEADER.size for p in db.path.glob("*.obj"))
    require(retained <= 2 * live)
    return {"live_component_bytes":live,"retained_component_bytes":retained}


def main(root):
    reports={}
    for schema in ("wide","hot-cold"):
        with tempfile.TemporaryDirectory(dir=root) as d:
            db=Store(d)
            if schema == "wide":
                put(db,tuple(range(64)),(b"0",)*64)
            stats={"inspected_files":0,"projected_objects":0,"copied_component_bytes":0}
            superseded=0
            for i in range(63 if schema=="wide" else 64):
                if schema=="wide":
                    put(db,(i,),(b"1",))
                    superseded+=ENTRY.size+1
                else:
                    put(db,(0,1+i),(i.to_bytes(4,"little")*1024,b"v"))
                    if i:
                        superseded+=ENTRY.size+4096
                usage=db.collect(weighted=True)
                for k, v in usage.items():
                    stats[k]+=v
                require(stats["copied_component_bytes"]<=superseded)
                end=charges(db)
            stats.update(end, superseded_component_bytes=superseded)
            reports[schema]=stats
            db.close()
            db=Store(d)
            if schema=="wide":
                require(read(db,tuple(range(64)))==(b"1",)*63+(b"0",))
            else:
                require(read(db,tuple(range(65)))==(int(63).to_bytes(4,"little")*1024,)+(b"v",)*64)
            db.close()
    print(json.dumps(reports,indent=2,sort_keys=True))


if __name__=="__main__":
    main(sys.argv[1])
