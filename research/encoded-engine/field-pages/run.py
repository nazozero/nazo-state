"""Usage: python run.py OLD_CHECKOUT CURRENT_CHECKOUT OUTPUT_DIRECTORY [ROUNDS]."""
from pathlib import Path
import os,csv,subprocess,sys,shutil,resource,tempfile,hashlib
src=Path(__file__).resolve().parent
old,current,out=map(lambda x:Path(x).resolve(),sys.argv[1:4])
rounds=int(sys.argv[4]) if len(sys.argv)>4 else 5
out.mkdir(parents=True,exist_ok=True)
with tempfile.TemporaryDirectory(dir=os.environ.get('PAGE_PROBE_WORK')) as temp:
    roots={}
    for label,root in [('old',old),('current',current)]:
        project=Path(temp)/label
        (project/'src').mkdir(parents=True)
        for name in ['main.rs','page.rs','cover.rs']:shutil.copy2(src/name,project/'src'/name)
        shutil.copy2(root/'Cargo.lock',project/'Cargo.lock')
        (project/'Cargo.toml').write_text(f'''[package]
name="field-page-{label}"
version="0.0.0"
edition="2024"
[workspace]
[dependencies]
nazo-state={{path="{root}"}}
ahash={{version="0.8.12",default-features=false,features=["std","runtime-rng"]}}
hashbrown={{version="0.17.2",default-features=false,features=["inline-more"]}}
parking_lot="0.13.0"
[profile.release]
lto="thin"
codegen-units=1
debug=0
[lints.rust]
unexpected_cfgs={{level="warn",check-cfg=['cfg(old)']}}
''')
        opts=['--cfg','old'] if label=='old' else []
        env=os.environ.copy()
        env.setdefault('CARGO_BUILD_JOBS','2')
        # A unique target directory per package prevents artifact aliasing.
        env['CARGO_TARGET_DIR']=str(project/'target')
        subprocess.run(['cargo','rustc','--offline','--release','--',*opts],cwd=project,env=env,check=True)
        if label=='current':
            subprocess.run(['cargo','test','--offline','--release','--quiet'],cwd=project,env=env,check=True)
        roots[label]=project/'target/release'/('field-page-'+label)
    with (out/'identity.txt').open('w') as f:
        for label,path in roots.items():print(label,hashlib.sha256(path.read_bytes()).hexdigest(),file=f)
        for label,root in [('old',old),('current',current)]:
            print(label,'source',subprocess.check_output(['git','-C',str(root),'rev-parse','HEAD'],text=True).strip(),file=f)
        print('cpu',os.environ.get('PAGE_PROBE_CPU','unspecified'),file=f)
    with (out/'ownership.csv').open('w') as f:
        f.write('representation,key_length,same_input_and_stored,same_stored_and_taken\n')
        for path in roots.values():
            f.write(subprocess.check_output([str(path),'ownership'],text=True))
    with (out/'pairs.csv').open('w') as f:
        w=csv.writer(f);w.writerow(['round','engine','shape','phase','ops','wall_ns','pss_kib','sample_p95_ns','sample_p99_ns','process_cpu_s'])
        for r in range(rounds):
            for shape in ['dense','mixed','large']:
                arms=['native','current','page','indexed','cover0','cover12'] if shape=='mixed' else ['native64','native','current','page','indexed','cover0','cover12']
                arm_order=arms[r%len(arms):]+arms[:r%len(arms)]
                for arm in arm_order:
                    cmd=[str(roots['old' if arm.startswith('native') else 'current']),arm,shape]
                    if cpu:=os.environ.get('PAGE_PROBE_CPU'):cmd=['taskset','-c',cpu,*cmd]
                    start=resource.getrusage(resource.RUSAGE_CHILDREN)
                    result=subprocess.check_output(cmd,text=True)
                    end=resource.getrusage(resource.RUSAGE_CHILDREN)
                    cpu=end.ru_utime-start.ru_utime+end.ru_stime-start.ru_stime
                    for row in csv.reader(result.splitlines()):w.writerow([r+1,arm,shape,*row,round(cpu,6)])
                    f.flush()
