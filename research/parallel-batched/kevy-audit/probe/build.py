import glob, pathlib, subprocess, json
base=pathlib.Path('/workspace/scratch/f24e11454917/research-kevy-valkey/bench-adapters/target/debug/build')
rustc='/workspace/scratch/f24e11454917/toolchain/rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin/rustc'
root=pathlib.Path('/workspace/scratch/5c0e8ea9238d/kevy-probe')
cmd=[rustc, '--edition=2024',str(root/'probe.rs'),'-o',str(root/'probe')]
for out in sorted(base.glob('*/*/out')):
    cmd+=['-L',f'dependency={out}']
for name in ['kevy_embedded','kevy_hash']:
    paths=list(base.glob(f'*/*/out/lib{name}-*.rlib'))
    assert len(paths)==1,paths
    cmd+=['--extern',f'{name}={paths[0]}']
subprocess.run(cmd,check=True)
subprocess.run(['cc','-shared','-fPIC','-O2',str(root/'crash_after_sync.c'),'-ldl','-o',str(root/'crash_after_sync.so')],check=True)
(root/'build-command.json').write_text(json.dumps(cmd,indent=2)+'\n')
