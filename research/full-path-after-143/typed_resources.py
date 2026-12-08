"""Use the earlier stack consumer against the tagged base and same checkout as typed_windows."""
import ast
import csv
from pathlib import Path
import resource
import subprocess
import sys
import tempfile
import os

base, candidate, data = map(Path,sys.argv[1:])
resource.setrlimit(resource.RLIMIT_CORE, (0,0))
study = candidate/'research/full-path-after-143'
old = candidate/'research/state-change-costs/atomic/stack.py'
stack = next(x.value.value for x in ast.parse(old.read_text()).body if isinstance(x, ast.Assign)
             and any(isinstance(k,ast.Name) and k.id=='source' for k in x.targets))
for root in [base,candidate]:
    (root/'examples/typed_stack.rs').write_text(stack)
    (root/'examples/typed_queue.rs').write_bytes((study/'typed_queue.rs').read_bytes())
    for profile in ['debug','release']:
        args=['--release','--example','typed_queue'] if profile=='release' else []
        subprocess.run(['cargo','+1.100.0','build','--locked','--features','persistence','--example','typed_stack',*args],cwd=root,check=True)
with (data/'typed-stack.csv').open('w',buffering=1) as out:
    w=csv.writer(out);w.writerow(['arm','profile','mode','width','first_success_bytes'])
    for root,letter in [(base,'A'),(candidate,'B')]:
        for profile in ['debug','release']:
            binary=root/'target'/profile/'examples/typed_stack'
            for mode in ['memory','write']:
                for width in [8,8192,65536,262144,1048576]:
                    for budget in [524288,1048576,2097152,4194304,8388608,16777216,33554432,67108864,134217728]:
                        with tempfile.TemporaryDirectory(dir=os.environ['RUNNER_TEMP']) as path:
                            r=subprocess.run([binary,str(budget),str(width),mode,'set',path],text=True,capture_output=True)
                        if r.returncode==0: break
                        assert 'stack overflow' in r.stderr.lower() or 'overflowed its stack' in r.stderr.lower(),r.stderr
                    else: raise AssertionError((letter,profile,mode,width))
                    w.writerow([letter,profile,mode,width,budget])
# One extra comparator drops only the encoded-key bound. Include its old
# over-retention directly instead of extrapolating from the large-value study.
wide_key = Path(os.environ['RUNNER_TEMP'])/'typed-key-unbounded'
subprocess.run(['git','worktree','add','--detach',wide_key,'HEAD'],cwd=candidate,check=True)
codec = wide_key/'src/codec.rs'
text = codec.read_text()
mark = 'inline(&value) && key.len() <= size_of::<Vec<u8>>()'
assert text.count(mark) == 1
codec.write_text(text.replace(mark,'inline(&value)'))
(wide_key/'examples/typed_queue.rs').write_bytes((study/'typed_queue.rs').read_bytes())
subprocess.run(['cargo','+1.100.0','build','--release','--locked','--features','persistence','--example','typed_queue'],cwd=wide_key,check=True)
with (data/'typed-queue.csv').open('w',buffering=1) as out:
    w=csv.writer(out);w.writerow(['round','arm','width','key_len','threads','ready_pss_kib','waiting_pss_kib','increase_kib'])
    for i in range(4):
        for width,key_len in [(8,3),(16384,3),(262144,3),(8,524288)]:
            for letter in (('ALB' if i%2==0 else 'BLA') if key_len>3 else ('AB' if i%2==0 else 'BA')):
                binary={'A':base, 'L':wide_key, 'B':candidate}[letter]/'target/release/examples/typed_queue'
                with tempfile.TemporaryDirectory(dir=os.environ['RUNNER_TEMP']) as path:
                    result=subprocess.check_output([binary,path,str(width),'16',str(key_len)],text=True)
                w.writerow([i,letter,*result.strip().split(',')])
