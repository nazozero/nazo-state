use std::{env,fs,io::{self,Read,Seek,SeekFrom},path::Path,time::{Duration,Instant,SystemTime}};
use nazo_state::{WriteStore,FixedClock};
#[repr(C)]
struct Ts{i:i64,n:i64}
unsafe extern "C"{fn clock_gettime(clock:i32,t:*mut Ts)->i32;}
fn cpu()->u64{let mut t=Ts{i:0,n:0};assert_eq!(unsafe{clock_gettime(3,&mut t)},0);t.i as u64*1_000_000_000+t.n as u64}
fn key(i:u32,k:usize)->Vec<u8>{let mut buf=vec![b'k';k];buf[..4].copy_from_slice(&i.to_be_bytes());buf}
fn main()->io::Result<()> {
 let a:Vec<_>=env::args().collect();
 if a[1]=="size" {println!("{}",WriteStore::research_entry_bytes());return Ok(())}
 let dir=Path::new(&a[2]);
 let v:usize=a[3].parse().unwrap();let n:u32=a[4].parse().unwrap();
 let klen:usize=a[5].parse().unwrap();let survivors:u32=a[6].parse().unwrap();
 let depth:usize=a[7].parse().unwrap();
 let path=dir.join("state.wal");
 let stamp=SystemTime::UNIX_EPOCH+Duration::from_secs(2200000000);
 if a[1]=="open"{
   let c=cpu();let t=Instant::now();let db=WriteStore::research_open_at(dir,stamp+Duration::from_secs(1))?;
   let ns=t.elapsed().as_nanos();let c=cpu()-c;
   let stat=fs::read_to_string("/proc/self/status")?;
   let peak=stat.lines().find(|s|s.starts_with("VmHWM:")).unwrap().split_whitespace().nth(1).unwrap();
   let exp=vec![0x37;v];for i in 0..n {db.read(&key(i,klen),|value|assert_eq!(value,(i<survivors).then_some(&exp[..])))?;}
   println!("{ns},{c},{peak}");return Ok(());
 }
 let k:Vec<_>=(0..n).map(|i|key(i,klen)).collect();
 let clock=FixedClock::new();let db=WriteStore::open_with_shards_and_clock(dir,64,clock)?.with_compact_wal();
 let at=clock.to_instant(stamp).unwrap();let value=vec![0x37;v];
 for key in &k {db.put(key,&value,Some(at))?;}db.durability_barrier()?;
 let start=fs::metadata(&path)?.len();let mut samples=Vec::new();
 let c=cpu();let t=Instant::now();for batch in k.chunks(depth) {
   let bt=Instant::now();
   if depth==1 {assert!(db.set_expiration(&batch[0],None)?);}
   else {let keys:Vec<_>=batch.iter().map(Vec::as_slice).collect();db.ordered_batch(&keys,|tx|{for i in 0..keys.len(){tx.expire(i,None)?;tx.finish_command()?;}Ok(())})?;}
   samples.push(bt.elapsed().as_nanos());
 }
 db.durability_barrier()?;let ns=t.elapsed().as_nanos();let c=cpu()-c;
 let end=fs::metadata(&path)?.len();let mut f=fs::File::open(&path)?;f.seek(SeekFrom::Start(start+20))?;let mut tag=[0;2];f.read_exact(&mut tag)?;assert_eq!(tag[0],1);
 for key in &k[survivors as usize..]{db.remove(key)?;}db.durability_barrier()?;
 samples.sort_unstable();let p99=samples[(samples.len()*99).div_ceil(100)-1];
 println!("{ns},{c},{p99},{},{},{}",end-start,tag[1],fs::metadata(path)?.len());
 Ok(())
}
