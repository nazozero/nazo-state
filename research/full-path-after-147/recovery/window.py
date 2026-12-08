"""A/A/B allocation-window ablation on one ordinary WAL per shape."""
import csv
import itertools
import os
from pathlib import Path
import statistics as st
import sys
import tempfile
from measure import active, frame, put, start, uint


def prepare(path, shape):
    file = path / "state.wal"
    dead = 1600000000
    value = (bytes(range(256))*1024) + b"tail"
    expected = {}
    with file.open("wb") as f:
        f.write(b"NZSTATE1")
        def emit(items):
            f.write(frame(*(put(k, v, deadline) for k,v,deadline in items)))
            for k,v,deadline in items:
                expected[k] = v if deadline is None else None
        if shape == "huge_then_short":
            emit([(b"k",value*32,dead)])
        if shape in ("early_cancel","repeated_large","short_long"):
            for i in range(192):
                emit([(b"k",value,dead if shape=="early_cancel" else None)])
                if shape == "short_long":
                    emit([(b"k",b"-",None)])
        elif shape == "multi_operation":
            for i in range(128):
                emit([(b"k",value[137:],None),(b"y",b"t"*11,dead),(b"z",value[2:76669],None)])
        else:
            for i in range(24000):
                emit([(b"k",b"a"*((i*19)%127+1),None)])
        f.flush()
        os.fsync(f.fileno())
    return expected


def main():
    base,cand,volume,out=sys.argv[1:]
    arms={"A":base,"X":base,"B":cand}
    with tempfile.TemporaryDirectory(dir=volume) as t, open(out,"w") as fp:
        path=Path(t); w=csv.writer(fp)
        w.writerow(["shape","round","arm","elapsed_ms","rchar","cpu_ms","hwm_kib"])
        for shape in ["repeated_large","early_cancel","multi_operation","short_long","huge_then_short","tiny_cold","tiny_warm"]:
            expected=prepare(path,shape)
            triples=[]
            for i,order in enumerate(itertools.permutations(arms)):
                vals={}
                for arm in order:
                    if shape=="tiny_cold":
                        with (path/"state.wal").open("rb") as f:
                            # Advisory eviction. Disk-cache residency is not guaranteed by this API.
                            os.posix_fadvise(f.fileno(),0,0,os.POSIX_FADV_DONTNEED)
                    result=active(arms[arm],path,expected)
                    vals[arm]=result
                    w.writerow([shape,i,arm,*result])
                triples.append(vals)
            for index,label in [(0,"ms"),(2,"cpu_ms"),(3,"peak_kib")]:
                ref=[(v["A"][index]*v["X"][index])**0.5 for v in triples]
                ratio=[v["B"][index]/a for v,a in zip(triples,ref)]
                aa=[v["A"][index]/v["X"][index] for v in triples]
                print(shape,label,"control candidate",round(st.median(ref),3),round(st.median(v["B"][index] for v in triples),3),"B/ref",round(st.median(ratio),3),"A/X",round(st.median(aa),3),"B lower",sum(x<1 for x in ratio))
            fp.flush()
        wal=path/"state.wal"
        good=wal.read_bytes()
        big=frame(put(b"unfinished",b"?"*(4<<20)))
        for exe in (base,cand):
            wal.write_bytes(good+big[:-1])
            active(exe,path,expected)
            assert wal.read_bytes()==good
            for bad in [big[:-1]+b"!",frame(b"\x7f"+b"\0"*(4<<20))]:
                invalid=good+bad+b"short"
                wal.write_bytes(invalid)
                proc=start(exe,path)
                out,_=proc.communicate(timeout=10)
                assert proc.returncode!=0 and not out and wal.read_bytes()==invalid
    print("both binaries repaired torn wide frames and rejected complete bad CRC/syntax without truncation")


if __name__=="__main__":
    main()
