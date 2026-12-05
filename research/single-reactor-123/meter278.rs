use std::{env,fs,io::{self,BufRead,BufReader,Read,Write},net::TcpStream,sync::{Arc,Barrier,OnceLock},thread,time::{Duration,Instant}};
use std::fmt::Write as FmtWrite;
#[repr(C)]struct Ts{sec:i64,ns:i64}
unsafe extern "C"{fn clock_gettime(id:i32,t:*mut Ts)->i32;fn clock_getcpuclockid(pid:i32,id:*mut i32)->i32;}
fn cpu(pid:i32)->u64{let mut id=2;let mut t=Ts{sec:0,ns:0};unsafe{if pid!=0{assert_eq!(clock_getcpuclockid(pid,&mut id),0);} assert_eq!(clock_gettime(id,&mut t),0);} t.sec as u64*1_000_000_000+t.ns as u64}
fn mem(pid:i32)->(u64,u64){let s=fs::read_to_string(format!("/proc/{}/smaps_rollup",if pid==0{"self".into()}else{pid.to_string()})).unwrap();let v=|k:&str|s.lines().find(|l|l.starts_with(k)).unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();(v("Pss:"),v("Rss:"))}
fn mix(mut x:u64)->u64{x^=x>>30;x=x.wrapping_mul(0xbf58476d1ce4e5b9);x^=x>>27;x=x.wrapping_mul(0x94d049bb133111eb);x^(x>>31)}
fn key(id:usize,space:usize,seed:u64)->[u8;16]{let n=((id as u64).wrapping_mul(mix(seed)|1).wrapping_add(seed))&(space as u64-1);let mut k=[0;16];k[..8].copy_from_slice(&mix(n).to_le_bytes());k[8..].copy_from_slice(&n.to_le_bytes());k}
fn req(o:&mut Vec<u8>,a:&[&[u8]]){write!(o,"*{}\r\n",a.len()).unwrap();for b in a{write!(o,"${}\r\n",b.len()).unwrap();o.extend_from_slice(b);o.extend_from_slice(b"\r\n")}}
enum E{Ok,Nil,V(usize),Num(i64),StrNum(i64),Range(i64,i64),Arr(Vec<E>)}
type Pool=Vec<Vec<u8>>;
struct Conn{r:BufReader<TcpStream>,line:Vec<u8>}
fn err(s:String)->io::Error{io::Error::other(s)}
impl Conn{
 fn open(port:u16)->io::Result<Self>{let s=TcpStream::connect(("127.0.0.1",port))?;s.set_nodelay(true)?;s.set_read_timeout(Some(Duration::from_secs(12)))?;s.set_write_timeout(Some(Duration::from_secs(12)))?;Ok(Self{r:BufReader::with_capacity(65536,s),line:Vec::new()})}
 fn expect(&mut self,e:&E,p:&Pool)->io::Result<()>{self.line.clear();self.r.read_until(b'\n',&mut self.line)?;let l=self.line.strip_suffix(b"\r\n").ok_or_else(||err("invalid reply".into()))?;if l.first()==Some(&b'-'){return Err(err(String::from_utf8_lossy(l).to_string()))}
 let int=|tag:u8|->Option<i64>{if l.first()!=Some(&tag){return None}std::str::from_utf8(&l[1..]).ok()?.parse().ok()};
 let ok=match e{E::Ok=>l==b"+OK",E::Nil=>l==b"$-1",E::Num(n)=>int(b':')==Some(*n),E::Range(a,b)=>int(b':').is_some_and(|v|v>=*a&&v<=*b),E::V(_)|E::StrNum(_)=>{let tmp;let v=match e{E::V(i)=>p[*i].as_slice(),E::StrNum(i)=>{tmp=i.to_string();tmp.as_bytes()},_=>unreachable!()};if int(b'$')!=Some(v.len() as i64){false}else{let mut slice=v;while !slice.is_empty(){let b=self.r.fill_buf()?;let n=b.len().min(slice.len());if n==0||b[..n]!=slice[..n]{return Err(err("value bytes differ".into()))}self.r.consume(n);slice=&slice[n..];}let mut crlf=[0;2];self.r.read_exact(&mut crlf)?;return if &crlf==b"\r\n"{Ok(())}else{Err(err("bulk terminator".into()))}}},E::Arr(v)=>{if int(b'*')!=Some(v.len() as i64){false}else{for item in v{self.expect(item,p)?}return Ok(())}}};
 if ok{Ok(())}else{Err(err(format!("unexpected reply {:?} expected {}",String::from_utf8_lossy(l),match e{E::Ok=>"OK",E::Nil=>"nil",E::Num(_)=>"integer",E::Range(_,_)=>"range",E::V(_)=>"bulk",E::StrNum(_)=>"decimal bulk",E::Arr(_)=>"array"})))}
 }
 fn execute(&mut self,b:&Batch,p:&Pool)->io::Result<()>{self.r.get_mut().write_all(&b.data)?;for e in &b.exp{self.expect(e,p)?}Ok(())}
}
#[derive(Default)]struct Batch{data:Vec<u8>,exp:Vec<E>}
impl Batch{fn cmd(&mut self,a:&[&[u8]],e:E){req(&mut self.data,a);self.exp.push(e)}fn drain(&mut self,c:&mut Conn,p:&Pool)->io::Result<()>{c.execute(self,p)?;self.data.clear();self.exp.clear();Ok(())}}
#[derive(Clone,Copy)]struct State{v:Option<usize>,ttl:i64,counter:i64}
struct Worker{conn:Conn,batches:Vec<Batch>,state:Vec<State>,first:usize}
fn initial(op:&str,id:usize)->State{let missing=matches!(op,"GET_MISS"|"DEL_MISS"|"EXISTS_MISS"|"GETDEL_MISS"|"SET_NX"|"SET_XX_MISS"|"SET_GET_MISS"|"GETEX_MISS"|"EXPIRE_MISS"|"TTL_MISS"|"SET_INSERT")||op=="MGET_MIX"&&id%3==0;
 State{v:(!missing).then_some(id%251),ttl:if matches!(op,"PERSIST"|"TTL"|"GETEX"|"GETEX_PERSIST"){7200}else{-1},counter:if op=="INCR"{0}else{-1}}}
fn putinit(b:&mut Batch,k:&[u8],s:State,p:&Pool){if let Some(v)=s.v{let val=if s.counter>=0{&b"0"[..]}else{&p[v]};b.cmd(&[b"SET",k,val],E::Ok);if s.ttl>0{b.cmd(&[b"EXPIRE",k,b"7200"],E::Num(1))}}else{b.cmd(&[b"DEL",k],E::Range(0,1))}}
fn expected(s:State)->E{if s.counter>=0{E::StrNum(s.counter)}else{s.v.map_or(E::Nil,E::V)}}
fn ttl(s:State)->E{if s.v.is_none(){E::Num(-2)}else if s.ttl<0{E::Num(-1)}else{E::Range(s.ttl-120,s.ttl)}}
fn operation(op:&str,b:&mut Batch,st:&mut [State],i:usize,first:usize,space:usize,seed:u64,j:usize,p:&Pool){
 let k=key(first+i,space,seed);let v=(first+i+j+117)%251;let old=st[i];let set=State{v:Some(v),ttl:-1,counter:-1};let now=if op=="MIX80"{if mix((j+first)as u64^seed)%5==0{"SET"}else{"GET"}}else if op=="MIX50"{if mix((j+first)as u64^seed)%2==0{"SET"}else{"GET"}}else{op};
 match now{
 "GET"|"GET_MISS"=>b.cmd(&[b"GET",&k],expected(old)),
 "SET"|"SET_INSERT"=>{b.cmd(&[b"SET",&k,&p[v]],E::Ok);st[i]=set},
 "SETEX"=>{b.cmd(&[b"SETEX",&k,b"3600",&p[v]],E::Ok);st[i]=State{ttl:3600,..set}},
 "DEL"|"DEL_MISS"=>{b.cmd(&[b"DEL",&k],E::Num(old.v.is_some() as i64));st[i].v=None},
 "GETDEL"|"GETDEL_MISS"=>{b.cmd(&[b"GETDEL",&k],expected(old));st[i].v=None},
 "EXISTS"|"EXISTS_MISS"=>b.cmd(&[b"EXISTS",&k],E::Num(old.v.is_some()as i64)),
 "INCR"=>{st[i].counter+=1;b.cmd(&[b"INCR",&k],E::Num(st[i].counter))},
 "SET_NX"|"SET_NX_FAIL"|"SET_XX"|"SET_XX_MISS"=>{let nx=now.starts_with("SET_NX");let yes=nx==old.v.is_none();b.cmd(&[b"SET",&k,&p[v],if nx{b"NX"}else{b"XX"}],if yes{E::Ok}else{E::Nil});if yes{st[i]=set}},
 "SET_GET"|"SET_GET_MISS"=>{b.cmd(&[b"SET",&k,&p[v],b"GET"],expected(old));st[i]=set},
 "GETEX"|"GETEX_MISS"=>{b.cmd(&[b"GETEX",&k,b"EX",b"3600"],expected(old));if old.v.is_some(){st[i].ttl=3600}},
 "GETEX_PERSIST"=>{b.cmd(&[b"GETEX",&k,b"PERSIST"],expected(old));st[i].ttl=-1},
 "EXPIRE"|"EXPIRE_MISS"=>{b.cmd(&[b"EXPIRE",&k,b"3600"],E::Num(old.v.is_some()as i64));if old.v.is_some(){st[i].ttl=3600}},
 "TTL"|"TTL_MISS"|"TTL_PERM"=>b.cmd(&[b"TTL",&k],ttl(old)),
 "PERSIST"|"PERSIST_PERM"=>{b.cmd(&[b"PERSIST",&k],E::Num((old.v.is_some()&&old.ttl>0)as i64));st[i].ttl=-1},
 "MGET"|"MGET_MIX"|"MSET"=>{let ii=[i,(i+1)%st.len(),(i+2)%st.len(),(i+3)%st.len()];let kk=ii.map(|n|key(first+n,space,seed));if now=="MSET"{let mut a=vec![&b"MSET"[..]];for (n,idx) in ii.iter().enumerate(){let x=(v+n)%251;a.push(&kk[n]);a.push(&p[x]);st[*idx]=State{v:Some(x),ttl:-1,counter:-1};}b.cmd(&a,E::Ok)}else{b.cmd(&[b"MGET",&kk[0],&kk[1],&kk[2],&kk[3]],E::Arr(ii.map(|n|expected(st[n])).into()))}},
 _=>panic!("unknown command {now}")
 }}
fn run()->io::Result<()>{
 let a=env::args().collect::<Vec<_>>();let arg=|i:usize|a[i].parse::<usize>().unwrap();let(port,pid,op,width,n,pipe,total,space,seed)=(arg(1) as u16,arg(2) as i32,a[3].as_str(),arg(4),arg(5),arg(6),arg(7),arg(8),arg(9) as u64);
 assert!(space.is_power_of_two()&&total<=space&&total%n==0&&total/n%pipe==0);
 let p:Pool=(0..251).map(|v|(0..width).map(|i|mix(seed^((v*width+i) as u64))as u8).collect()).collect();
 let chunk=(1048576/width.max(64)).clamp(1,128);let mut workers=Vec::new();
 if op=="PRIME"{let mut c=Conn::open(port)?;let mut b=Batch::default(); for get in [false,true]{for id in 0..space{let k=key(id,space,seed);if get{b.cmd(&[b"GET",&k],E::V(id%251))}else{b.cmd(&[b"SET",&k,&p[id%251]],E::Ok)}if id%chunk==chunk-1||id+1==space{b.drain(&mut c,&p)?}}} println!("PRIMED {space}");return Ok(())}
 for who in 0..n{let first=who*total/n;let size=total/n;let mut c=Conn::open(port)?;let mut initial_batch=Batch::default();let mut state=Vec::new();for i in 0..size{let s=initial(op,first+i);putinit(&mut initial_batch,&key(first+i,space,seed),s,&p);state.push(s);if (i+1)%chunk==0||i+1==size{initial_batch.drain(&mut c,&p)?}}
 let mut batches=Vec::new();let mut b=Batch::default();for j in 0..size{let i=if matches!(op,"MIX80"|"MIX50"){mix(j as u64^seed)as usize%size}else{j};operation(op,&mut b,&mut state,i,first,space,seed,j,&p);if b.exp.len()==pipe{batches.push(std::mem::take(&mut b));}} workers.push(Worker{conn:c,batches,state,first});}
 let ready=Barrier::new(n+1);let go=Barrier::new(n+1);let end=Barrier::new(n+1);let expected_start=OnceLock::new();let (workers,mut lat,elapsed,client,server)=thread::scope(|s|{let mut jobs=Vec::new();for mut worker in workers{let(ready,go,end,p,start)=(&ready,&go,&end,&p,&expected_start);jobs.push(s.spawn(move||{let mut hist=Vec::with_capacity(worker.batches.len());ready.wait();go.wait();let res=(||->io::Result<()>{for b in &worker.batches{let t=Instant::now();worker.conn.execute(b,p)?;hist.push(t.elapsed().as_nanos()as u64);} Ok(())})();let finished=Instant::now();end.wait();res.map(|_|(worker,hist,finished.duration_since(*start.get().unwrap()).as_nanos()as u64))}));}ready.wait();let gate=std::fs::OpenOptions::new().write(true).open(env::var("GATE278").unwrap()).unwrap();std::os::unix::fs::FileExt::write_at(&gate,&1u64.to_ne_bytes(),0).unwrap();let c=cpu(0);let v=cpu(pid);expected_start.set(Instant::now()).unwrap();go.wait();end.wait();std::os::unix::fs::FileExt::write_at(&gate,&0u64.to_ne_bytes(),0).unwrap();let sv=cpu(pid)-v;let cl=cpu(0)-c;let mut hist=Vec::new();let mut out=Vec::new();let mut wall=0;for job in jobs{let(w,h,dt)=job.join().unwrap()?;out.push(w);hist.extend(h);wall=wall.max(dt);}Ok::<_,io::Error>((out,hist,wall,cl,sv))})?;
 let (sp,sr)=mem(pid);let (cp,cr)=mem(0);lat.sort_unstable();let q=|per:usize|lat[(lat.len()*per).div_ceil(1000)-1];
 for mut w in workers{let mut b=Batch::default();for(i,s)in w.state.iter().enumerate(){let k=key(w.first+i,space,seed);b.cmd(&[b"GET",&k],expected(*s));b.cmd(&[b"TTL",&k],ttl(*s));if (i+1)%chunk==0||i+1==w.state.len(){b.drain(&mut w.conn,&p)?}}}
 println!("OK {total} {elapsed} {client} {server} {sp} {sr} {cp} {cr} {} {} {} {} {}",lat.len(),q(500),q(950),q(990),q(999));Ok(())
}
fn main(){if let Err(e)=run(){eprintln!("{e}");std::process::exit(1)}}
