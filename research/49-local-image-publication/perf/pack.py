"""Losslessly encode raw (sent, begin, end) u64 timestamps as unsigned phase durations per cell/round."""
import csv, gzip, hashlib, json, lzma, struct, sys
from itertools import groupby
from pathlib import Path
RECORD=struct.Struct("<QQQ")
N=4096
def leb(n,out):
    assert n>=0
    while n>=128:
        out.append((n&127)|128);n>>=7
    out.append(n)
def expand(data,rates):
    pos=0;out=bytearray()
    for rate in rates:
        unit=10**9//rate
        for i in range(N):
            t=i*unit
            for _ in range(3):
                n=0;shift=0
                while True:
                    b=data[pos];pos+=1;n+=(b&127)<<shift
                    if b<128:break
                    shift+=7
                    assert shift<70
                t+=n;out.extend(struct.pack("<Q",t))
    assert pos==len(data)
    return bytes(out)
def raw_blocks(root):
    manifest=json.loads((root/"trace-index.json").read_text())
    for item in manifest:
        b=expand(lzma.decompress((root/item["path"]).read_bytes()),item["rates"])
        assert hashlib.sha256(b).hexdigest()==item["raw_sha256"]
        yield b
def main(root):
    rows=list(csv.DictReader((root/"performance.csv").open()))
    (root/"traces").mkdir(exist_ok=True)
    index=[]
    with gzip.open(root/"open-events.bin.gz","rb") as source:
        for (case,rate,rep),group in groupby(rows,lambda r:(r["case"],int(r["rate"]),r["rep"])):
            group=list(group);rates=[rate]*len(group)
            raw=source.read(len(group)*24*N);assert len(raw)==len(group)*24*N
            out=bytearray(); unit=10**9//rate
            for j,(s,b,e) in enumerate(RECORD.iter_unpack(raw)):
                for val in [s-(j%N)*unit,b-s,e-b]:leb(val,out)
            packed=lzma.compress(out,preset=3)
            name=f"traces/{case}-{rate}-r{rep}.xz";(root/name).write_bytes(packed)
            assert expand(lzma.decompress(packed),rates)==raw
            index.append(dict(path=name,rates=rates,arms=[r["arm"] for r in group],n_per_arm=N,
                              raw_sha256=hashlib.sha256(raw).hexdigest()))
        assert not source.read(1)
    (root/"trace-index.json").write_text(json.dumps(index,indent=2)+"\n")
if __name__=="__main__":main(Path(sys.argv[1]))
