//! Reusable, preinitialized append ranges. Every sealed batch has a small
//! witness written after the data sync and made durable before publication.
use crc32fast::Hasher;
use parking_lot::{Condvar, Mutex};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::hash::{BuildHasher, Hash, RandomState};
use std::io::{self, Read, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering}};

const MAGIC:&[u8;8]=b"NZSEG001";
const WITNESS:usize=32;
const FRAME:usize=16;
const SNAPSHOT_HEADER:usize=44;
const SNAPSHOT:&str="snapshot";
const SNAPSHOT_TEMP:&str="snapshot.tmp";

#[derive(Clone,Copy,Debug)]
pub struct Layout {
    pub lanes:usize,
    pub bytes_per_lane:u64,
    pub witnesses_per_lane:u64,
    /// Physically write and synchronize both ranges on first creation.
    pub preinitialize:bool,
}

impl Default for Layout {
    fn default()->Self{
        Self{lanes:4,bytes_per_lane:16*1024*1024,witnesses_per_lane:4096,preinitialize:true}
    }
}

impl Layout{
    fn check(self)->io::Result<()>{
        if !self.lanes.is_power_of_two() || self.lanes>32 ||
            !(4096..=4*1024*1024*1024).contains(&self.bytes_per_lane) ||
            !(1..=1_048_576).contains(&self.witnesses_per_lane) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput,"invalid fixed journal geometry"));
        }
        Ok(())
    }
}

#[derive(Default,Clone,Copy,Debug)]
pub struct Counters {
    pub transactions:u64,
    pub batches:u64,
    pub payload_bytes:u64,
    pub witness_bytes:u64,
    pub checkpoints:u64,
    pub recovery_witness_bytes:u64,
    pub recovery_payload_bytes:u64,
    pub recovery_frames:u64,
    pub recovery_snapshot_bytes:u64,
    pub checkpoint_bytes:u64,
}

fn invalid(s:&'static str)->io::Error{io::Error::new(io::ErrorKind::InvalidData,s)}
fn page() -> io::Error {
    io::Error::new(io::ErrorKind::WouldBlock,"journal range full; checkpoint before retrying")
}
fn num(b:&[u8])->u64 {u64::from_le_bytes(b.try_into().unwrap())}

const PREINITIALIZED: u32 = 1 << 31;
struct DirectoryLock(File);
impl Drop for DirectoryLock {
    fn drop(&mut self) {let _=self.0.unlock();}
}

fn prepare_dir(path:&Path)->io::Result<PathBuf> {
    fs::create_dir_all(path)?;
    let dir=fs::canonicalize(path)?;
    for ancestor in dir.ancestors().skip(1) {File::open(ancestor)?.sync_all()?;}
    Ok(dir)
}

fn write_checkpoint(path:&Path,dir:&File,layout:Layout,epoch:u64,payload:&[u8])->io::Result<()>{
    let mut hdr=[0u8;SNAPSHOT_HEADER];
    hdr[..8].copy_from_slice(MAGIC);
    hdr[8..16].copy_from_slice(&epoch.to_le_bytes());
    hdr[16..24].copy_from_slice(&layout.bytes_per_lane.to_le_bytes());
    hdr[24..32].copy_from_slice(&layout.witnesses_per_lane.to_le_bytes());
    hdr[32..36].copy_from_slice(&((layout.lanes as u32) | if layout.preinitialize { PREINITIALIZED } else { 0 }).to_le_bytes());
    // preinitialize is a creation policy rather than an interpretation flag.
    let mut h=Hasher::new();
    h.update(&hdr[..36]);h.update(payload);
    hdr[36..40].copy_from_slice(&h.finalize().to_le_bytes());
    let check=crc32fast::hash(&hdr[..40]);
    hdr[40..44].copy_from_slice(&check.to_le_bytes());
    let temp=path.join(SNAPSHOT_TEMP);
    let mut f=OpenOptions::new().write(true).create(true).truncate(true).open(&temp)?;
    f.write_all(&hdr)?;f.write_all(payload)?;f.sync_all()?;
    fs::rename(temp,path.join(SNAPSHOT))?;
    dir.sync_all()
}

fn read_checkpoint(path:&Path,layout:Layout)->io::Result<(u64,Vec<u8>,bool)>{
    let mut f=File::open(path.join(SNAPSHOT))?;
    let mut hdr=[0;SNAPSHOT_HEADER];
    f.read_exact(&mut hdr)?;
    let expect=u32::from_le_bytes(hdr[40..44].try_into().unwrap());
    let epoch=num(&hdr[8..16]);
    let geometry = u32::from_le_bytes(hdr[32..36].try_into().unwrap());
    if crc32fast::hash(&hdr[..40])!=expect || &hdr[..8]!=MAGIC || epoch==0 ||
        num(&hdr[16..24])!=layout.bytes_per_lane || num(&hdr[24..32])!=layout.witnesses_per_lane ||
        (geometry & !PREINITIALIZED) as usize!=layout.lanes{
        return Err(invalid("invalid snapshot header or different journal geometry"));
    }
    let mut payload=Vec::new();f.read_to_end(&mut payload)?;
    let mut h=Hasher::new();h.update(&hdr[..36]);h.update(&payload);
    if h.finalize()!=u32::from_le_bytes(hdr[36..40].try_into().unwrap()){
        return Err(invalid("snapshot content checksum mismatch"));
    }
    Ok((epoch,payload,geometry & PREINITIALIZED != 0))
}

fn lane_path(dir:&Path,i:usize,witness:bool)->PathBuf {
    dir.join(if witness{format!("witness-{i:02}")}else{format!("data-{i:02}")})
}
fn file(path:&Path,create:bool)->io::Result<File>{
    OpenOptions::new().create_new(create).read(true).write(true).open(path)
}
fn provision(file:&mut File,count:u64,byte:u8)->io::Result<()>{
    let fill=[byte;65536];
    let mut remaining=count;
    while remaining>0 {
        let n=remaining.min(fill.len() as u64) as usize;
        file.write_all(&fill[..n])?;remaining-=n as u64;
    }
    file.sync_all()
}

struct Entry { id:u64, bytes:Vec<u8> }
struct LaneFile {
    data:File,
    seal:File,
    epoch:u64,
    offset:u64,
    mark:u64,
}

impl LaneFile {
    fn open(dir:&Path,id:usize,layout:Layout,epoch:u64,frames:&mut Vec<Entry>)->io::Result<Self>{
        let data=file(&lane_path(dir,id,false),false)?;
        let seal=file(&lane_path(dir,id,true),false)?;
        let occupied=seal.metadata()?.len();
        let payload_size=data.metadata()?.len();
        if occupied>layout.witnesses_per_lane*WITNESS as u64 || payload_size>layout.bytes_per_lane {
            return Err(invalid("journal lane length exceeds geometry"));
        }
        if layout.preinitialize && (occupied != layout.witnesses_per_lane * WITNESS as u64 ||
            payload_size != layout.bytes_per_lane) {
            return Err(invalid("preinitialized journal range missing or truncated"));
        }
        let complete=occupied/WITNESS as u64*WITNESS as u64;
        let mut bytes=vec![0;complete as usize];
        seal.read_exact_at(&mut bytes,0)?;
        let mut pos=0;
        let mut next=0;
        let mut stopped=false;
        let mut batch=Vec::new();
        for w in bytes.chunks_exact(WITNESS) {
            if w.iter().all(|&b|b==0){stopped=true;continue;}
            if crc32fast::hash(&w[..28])!=u32::from_le_bytes(w[28..32].try_into().unwrap()) {
                return Err(invalid("complete witness checksum mismatch"));
            }
            let e=num(&w[..8]);
            if e==0{return Err(invalid("zero witness epoch"));}
            if e<epoch {stopped=true;continue;}
            if e>epoch || stopped {return Err(invalid("witness epoch or lane hole"));}
            let off=num(&w[8..16]);let n=num(&w[16..24]);
            if off!=pos || n<FRAME as u64 ||
                !off.checked_add(n).is_some_and(|end|end<=payload_size) {
                return Err(invalid("witness names a missing/out-of-order range"));
            }
            batch.resize(n as usize,0);
            data.read_exact_at(&mut batch,off)?;
            if crc32fast::hash(&batch)!=u32::from_le_bytes(w[24..28].try_into().unwrap()){
                return Err(invalid("witnessed data checksum mismatch"));
            }
            let mut b=batch.as_slice();
            while !b.is_empty(){
                if b.len()<FRAME{return Err(invalid("witnessed batch has a clipped frame"));}
                let id=num(&b[..8]);
                let len=num(&b[8..16]);
                b=&b[FRAME..];
                if id==0 || len==0 || len>b.len() as u64{
                    return Err(invalid("invalid transaction envelope"));
                }
                let (payload,rest)=b.split_at(len as usize);
                frames.push(Entry{id,bytes:payload.to_vec()});
                b=rest;
            }
            pos+=n;next+=1;
        }
        if occupied!=complete{seal.set_len(complete)?;}
        // Before recycling slots, promote any full, readable witness produced
        // by a process that died before reporting success.
        data.sync_data()?;seal.sync_data()?;
        Ok(Self{data,seal,epoch,offset:pos,mark:next})
    }

    fn append(&mut self,entries:&[Entry])->io::Result<u64>{
        let mut h=Hasher::new();
        let start=self.offset;
        let mut off=start;
        for e in entries {
            let mut hdr=[0;FRAME];
            hdr[..8].copy_from_slice(&e.id.to_le_bytes());
            hdr[8..].copy_from_slice(&(e.bytes.len()as u64).to_le_bytes());
            self.data.write_all_at(&hdr,off)?;
            self.data.write_all_at(&e.bytes,off+FRAME as u64)?;
            h.update(&hdr);h.update(&e.bytes);
            off+=FRAME as u64+e.bytes.len()as u64;
        }
        self.data.sync_data()?;
        let mut w=[0u8;WITNESS];
        w[..8].copy_from_slice(&self.epoch.to_le_bytes());
        w[8..16].copy_from_slice(&start.to_le_bytes());
        w[16..24].copy_from_slice(&(off-start).to_le_bytes());
        w[24..28].copy_from_slice(&h.finalize().to_le_bytes());
        let crc=crc32fast::hash(&w[..28]);
        w[28..32].copy_from_slice(&crc.to_le_bytes());
        self.seal.write_all_at(&w,self.mark*WITNESS as u64)?;
        self.seal.sync_data()?;
        self.offset=off;self.mark+=1;
        Ok(off-start)
    }
}

struct LaneState {
    io:Option<LaneFile>,
    queue:Vec<Entry>,
    issued:u64,
    confirmed:u64,
    reserved_bytes:u64,
    reserved_marks:u64,
    stats:Counters,
}

struct Lane {
    state:Mutex<LaneState>,
    ready:Condvar,
    failed:Arc<AtomicBool>,
    layout:Layout,
}

impl Lane {
    fn new(io:LaneFile,failed:Arc<AtomicBool>,layout:Layout)->Self{
        let (reserved_bytes,reserved_marks)=(io.offset,io.mark);
        Self{state:Mutex::new(LaneState{io:Some(io),queue:Vec::new(),issued:0,confirmed:0,
            reserved_bytes,reserved_marks,stats:Counters::default()}),ready:Condvar::new(),failed,layout}
    }

    fn append(&self,entry:Entry)->io::Result<()>{
        let mut state=self.state.lock();
        healthy(&self.failed)?;
        let wanted=FRAME as u64+entry.bytes.len() as u64;
        if state.reserved_bytes+wanted>self.layout.bytes_per_lane ||
            state.reserved_marks==self.layout.witnesses_per_lane {
            return Err(page());
        }
        let ticket=state.issued.checked_add(1).ok_or_else(||invalid("lane ticket exhausted"))?;
        state.reserved_bytes+=wanted;state.reserved_marks+=1;
        state.issued=ticket;state.queue.push(entry);
        loop{
            if state.confirmed>=ticket{return Ok(());}
            healthy(&self.failed)?;
            if let Some(io)=state.io.take(){
                let last=state.issued;
                let batch=std::mem::take(&mut state.queue);
                drop(state);
                let mut guard=Leadership{lane:self,io:Some(io)};
                let result=guard.io.as_mut().unwrap().append(&batch);
                return guard.finish(result,last,batch.len() as u64);
            }
            self.ready.wait(&mut state);
        }
    }

    fn reset(&self,epoch:u64)->io::Result<()>{
        let mut state=self.state.lock();
        if !state.queue.is_empty() || state.confirmed!=state.issued || state.io.is_none(){
            return Err(io::Error::other("checkpoint did not drain all lane callers"));
        }
        let io=state.io.as_mut().unwrap();
        io.epoch=epoch;io.offset=0;io.mark=0;
        state.reserved_bytes=0;state.reserved_marks=0;
        state.stats.checkpoints+=1;
        Ok(())
    }
}

struct Leadership<'a>{lane:&'a Lane,io:Option<LaneFile>}
impl Leadership<'_>{
    fn finish(mut self,result:io::Result<u64>,last:u64,entries:u64)->io::Result<()>{
        let mut s=self.lane.state.lock();
        match result{
            Ok(bytes)=>{
                s.confirmed=last;s.reserved_marks-=entries-1;
                s.stats.transactions+=entries;s.stats.batches+=1;
                s.stats.payload_bytes+=bytes;s.stats.witness_bytes+=WITNESS as u64;
            }
            Err(_)=>{self.lane.failed.store(true,Ordering::Release);}
        }
        s.io=self.io.take();
        drop(s);self.lane.ready.notify_all();result.map(|_|())
    }
}
impl Drop for Leadership<'_>{
    fn drop(&mut self){
        if let Some(io)=self.io.take(){
            self.lane.failed.store(true,Ordering::Release);
            self.lane.state.lock().io=Some(io);
            self.lane.ready.notify_all();
        }
    }
}
fn healthy(failed:&AtomicBool)->io::Result<()>{
    if failed.load(Ordering::Acquire){
        return Err(io::Error::other("journal I/O failed; close and reopen the store"));
    }
    Ok(())
}

pub(crate) struct Journals {
    path:PathBuf, dir:File, _lock:DirectoryLock,
    layout:Layout, lanes:Vec<Lane>, route:RandomState,
    next:AtomicU64, epoch:AtomicU64, failed:Arc<AtomicBool>,
    recovery:Counters, checkpoint_bytes:AtomicU64,
}

impl Journals {
    pub(crate) fn open(path:&Path,mut layout:Layout,mut replay:impl FnMut(&[u8])->io::Result<()>)->io::Result<Self>{
        layout.check()?;
        let path=prepare_dir(path)?;
        let dir=File::open(&path)?;
        let lock=OpenOptions::new().create(true).truncate(false).read(true).write(true).open(path.join(".lock"))?;
        lock.try_lock().map_err(|e|match e{
            TryLockError::WouldBlock=>io::Error::new(io::ErrorKind::WouldBlock,"another writer owns the directory"),
            TryLockError::Error(e)=>e,
        })?;
        let lock=DirectoryLock(lock);
        let final_name=path.join(SNAPSHOT);
        if !final_name.try_exists()?{
            // Provisioning is named only after all files have durable names.
            // An incomplete namespace requires operator inspection, never an
            // empty reset of a possibly acknowledged database.
            for entry in fs::read_dir(&path)? {
                if entry?.file_name()!=".lock" {
                    return Err(invalid("snapshot missing in non-empty journal directory"));
                }
            }
            for i in 0..layout.lanes {
                let mut data=file(&lane_path(&path,i,false),true)?;
                let mut witness=file(&lane_path(&path,i,true),true)?;
                if layout.preinitialize{
                    provision(&mut data,layout.bytes_per_lane,0x5a)?;
                    provision(&mut witness,layout.witnesses_per_lane*WITNESS as u64,0)?;
                }else{data.sync_all()?;witness.sync_all()?;}
            }
            dir.sync_all()?;
            write_checkpoint(&path,&dir,layout,1,&[])?;
        }
        let (epoch,snapshot,preinitialized)=read_checkpoint(&path,layout)?;
        layout.preinitialize = preinitialized;
        let mut frames=Vec::new();
        let failed=Arc::new(AtomicBool::new(false));
        let mut lanes=Vec::with_capacity(layout.lanes);
        for i in 0..layout.lanes{
            lanes.push(Lane::new(LaneFile::open(&path,i,layout,epoch,&mut frames)?,failed.clone(),layout));
        }
        // The previous process may have installed a complete snapshot but not
        // returned from its directory sync. Establish it before allocation.
        File::open(&final_name)?.sync_all()?;
        dir.sync_all()?;
        frames.sort_unstable_by_key(|x|x.id);
        if frames.windows(2).any(|w|w[0].id==w[1].id){
            return Err(invalid("duplicate transaction dependency number"));
        }
        if !snapshot.is_empty(){replay(&snapshot)?;}
        let recovery=Counters{
            recovery_witness_bytes:lanes.iter().map(|lane|lane.state.lock().io.as_ref().unwrap().seal.metadata().map(|m|m.len())).sum::<io::Result<u64>>()?,
            recovery_payload_bytes:lanes.iter().map(|lane|lane.state.lock().reserved_bytes).sum(),
            recovery_frames:frames.len() as u64,
            recovery_snapshot_bytes:snapshot.len() as u64+SNAPSHOT_HEADER as u64,
            ..Counters::default()
        };
        let next=frames.last().map_or(0,|x|x.id);
        for f in frames{replay(&f.bytes)?;}
        Ok(Self{path,dir,_lock:lock,layout,lanes,route:RandomState::new(),next:AtomicU64::new(next),
            epoch:AtomicU64::new(epoch),failed,recovery,checkpoint_bytes:AtomicU64::new(0)})
    }

    pub(crate) fn append<K:Hash>(&self,key:&K,bytes:Vec<u8>)->io::Result<()>{
        healthy(&self.failed)?;
        let id=self.next.try_update(Ordering::Relaxed,Ordering::Relaxed,|i|i.checked_add(1))
            .map_err(|_|invalid("transaction dependency number exhausted"))?+1;
        let lane=if self.lanes.len()==1 {0} else { (self.route.hash_one(key) as usize)&(self.lanes.len()-1) };
        self.lanes[lane].append(Entry{id,bytes})
    }

    pub(crate) fn is_failed(&self)->bool{self.failed.load(Ordering::Acquire)}

    /// The caller holds every shard in the normal store lock order.
    pub(crate) fn checkpoint(&self,bytes:&[u8])->io::Result<()>{
        healthy(&self.failed)?;
        let epoch=self.epoch.load(Ordering::Relaxed).checked_add(1).ok_or_else(||invalid("snapshot epoch exhausted"))?;
        let update=||{
            write_checkpoint(&self.path,&self.dir,self.layout,epoch,bytes)?;
            for lane in &self.lanes{lane.reset(epoch)?;}
            self.checkpoint_bytes.fetch_add(bytes.len() as u64+SNAPSHOT_HEADER as u64,Ordering::Relaxed);
            self.epoch.store(epoch,Ordering::Relaxed);self.next.store(0,Ordering::Relaxed);
            Ok(())
        };
        let r=update();
        if r.is_err(){self.failed.store(true,Ordering::Release);}
        r
    }

    pub(crate) fn counters(&self)->Counters{
        let mut out=self.recovery;
        out.checkpoint_bytes=self.checkpoint_bytes.load(Ordering::Relaxed);
        for lane in &self.lanes{
            let s=lane.state.lock().stats;
            out.transactions+=s.transactions;out.batches+=s.batches;
            out.payload_bytes+=s.payload_bytes;out.witness_bytes+=s.witness_bytes;
            out.checkpoints=s.checkpoints.max(out.checkpoints);
        }
        out
    }
}
