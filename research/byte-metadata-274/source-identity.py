import subprocess,hashlib,pathlib,sys
p=pathlib.Path(sys.argv[1]);sha=sys.argv[2];out=pathlib.Path(sys.argv[3])
names=subprocess.check_output(['git','-C',str(p),'ls-tree','-r','--name-only',sha,'--','src','crates','Cargo.toml','Cargo.lock','rust-toolchain.toml','docs/convergence/source-manifest.json'],text=True).splitlines()
with subprocess.Popen(['git','-C',str(p),'cat-file','--batch'],stdin=subprocess.PIPE,stdout=subprocess.PIPE) as g,out.open('w',newline='\n') as f:
 for n in names:
  g.stdin.write((sha+':'+n+'\n').encode());g.stdin.flush()
  row=g.stdout.readline().split();assert row[1]==b'blob'
  data=g.stdout.read(int(row[2]));assert g.stdout.read(1)==b'\n'
  f.write(hashlib.sha256(data).hexdigest()+'  '+n+'\n')
 g.stdin.close()
print(sha,len(names),out)

