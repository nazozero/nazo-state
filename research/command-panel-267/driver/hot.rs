include!("hot_common.rs");
fn hot()->io::Result<()> {
 let a=env::args().collect::<Vec<_>>();let port=a[1].parse().unwrap();let pid=a[2].parse().unwrap();let op=&a[3];let seed:u64=a[4].parse().unwrap();let total=8192usize;let n=16usize;
 let p:Pool=(0..4).map(|j|(0..64).map(|i|mix(seed^(i+64*j)) as u8).collect()).collect();
 let keys=(0..4).map(|i|key(i,4,seed)).collect::<Vec<_>>();let k=&keys[0];let mut c=Conn::open(port)?;let mut init=Batch::default();
 for (i,ki) in keys.iter().enumerate(){if op=="SET_NX"{init.cmd(&[b"DEL",ki],E::Range(0,1))}else{init.cmd(&[b"SET",ki,if op=="INCR"{b"0"}else{&p[i]}],E::Ok)}}
 if matches!(op.as_str(),"TTL"|"PERSIST"|"GETEX"){init.cmd(&[b"EXPIRE",k,b"7200"],E::Num(1))}init.drain(&mut c,&p)?;
 let start=OnceLock::new();let ready=Barrier::new(n+1);let go=Barrier::new(n+1);let end=Barrier::new(n+1);
 let(mut hist,vals,wall,cc,sc)=thread::scope(|scope|->io::Result<_>{
 let mut joins=vec![];for id in 0..n {let mut c=Conn::open(port)?;let keys=&keys;let p=&p;let (ready,go,end,start)=(&ready,&go,&end,&start);
 let mut b=Batch::default();let mut set=Batch::default();set.cmd(&[b"SET",k,&p[0]],E::Ok);
 match op.as_str(){
 "GET"|"MIX80"|"MIX50"=>b.cmd(&[b"GET",k],E::V(0)),
 "SET"=>b.cmd(&[b"SET",k,&p[0]],E::Ok),"SETEX"=>b.cmd(&[b"SETEX",k,b"3600",&p[0]],E::Ok),
 "SET_NX"=>req(&mut b.data,&[b"SET",k,&p[0],b"NX"]),"SET_XX"=>b.cmd(&[b"SET",k,&p[0],b"XX"],E::Ok),"SET_GET"=>b.cmd(&[b"SET",k,&p[0],b"GET"],E::V(0)),
 "DEL"=>req(&mut b.data,&[b"DEL",k]),"GETDEL"=>req(&mut b.data,&[b"GETDEL",k]),"INCR"=>req(&mut b.data,&[b"INCR",k]),"PERSIST"=>req(&mut b.data,&[b"PERSIST",k]),
 "EXISTS"=>b.cmd(&[b"EXISTS",k],E::Num(1)),"GETEX"=>b.cmd(&[b"GETEX",k,b"EX",b"3600"],E::V(0)),
 "EXPIRE"=>b.cmd(&[b"EXPIRE",k,b"3600"],E::Num(1)),"TTL"=>b.cmd(&[b"TTL",k],E::Range(7100,7200)),
 "MGET"=>b.cmd(&[b"MGET",&keys[0],&keys[1],&keys[2],&keys[3]],E::Arr((0..4).map(E::V).collect())),
 "MSET"=>b.cmd(&[b"MSET",&keys[0],&p[0],&keys[1],&p[1],&keys[2],&p[2],&keys[3],&p[3]],E::Ok),_=>unreachable!()}
 joins.push(scope.spawn(move||{let mut hist=Vec::new();let mut vals=vec![];ready.wait();go.wait();
 let res=(||->io::Result<()>{for j in 0..total/n {let t=Instant::now();
 if b.exp.is_empty(){c.r.get_mut().write_all(&b.data)?;let mut l=String::new();c.r.read_line(&mut l)?;let out=match op.as_str(){
 "GETDEL"=>match l.trim_end(){"$-1"=>0,"$64"=>{let mut v=[0u8;66];c.r.read_exact(&mut v)?;if v[..64]!=p[0]|| &v[64..]!=b"\r\n"{return Err(err("getdel bytes".into()))}1},_=>return Err(err(l))},
 "SET_NX"=>match l.trim_end(){"+OK"=>1,"$-1"=>0,_=>return Err(err(l))},
 _=>l.trim_end().strip_prefix(':').and_then(|s|s.parse::<usize>().ok()).ok_or_else(||err(l))?};vals.push(out)
 }else{let wr=(op=="MIX80"&&mix((id+j*n)as u64^seed)%5==0)||(op=="MIX50"&&mix((id+j*n)as u64^seed)%2==0);c.execute(if wr{&set}else{&b},p)?}
 hist.push(t.elapsed().as_nanos()as u64);}Ok(())})();let dt=start.get().map(|x:&Instant|x.elapsed().as_nanos()as u64).unwrap();end.wait();res.map(|_|(hist,vals,dt))}));}
 ready.wait();let cc=cpu(0);let sc=cpu(pid);start.set(Instant::now()).unwrap();go.wait();end.wait();let (cc,sc)=(cpu(0)-cc,cpu(pid)-sc);let(mut h,mut v,mut wall)=(vec![],vec![],0);for j in joins{let(a,b,dt)=j.join().unwrap()?;h.extend(a);v.extend(b);wall=wall.max(dt)}Ok((h,v,wall,cc,sc))})?;
 if op=="INCR"{let mut vs=vals;vs.sort_unstable();if !vs.into_iter().eq(1..=total){return Err(err("increment sequence".into()))}}
 else if matches!(op.as_str(),"DEL"|"GETDEL"|"PERSIST"|"SET_NX"){if vals.iter().filter(|v|**v==1).count()!=1||vals.iter().filter(|v|**v==0).count()!=total-1{return Err(err("one winner".into()))}}
 for (i,ki) in keys.iter().enumerate(){if i>0&&op=="SET_NX"{continue}let absent=i==0&&(op=="DEL"||op=="GETDEL");init.cmd(&[b"GET",ki],if absent{E::Nil}else if op=="INCR"{E::StrNum(if i==0{total as i64}else{0})}else{E::V(i)});
 init.cmd(&[b"TTL",ki],if absent{E::Num(-2)}else if i==0&&op=="TTL"{E::Range(7080,7200)}else if i==0&&matches!(op.as_str(),"SETEX"|"GETEX"|"EXPIRE"){E::Range(3480,3600)}else{E::Num(-1)});}
 init.drain(&mut c,&p)?;hist.sort_unstable();let(sp,sr)=mem(pid);let(cp,cr)=mem(0);let q=|n|hist[(hist.len()*n+999usize)/1000-1];println!("OK {total} {wall} {cc} {sc} {sp} {sr} {cp} {cr} {} {} {} {} {}",hist.len(),q(500),q(950),q(990),q(999));Ok(())}
fn main(){if let Err(e)=hot(){eprintln!("{e}");std::process::exit(1)}}