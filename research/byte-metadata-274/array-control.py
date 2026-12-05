import pathlib,sys,hashlib,subprocess,shutil
root=pathlib.Path(sys.argv[1]);out=pathlib.Path(sys.argv[2]);driver=pathlib.Path(__file__).with_name('array-control.rs')
checks=[]
for revision in sys.argv[3:]:
 target=out/revision[:8];target.mkdir(exist_ok=True,parents=True)
 for name in ('resp.rs','limits.rs'):
  (target/name).write_bytes(subprocess.check_output(['git','-C',str(root),'show',revision+':crates/nazo-state-server/src/'+name]))
 exe=target/('probe.exe' if sys.platform=='win32' else 'probe')
 shutil.copyfile(driver,target/'probe.rs')
 subprocess.run(['rustc','--edition=2024','-O',str(target/'probe.rs'),'-o',str(exe)],check=True)
 wire=target/'wire.bin'
 msg=subprocess.check_output([str(exe),str(wire)],text=True).strip()
 checks.append(hashlib.sha256(wire.read_bytes()).hexdigest())
 print(revision,msg,checks[-1])
assert len(set(checks))==1
