"""Compile the portable and process-crash fixtures using the measured adapter's build flags."""
from pathlib import Path
import hashlib,json,os,subprocess,sys
here=Path(__file__).resolve().parent
out=Path(sys.argv[1]).resolve()
for base,fixture,binary in [('full','portable','portable'),('f4local','ackwork','ack-f4local'),('f4os','ackwork','ack-f4os'),('aof_fence','ackwork','ack-aof_fence')]:
    flags=json.loads((out/(base+'.build.json')).read_text())['rustc_command']
    flags[next(i for i,v in enumerate(flags) if Path(v).name=='bench.rs')]=str(here/(fixture+'.rs'))
    flags[flags.index('-o')+1]=str(out/binary)
    subprocess.run(flags,env=dict(os.environ,NAZO_BENCH_ADAPTER=str(here.parent/'drivers'/(base+'.rs'))),check=True)
