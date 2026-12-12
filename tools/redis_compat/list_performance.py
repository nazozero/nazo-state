"""Paired actual-service deque benchmarks; latency is a complete batch round trip."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import subprocess
import tempfile
from performance import server


def process(pid):
    fields=Path(f'/proc/{pid}/stat').read_text().split()
    ticks=os.sysconf('SC_CLK_TCK')
    result={'cpu_seconds':(int(fields[13])+int(fields[14]))/ticks}
    for line in Path(f'/proc/{pid}/status').read_text().splitlines():
        if line.startswith(('VmRSS:', 'VmHWM:')):result[line.split(':')[0]+'_kib']=int(line.split()[1])
    return result


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for name in ('baseline','candidate','output'):p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--modes',default='memory,write-group,sync-group')
    p.add_argument('--sizes',default='8,512,8192')
    p.add_argument('--pipelines',default='1,32')
    p.add_argument('--value-bytes',type=int,default=32)
    p.add_argument('--sample-ms',type=int,default=500)
    p.add_argument('--blocks',type=int,default=1)
    p.add_argument('--kind',default='queue',choices=['queue','eval','exec'])
    p.add_argument('--schema',action='store_true',help='Create a Hash index whose prefix also covers the list key')
    args=p.parse_args();args.output.mkdir(parents=True,exist_ok=True)
    cpus=sorted(os.sched_getaffinity(0));roles={'baseline':args.baseline.resolve(),'candidate':args.candidate.resolve()}
    metadata={'sha256':{k:hashlib.file_digest(v.open('rb'),'sha256').hexdigest()for k,v in roles.items()},'server_cpus':cpus[:4],'client_cpu':cpus[-1],'arguments':{k:str(v)if isinstance(v,Path)else v for k,v in vars(args).items()},'latency':'one complete batch round trip; 2 commands per list pair; EVAL counts the commands inside the script'}
    (args.output/'metadata.json').write_text(json.dumps(metadata,indent=2)+'\n')
    rng=random.Random(158)
    with tempfile.TemporaryDirectory() as d, (args.output/'runs.jsonl').open('w')as out:
        driver=Path(d)/'load';subprocess.run(['rustc','--edition','2024','-O',Path(__file__).with_name('list_load.rs'),'-o',driver],check=True)
        for block in range(args.blocks):
            cells=[(m,int(n),int(q))for m in args.modes.split(',')for n in args.sizes.split(',')for q in args.pipelines.split(',')];rng.shuffle(cells)
            for mode,size,pipeline in cells:
                for role in rng.sample(list(roles),len(roles)):
                    with server(roles[role],False,mode,cpus[:4])as(port,pid):
                        before=process(pid)
                        data=json.loads(subprocess.check_output([driver,str(port),str(size),str(args.value_bytes),str(pipeline),str(args.sample_ms),args.kind,str(int(args.schema))],preexec_fn=lambda:os.sched_setaffinity(0,{cpus[-1]}),timeout=90))
                        after=process(pid)
                    data.update(block=block,mode=mode,list_items=size,value_bytes=args.value_bytes,pipeline=pipeline,kind=args.kind,role=role,server_cpu_seconds=after['cpu_seconds']-before['cpu_seconds'],rss_kib=after['VmRSS_kib'],peak_rss_kib=after['VmHWM_kib'])
                    print(json.dumps(data),file=out,flush=True)
                    print(json.dumps({k:data[k]for k in ['mode','list_items','pipeline','role','commands_per_second','p99_us','rss_kib']}),flush=True)

if __name__=='__main__':main()
