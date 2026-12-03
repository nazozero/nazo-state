from pathlib import Path
import hashlib,json,os,shutil,subprocess,sys,tempfile,time
p=Path(__file__).resolve().parent;h=sys.argv[1];exe=p/'portable'
def syncdir(path):
    fd=os.open(path,os.O_RDONLY|os.O_DIRECTORY)
    try:os.fsync(fd)
    finally:os.close(fd)
def disk(root):
    files=[f.stat() for f in root.rglob('*') if f.is_file()]
    unique={(f.st_dev,f.st_ino):f for f in files}
    return {'names':len(files),'inodes':len(unique),'logical':sum(f.st_size for f in files),'allocated':sum(f.st_blocks*512 for f in unique.values())}
def digest(x):return hashlib.sha256(x).digest()
def export(src,dst,known):
    t=time.monotonic_ns();root=(src/'epoch.root').read_bytes();assert root[:8]==b'NZWCUT03'
    epoch=int.from_bytes(root[8:16],'little')
    paths=[src/f'image.{epoch%2}',*(src/f'image.{epoch%2}').rglob('*')]
    dst.mkdir();read=len(root);written=len(root);verify=0;links=0;metadata=0
    def dump(f,b):
        with f.open('xb') as f:f.write(b);f.flush();os.fsync(f.fileno())
    for f in sorted(paths):
        dest=dst/f.relative_to(src)
        if f.is_dir():dest.mkdir();continue
        b=f.read_bytes();read+=len(b);key=digest(b)
        if f.name.startswith('snapshot.') and key in known:
            os.link(known[key],dest);links+=1
        else:
            dump(dest,b);written+=len(b)
            if f.name.startswith('snapshot.'):known[key]=dest
        back=dest.read_bytes();verify+=len(back);assert digest(back)==key
    for d in sorted((d for d in dst.rglob('*') if d.is_dir()),reverse=True):syncdir(d);metadata+=1
    dump(dst/'epoch.next',root);os.rename(dst/'epoch.next',dst/'epoch.root');syncdir(dst);syncdir(dst.parent)
    back=(dst/'epoch.root').read_bytes();assert back==root;verify+=len(back)
    return dict(epoch=epoch,source_read=read,target_payload_written=written,target_verified=verify,linked_snapshots=links,dir_syncs=metadata+2,ns=time.monotonic_ns()-t)
with (p/'portable.jsonl').open('x',buffering=1) as out:
    for mode in (['full','reuse'] if h!='78t' else ['reuse','full']):
        with tempfile.TemporaryDirectory(dir=p) as s,tempfile.TemporaryDirectory(dir='/dev/shm') as d:
            s,d=Path(s),Path(d); assert s.stat().st_dev!=d.stat().st_dev
            proc=subprocess.Popen([exe,mode,s],text=True,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
            known={}; exports=[]
            for i in range(5):
                step,ns=map(int,proc.stdout.readline().split()); assert step==i
                x=export(s/'archive',d/str(i),known); x.update(point=i,save_ns=ns)
                exports.append(x);proc.stdin.write('next\n');proc.stdin.flush()
            assert proc.wait()==0,proc.stderr.read()
            before=disk(s/'archive');begin=time.monotonic_ns()
            shutil.rmtree(s/'archive');syncdir(s); reclaim_ns=time.monotonic_ns()-begin
            shutil.rmtree(s/'live');syncdir(s)
            assert not list(s.iterdir())
            for i,x in enumerate(exports):
                w=s/f'restored-{i}';v=subprocess.run([exe,'restore',d/str(i),w,str(i)],text=True,capture_output=True,check=True)
                x.update(restore_ns=int(v.stdout.strip()),verified=256,verified_missing=1,verified_resumed_write=1)
                shutil.rmtree(w)
            print(json.dumps(dict(host=h,mode=mode,source_dev=s.stat().st_dev,target_dev=d.stat().st_dev,
                archive_before_reclaim=before,reclaim_ns=reclaim_ns,target_total=disk(d),points=exports),separators=(',',':')),file=out)
