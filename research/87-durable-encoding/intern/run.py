"""Compare complete old WALs and physically reopen each reconverted NZSTATE1 checkpoint."""
import argparse, csv, hashlib, os, pathlib, subprocess, sys, tempfile, time

def main():
    a=argparse.ArgumentParser()
    for name in ["probe","codec","cp_module_dir","out"]:a.add_argument(name,type=pathlib.Path)
    a.add_argument("--existing",type=pathlib.Path)
    args=a.parse_args()
    sys.path.insert(0,str(args.cp_module_dir.resolve()))
    import checkpoint_codec as cp
    args.out.mkdir(exist_ok=True)
    rows=[]
    pairs=[]
    with tempfile.TemporaryDirectory() as t:
        temp=pathlib.Path(t)
        def native(op, state, corpus):
            return subprocess.check_output([str(args.probe.resolve()),op,"seq",str(state),str(corpus),"4096","64","1"],text=True).strip().split("\t")
        def make(name,vs):
            here=temp/(name+"-input")
            here.mkdir()
            (here/"corpus").write_bytes(b"".join(vs))
            native("write",here/"database",here/"corpus")
            native("checkpoint",here/"database",here/"corpus")
            return (name,here)
        if args.existing:
            inputs=[(name,args.existing/name) for name in ("independent","same","pool8","pool32","structured")]
        else:
            inputs=[make(name,vals) for name,vals in cp.fixtures()]
        identical=bytearray(os.urandom(4096))
        adversary=[]
        for i in range(64):
            item=bytearray(identical);item[4079]=i;adversary.append(item)
        inputs.append(make("sample_collision",adversary))
        for name,here in inputs:
            wal=here/"database"/"state.wal"; corpus=here/"corpus"
            bytes_=wal.read_bytes()
            comp={}
            for algorithm in cp.IDS:
                archived=here/algorithm
                if archived.exists():comp[algorithm]=archived.stat().st_size
                else:
                    data=cp.Codec(algorithm).transform(bytes_[cp.WAL.size:],None)
                    comp[algorithm]=len(data)+cp.FIELDS.size+4
            pairs.append([name,hashlib.sha256(bytes_).hexdigest(),hashlib.sha256(corpus.read_bytes()).hexdigest(),len(bytes_),comp["raw"],comp["lz4"],comp["zstd1"]])
            for rep in range(5):
                result=temp/(name+"-restore")
                out=subprocess.check_output([str(args.codec.resolve()),str(wal),str(result)],text=True)
                assert (result/"state.wal").read_bytes()==bytes_
                validated=native("recover",result,corpus)
                for line in out.splitlines():rows.append([name,rep,*line.split("\t"),validated[1],validated[2]])
    def emit(name,columns,data):
        with (args.out/name).open("w") as f:
            wr=csv.writer(f,delimiter="\t",lineterminator="\n");wr.writerow(columns.split());wr.writerows(data)
    emit("same-image.tsv","case wal_sha256 corpus_sha256 old_B raw_archive_B lz4_archive_B zstd_archive_B",pairs)
    emit("intern.tsv","case rep fingerprint old_B archived_B refs hash_input_B equality_calls bucket_probes encode_CPU_ns decode_CPU_ns encode_wall_ns decode_wall_ns index_bytes open_wall_ns open_CPU_ns",rows)
if __name__=="__main__": main()
