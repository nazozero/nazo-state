"""Make an independent diagnostic copy of clean/prod and the saturation harness."""
from pathlib import Path
import shutil,sys,hashlib
if len(sys.argv)!=3:raise SystemExit('usage: python3 instrument.py /path/to/clean/prod /path/to/clean-measure-harness')
prod=Path(sys.argv[1]).resolve(); harness=Path(sys.argv[2]).resolve()
paths=[prod/'src/lib.rs',prod/'src/store.rs',prod/'src/durable/delta.rs',prod/'src/durable/snapshot.rs',harness/'saturation.rs',harness/'Cargo.toml']
if not all(p.is_file() for p in paths):raise SystemExit('expected clean/prod and saturation harness')
lib,store,delta,snapshot,runner,cargo=(p.read_text() for p in paths)
def one(text,old,new,label):
 if text.count(old)!=1:raise SystemExit(f'{label}: expected one anchor, got {text.count(old)}; no writes')
 return text.replace(old,new,1)
lib=one(lib,'mod store;','pub mod wait_diag;\nmod store;','lib')
old='''        let hash = self.hash_builder.hash_one(&key);
        let shard = &self.shards[self.shard_for(hash)];
        let mut table = shard.0.write();
        let index = table.entries.find_bucket_index(hash, |e| e.key == key);'''
new='''        let hash = self.hash_builder.hash_one(&key);
        let native_id=self.shard_for(hash);
        let shard = &self.shards[native_id];
        let trace=crate::wait_diag::has_op(); let begin=trace.then(crate::wait_diag::stamp);
        let mut table = shard.0.write();
        if let Some(begin)=begin {let end=crate::wait_diag::stamp();crate::wait_diag::event("inner_wait",native_id as i32,begin,end);}
        let index = table.entries.find_bucket_index(hash, |e| e.key == key);'''
store=one(store,old,new,'native mutate')
old='''    pub fn insert(&self, key: K, value: V) -> Option<V> {
        let mut dirty = self.dirty[self.dirty_shard(&key)].lock();
        self.mark_dirty(&mut dirty, &key);
        self.store.inner.insert(key, value)
    }'''
new='''    pub fn insert(&self, key: K, value: V) -> Option<V> {
        let id=self.dirty_shard(&key);
        let trace=crate::wait_diag::has_op(); let begin=trace.then(crate::wait_diag::stamp);
        let mut dirty=self.dirty[id].lock();
        if let Some(begin)=begin {let end=crate::wait_diag::stamp();crate::wait_diag::event("outer_wait",id as i32,begin,end);}
        self.mark_dirty(&mut dirty,&key);
        self.store.inner.insert(key,value)
    }'''
delta=one(delta,old,new,'delta insert')
old='''    pub fn compact_bytes_cutrelease(&self) -> io::Result<()> {
        let _save=self.save_lock.lock();
        let mut dirty:Vec<_>=self.dirty.iter().map(|s|s.lock()).collect();
        let mut require_full=RequireFull {flag:&self.needs_full,armed:true};
        checkpoint_bytes_frame_at_cut(&self.store,|| {
            for set in &mut dirty {set.clear();}
            self.needs_full.store(false,Ordering::Release);
            drop(dirty);
        })?;
        require_full.armed=false;
        Ok(())
    }'''
new='''    pub fn compact_bytes_cutrelease(&self) -> io::Result<()> {
        crate::wait_diag::begin_checkpoint();
        let _save=self.save_lock.lock();
        let mut dirty:Vec<_>=self.dirty.iter().enumerate().map(|(i,s)|{let a=crate::wait_diag::stamp();let g=s.lock();let b=crate::wait_diag::stamp();crate::wait_diag::event("save_outer_acquire",i as i32,a,b);g}).collect();
        let mut require_full=RequireFull {flag:&self.needs_full,armed:true};
        checkpoint_bytes_frame_at_cut(&self.store,|| {
            for set in &mut dirty {set.clear();}
            self.needs_full.store(false,Ordering::Release);
            for (i,g) in dirty.into_iter().enumerate(){let a=crate::wait_diag::stamp();drop(g);let b=crate::wait_diag::stamp();crate::wait_diag::event("save_outer_release",i as i32,a,b);}
        })?;
        require_full.armed=false;
        crate::wait_diag::end_checkpoint();
        Ok(())
    }'''
delta=one(delta,old,new,'explicit compact')
marker='pub(super) fn capture_byte_checkpoint<K,F,const ONE_FRAME:bool>'
if snapshot.count(marker)!=1:raise SystemExit('capture function anchor mismatch')
pos=snapshot.index(marker);snapshot_prefix=snapshot[:pos];snapshot=snapshot[pos:]
old='''    let tables:Vec<_>=store.inner.shards.iter().map(|s|s.0.read()).collect();
    let (wall,monotonic)=store.times()?;'''
new='''    let tables:Vec<_>=store.inner.shards.iter().enumerate().map(|(i,s)|{let a=crate::wait_diag::stamp();let g=s.0.read();let b=crate::wait_diag::stamp();crate::wait_diag::event("save_inner_acquire",i as i32,a,b);g}).collect();
    let t=crate::wait_diag::stamp();crate::wait_diag::event("all_inner_acquired",-1,t,t);
    let (wall,monotonic)=store.times()?;'''
snapshot=one(snapshot,old,new,'native guard acquisition')
snapshot=one(snapshot,'    at_cut();\n    store.journal.checkpoint_stream(move |out| {','''    let a=crate::wait_diag::stamp();at_cut();let b=crate::wait_diag::stamp();crate::wait_diag::event("at_cut",-1,a,b);
    let result=store.journal.checkpoint_stream(move |out| {''','cut')
snapshot=one(snapshot,'        for table in tables {\n            for record in &table.entries {','        for (shard_id,table) in tables.into_iter().enumerate() {\n            for record in &table.entries {','shard traversal')
snapshot=one(snapshot,'            drop(table);\n            #[cfg(test)]','''            let a=crate::wait_diag::stamp();drop(table);let b=crate::wait_diag::stamp();crate::wait_diag::event("save_inner_release",shard_id as i32,a,b);
            #[cfg(test)]''','shard release')
snapshot=one(snapshot,'''        Ok(())
    })
}

// One-shot, thread-local''','''        Ok(())
    });
    let t=crate::wait_diag::stamp();crate::wait_diag::event("checkpoint_return",-1,t,t);
    result
}

// One-shot, thread-local''','checkpoint result')
snapshot=snapshot_prefix+snapshot
runner=one(runner,'fn main(){','fn main(){\n    nazo_state::wait_diag::init();\n    assert_eq!(env::var("ARM").unwrap(),"prior","Delta prior only");','main init')
runner=one(runner,'let periods=8;let steps=2048;','let periods=8;let steps=2048;assert_eq!(n,4096);assert_eq!(size,4096);','fixed workload')
runner=one(runner,'let db=Backend::open(&dir);for k in 0..n {db.insert(k as u64,payload(&tpl,k,0));}db.save();','let db=Backend::open(&dir);for k in 0..n {db.insert(k as u64,payload(&tpl,k,0));}nazo_state::wait_diag::set_saver_epoch(-1);db.save();','initial save')
runner=one(runner,'''            jobs.push(scope.spawn(move|| {
                let mut expected''','''            jobs.push(scope.spawn(move|| {
                nazo_state::wait_diag::prepare();
                let mut expected''','worker init')
runner=one(runner,'''                        db.insert(k as u64,payload(tpl,k,rev));if let Some(t)=t { samples.push(t.elapsed().as_nanos()); }expected[ix]=rev;''','''                        nazo_state::wait_diag::set_op(tid,epoch,j,k as u64);
                        let a=nazo_state::wait_diag::stamp();db.insert(k as u64,payload(tpl,k,rev));let b=nazo_state::wait_diag::stamp();
                        nazo_state::wait_diag::event("api",-1,a,b);nazo_state::wait_diag::clear_op();
                        if let Some(t)=t { samples.push(t.elapsed().as_nanos()); }expected[ix]=rev;''','full call')
runner=one(runner,'''}(expected,samples)
            }));''','''}(expected,samples,nazo_state::wait_diag::take())
            }));''','worker transfer')
runner=one(runner,'''        for _ in 0..periods {start.wait();let t=Instant::now();db.save();saves.push(t.elapsed().as_nanos());end.wait();}''','''        for epoch in 0..periods {nazo_state::wait_diag::set_saver_epoch(epoch as i32);start.wait();let t=Instant::now();db.save();saves.push(t.elapsed().as_nanos());end.wait();}''','save epochs')
runner=one(runner,'    verify(&db);db.save();let pss=','    verify(&db);nazo_state::wait_diag::set_saver_epoch(8);db.save();let pss=','last save')
runner=one(runner,'''    let mut samples:Vec<_>=results.into_iter().flat_map(|(_,s)|s).collect();samples.sort_unstable();saves.sort_unstable();''','''    let saver_events=nazo_state::wait_diag::take();
    let mut samples=Vec::new();for (_,mut worker_samples,events) in results {samples.append(&mut worker_samples);nazo_state::wait_diag::emit("worker",events);}
    nazo_state::wait_diag::emit("saver",saver_events);
    samples.sort_unstable();saves.sort_unstable();''','deferred events')
if 'name="saturation-diag"' in cargo or 'name = "saturation-diag"' in cargo:raise SystemExit('saturation-diag already present')
cargo+='\n[[bin]]\nname="saturation-diag"\npath="saturation-diag.rs"\n'
dest=Path(__file__).resolve().parent/'lab'
if dest.exists():raise SystemExit(f'{dest} exists; no writes')
# Preserve the original harness dependency path ../clean/prod in the isolated copy.
shutil.copytree(prod,dest/'clean/prod',ignore=shutil.ignore_patterns('target','.git','__pycache__'))
shutil.copytree(harness,dest/'clean-measure-harness',ignore=shutil.ignore_patterns('target','.git','__pycache__'))
for path,text in zip([dest/'clean/prod/src/lib.rs',dest/'clean/prod/src/store.rs',dest/'clean/prod/src/durable/delta.rs',dest/'clean/prod/src/durable/snapshot.rs',dest/'clean-measure-harness/saturation-diag.rs',dest/'clean-measure-harness/Cargo.toml'],[lib,store,delta,snapshot,runner,cargo]):path.write_text(text)
(dest/'clean/prod/src/wait_diag.rs').write_text(Path(__file__).with_name('wait_diag.rs').read_text(encoding='utf-8-sig'))
print('created independent diagnostic lab',dest)
print('patched_sources_sha256',hashlib.sha256((lib+store+delta+snapshot+runner).encode()).hexdigest())
