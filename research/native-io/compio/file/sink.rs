//! Research-only owner with one in-flight byte vector and a terminal ACK.
use compio_buf::{BufResult, IoBufExt, IntoInner};
use compio_driver::{AsRawFd, OpCode, Proactor, PushEntry, SharedFd, op};
use compio_io::AsyncWriteAtExt;
use compio_runtime::Runtime;
use std::{fs::File, io::{self,Seek,SeekFrom,Write}, path::Path, sync::mpsc, thread};
type Reply = (io::Result<()>, Vec<u8>);
struct Request {bytes:Vec<u8>, sync:bool}
pub(super) struct Sink {
    tx:Option<mpsc::SyncSender<Request>>, rx:mpsc::Receiver<Reply>,
    thread:Option<thread::JoinHandle<()>>, buf:Vec<u8>,
}
impl Drop for Sink {
    fn drop(&mut self) {drop(self.tx.take()); if let Some(t)=self.thread.take(){let _=t.join();}}
}
impl Sink {
    pub(super) fn open(path:&Path)->io::Result<Option<Self>> {
        let mode=match std::env::var("NAZO_FILE_IO") {
            Err(_) => return Ok(None),
            Ok(s) if s=="native"=>return Ok(None),
            Ok(s)=>s,
        };
        let path=path.to_owned();
        let (tx,rx)=mpsc::sync_channel::<Request>(1);
        let (send,recv)=mpsc::sync_channel::<Reply>(1);
        let (hello,ready)=mpsc::sync_channel(1);
        let handle=thread::Builder::new().name("wal-io-study".into()).spawn(move || {
            let mut state=match Owner::open(&path,&mode) {
                Ok(s)=>s,Err(e)=>{let _=hello.send(Err(e));return;}
            };
            if hello.send(Ok(())).is_err(){return;}
            while let Ok(req)=rx.recv(){
                let (status,buf)=state.submit(req);
                let failed=status.is_err();
                if send.send((status,buf)).is_err()||failed {break;}
            }
        })?;
        ready.recv().map_err(io::Error::other)??;
        Ok(Some(Self{tx:Some(tx),rx:recv,thread:Some(handle),buf:Vec::new()}))
    }
    pub(super) fn append(&mut self,frames:impl IntoIterator<Item=impl AsRef<[u8]>>,sync:bool)->io::Result<()> {
        self.buf.clear();
        for frame in frames{
            let frame=frame.as_ref();
            self.buf.extend_from_slice(&super::frame_header(frame));self.buf.extend_from_slice(frame);
        }
        self.tx.as_ref().unwrap().send(Request{bytes:std::mem::take(&mut self.buf),sync}).map_err(|_|io::Error::other("WAL owner exited"))?;
        let (status,buffer)=self.rx.recv().map_err(io::Error::other)?;
        self.buf=buffer;status
    }
}
enum Backend{Native(File),Full(Runtime,compio_fs::File),Driver(Proactor,SharedFd<File>)}
struct Owner{backend:Backend,offset:u64,#[cfg(target_vendor="apple")]barrier:File}
impl Owner {
    fn open(path:&Path,mode:&str)->io::Result<Self>{
        let offset=std::fs::metadata(path)?.len();
        #[cfg(target_vendor="apple")]
        let barrier=File::options().write(true).open(path)?;
        let backend=match mode{
            "owner-native"=>{let mut f=File::options().write(true).open(path)?;f.seek(SeekFrom::End(0))?;Backend::Native(f)}
            "full"=>{let rt=Runtime::new()?;let f=rt.block_on(compio_fs::OpenOptions::new().write(true).open(path))?;
                eprintln!("file-owner full {:?}",rt.driver_type());Backend::Full(rt,f)}
            "driver"=>{let mut driver=Proactor::new()?;
                let mut options=File::options();options.write(true);
                #[cfg(windows)]{use std::os::windows::fs::OpenOptionsExt;options.custom_flags(0x4000_0000);}
                let file=options.open(path)?;
                driver.attach(file.as_raw_fd())?;
                eprintln!("file-owner driver {:?}",driver.driver_type());
                Backend::Driver(driver,SharedFd::new(file))}
            _=>return Err(io::Error::other("unknown file backend")),
        };
        Ok(Self{backend,offset,#[cfg(target_vendor="apple")]barrier})
    }
    fn submit(&mut self,req:Request)->Reply{
        let start=self.offset;let len=req.bytes.len();
        let (res,buf)=match &mut self.backend{
            Backend::Native(f)=>{let s=f.write_all(&req.bytes).and_then(|_|if req.sync{f.sync_data()}else{Ok(())});(s,req.bytes)}
            Backend::Full(rt,f)=>rt.block_on(async{
                let BufResult(mut s,b)=f.write_all_at(req.bytes,start).await;
                if s.is_ok()&&req.sync{
                    #[cfg(not(target_vendor="apple"))] {s=fs_sync(f).await;}
                    #[cfg(target_vendor="apple")] {s=self.barrier.sync_data();}
                }
                (s,b)
            }),
            Backend::Driver(driver,f)=>{
                let mut buf=req.bytes;let mut used=0;let mut s=Ok(());
                while used<len {
                    let data=buf.slice(used..);
                    let BufResult(r,op)=complete(driver,op::WriteAt::new(f.clone(),start+used as u64,data));
                    buf=op.into_inner().into_inner();
                    match r{Ok(0)=>{s=Err(io::ErrorKind::WriteZero.into());break;},Ok(n)=>used+=n,Err(e) if e.kind()==io::ErrorKind::Interrupted=>{},Err(e)=>{s=Err(e);break;}}
                }
                if s.is_ok()&&req.sync{
                    #[cfg(not(target_vendor="apple"))] {s=retry_interrupted(||complete(driver,op::Sync::new(f.clone(),true)).0.map(|_|()));}
                    #[cfg(target_vendor="apple")] {s=self.barrier.sync_data();}
                }
                (s,buf)
            }
        };
        if res.is_ok(){self.offset+=len as u64;}(res,buf)
    }
}
fn complete<T:OpCode+'static>(d:&mut Proactor,op:T)->BufResult<usize,T>{
    let mut res=d.push(op);
    loop {match res{PushEntry::Ready(r)=>return r,PushEntry::Pending(key)=>{
        loop {match d.poll(None){Ok(())=>break,Err(e) if e.kind()==io::ErrorKind::Interrupted=>{},Err(e)=>{eprintln!("file owner wait failed before terminal completion: {e}");std::process::abort();}}}
        res=d.pop(key);
    }}}
}

#[cfg(not(target_vendor="apple"))]
pub(super) fn retry_interrupted(mut io: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    loop {
        match io() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => return result,
        }
    }
}
#[cfg(not(target_vendor="apple"))]
pub(super) async fn fs_sync(file: &compio_fs::File) -> io::Result<()> {
    loop {
        match file.sync_data().await {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => return result,
        }
    }
}
