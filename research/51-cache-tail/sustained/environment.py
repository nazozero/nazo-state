import hashlib,json,os,pathlib,platform,subprocess,sys
p=pathlib.Path(sys.argv[1]); affinity=sorted(os.sched_getaffinity(0)); root=pathlib.Path(__file__).parent
def cmd(*args): return subprocess.check_output(args,text=True).strip()
def digest(file): return hashlib.sha256(file.read_bytes()).hexdigest()
print(json.dumps({'affinity':affinity,'kernel':platform.release(),'arch':platform.machine(),
    'cpu_model':next(l.split(':',1)[1].strip() for l in open('/proc/cpuinfo') if l.startswith('model name')),
    'cgroup':open('/proc/self/cgroup').read().strip(),'observed_mount':cmd('findmnt','-n','-o','SOURCE,FSTYPE,TARGET','-T',str(root)),
    'rustc':cmd('rustc','+1.100.0','-Vv'),'source':'af3f425c13d345e168eddb91dec60ee53baee237','edition':2024,
    'kevy':'kevy-embedded =7.0.0, default-features=false, features=core,persist; memory mode, manual tick',
    'binary_sha256':digest(p),'benchmark_source_sha256':digest(root/'main.rs'),
    'execution':'single fixed guest CPU, sequential processes, nonexclusive guest and host',
    'clock':'std::time::Instant / CLOCK_MONOTONIC and CLOCK_PROCESS_CPUTIME_ID; sleep-until nominal arrival'},
    indent=2))
