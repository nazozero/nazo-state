use super::*;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
type Op = Operation<Vec<u8>, Vec<u8>>;
#[derive(Clone)]
struct Image { value: Vec<u8>, until: Option<SystemTime> }
fn full(k:&[u8], state:&Option<Image>)->Op {
    match state {
        Some(s)=>Op::Put{key:k.to_vec(),value:s.value.clone(),expires_at:s.until},
        None=>Op::Delete{key:k.to_vec()}
    }
}
fn walframe(f:&mut File,ops:&[Op]) {
    let p=postcard::to_stdvec(ops).unwrap();let n=p.len() as u64;
    f.write_all(&n.to_le_bytes()).unwrap();f.write_all(&(!n).to_le_bytes()).unwrap();
    f.write_all(&crc32fast::hash(&p).to_le_bytes()).unwrap();f.write_all(&p).unwrap();
}
#[test]
fn independent_history() -> io::Result<()> {
    let root=PathBuf::from(std::env::var("TMPDIR").unwrap_or_else(|_|"/tmp".into())).join(format!("nazo-rev-history-{}",std::process::id()));
    let (a,b)=(root.join("whole"),root.join("delta"));std::fs::create_dir_all(&a)?;std::fs::create_dir_all(&b)?;
    let mut reopens=0;let mut checks=0;let mut ops=0;
    let mut rng=29u64;
    let mut rand=||{rng ^= rng<<13;rng ^= rng>>7;rng ^= rng<<17;rng};
    for seed in 0..7 {
        let mut bodies=vec![None::<Image>;24];
        let mut f=File::create(a.join("state.wal"))?;let mut g=File::create(b.join("state.wal"))?;
        for f in [&mut f,&mut g] { f.write_all(b"NZSTATE1")?; }
        for step in 0..700 {
            let t=SystemTime::UNIX_EPOCH+Duration::from_secs(100_000+10*step);
            let mut its=Vec::new(); let mut refs=Vec::new();
            for _ in 0..1+(rand()%3) {
                let id=rand() as usize%24;let k=[id as u8];
                if bodies[id].as_ref().is_some_and(|x|x.until.is_some_and(|d|d<=t)) {bodies[id]=None;}
                let op=rand()%11;
                let new=t+Duration::from_secs(10*(1+rand()%48));
                let state=&mut bodies[id];
                let compact=if state.is_none()||op<3 {
                    let size=if (step+id as u64+seed)%193==0{66000}else{17};
                    let v=vec![rand() as u8;size];
                    *state=Some(Image{value:v,until:(rand()%4!=0).then_some(new)});full(&k,state)
                }else if op==3 {
                    *state=None;full(&k,state)
                }else if op<7 {
                    let s=state.as_mut().unwrap();let old=s.until;
                    let new=(op!=6).then_some(new);s.until=new;
                    match new {
                        Some(stamp) if old.is_none_or(|d|stamp<=d)=>Op::Deadline{key:k.to_vec(),expires_at:stamp},
                        _=>Op::Renew{key:k.to_vec(),value_len:s.value.len(),expires_at:new},
                    }
                }else{
                    let s=state.as_mut().unwrap();
                    let offset=(rand() as usize)%(s.value.len()-2);
                    let bytes=rand().to_le_bytes()[..2].to_vec();s.value[offset..offset+2].copy_from_slice(&bytes);
                    match s.until {
                        Some(expires_at)=>Op::TimedField{key:k.to_vec(),offset,bytes,expires_at},
                        None=>Op::Field{key:k.to_vec(),offset,bytes}
                    }
                };
                its.push(compact);refs.push(full(&k,state));ops+=1;
            }
            walframe(&mut g,&its);walframe(&mut f,&refs);
            if step%88==87 || step==699 {
                for delta in [0,20,80,250,1000] {
                    let m=Instant::now();let wall=t+Duration::from_secs(delta);
                    let s=WriteStore::open_at::<false>(&a,4,wall,m,false,None)?;
                    let c=WriteStore::open_at::<false>(&b,4,wall,m,false,None)?;
                    for k in 0..24u8 {
                        let av=s.inner.get_owned(&[k]); let bv=c.inner.get_owned(&[k]);
                        assert_eq!(av,bv,"seed {seed} step {step} k {k} delta {delta}");
                        let horizon = |s:&WriteStore|s.inner.prepare_read(&[k]).read(|v|v.is_some());
                        assert_eq!(horizon(&s),horizon(&c));
                        assert_eq!(s.inner.transaction([&[k][..]],|[v]|([Change::Keep],v.map(|e|e.expires_at)))?,
                        c.inner.transaction([&[k][..]],|[v]|([Change::Keep],v.map(|e|e.expires_at)))?);
                        checks+=1;
                    }
                    reopens+=1;
                }
            }
        }
    }
    std::fs::remove_dir_all(root)?;
    println!("review generated {ops} operations, {reopens} paired physical reopens, {checks} exact key/value/deadline comparisons");Ok(())
}
#[test]
fn independent_crossing_callbacks() -> io::Result<()> {
    let root=std::env::temp_dir().join(format!("nazo-history-cross-{}",std::process::id()));
    std::fs::create_dir_all(&root)?;
    for which in 0..3 {
        let d=root.join(which.to_string());let clock=crate::FixedClock::new();
        let s=WriteStore::open_with_shards_and_clock(&d,2,clock)?.with_compact_wal();
        let deadline=Instant::now()+Duration::from_millis(100);
        let end=clock.to_wall(deadline).unwrap();
        s.put(b"k",b"old",Some(deadline))?;
        let wait=||std::thread::sleep(deadline.saturating_duration_since(Instant::now())+Duration::from_millis(10));
        if which==0{
            assert!(s.inspect_and_set_expiration(b"k",None,|e|{assert!(e.is_some());wait();true})?);
        }else if which==1 {
            s.ordered_batch(&[b"k"],|g|{
                assert!(g.entry(0).is_some());wait();g.expire(0,None)?;g.finish_command()
            })?;
        }else{
            assert!(!s.inspect_and_set_expiration(b"k",None,|e|{assert!(e.is_some());wait();false})?);
        }
        let expected=(which!=2).then_some(b"old".as_slice());
        s.read(b"k",|v|assert_eq!(v,expected))?;drop(s);
        let s=WriteStore::open_at::<false>(&d,2,end,Instant::now(),false,None)?;
        s.read(b"k",|v|assert_eq!(v,expected))?;drop(s);
    }
    std::fs::remove_dir_all(root)
}
