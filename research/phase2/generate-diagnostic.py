from pathlib import Path
p=Path('research/phase2/harness/native/main.rs');s=p.read_text()
old='if c.work!="insert" { for id in 0..c.keys { engine.put(key(id),input(id,0)); } }'
new='''if c.work!="insert" {
        if std::env::var_os("PHASE2_WORKER_SEED").is_some() {
            thread::scope(|scope| {
                for tid in 0..c.callers {
                    let (engine,input)=(&engine,&input);
                    scope.spawn(move || {
                        pin(c.cpus[tid]);
                        for id in tid*c.keys/c.callers..(tid+1)*c.keys/c.callers { engine.put(key(id),input(id,0)); }
                    });
                }
            });
        } else { for id in 0..c.keys { engine.put(key(id),input(id,0)); } }
    }'''
assert s.count(old)==1
s=s.replace(old,new)
# Identical timed workload and public APIs; only seed construction threads differ.
Path('research/phase2/harness/native/diagnostic.rs').write_text(s)
