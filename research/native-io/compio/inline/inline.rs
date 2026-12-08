//! Unix caller-thread comparison. The journal owns the file and offset;
//! thread-local state owns drivers, never a journal or its descriptor.
use compio_buf::{BufResult,IntoInner,IoVectoredBuf};
use compio_driver::{AsRawFd, Proactor,op};
use compio_io::AsyncWriteAtExt;
use compio_runtime::Runtime;
use std::{cell::RefCell,fs::File,io::{self,Seek,SeekFrom},path::Path,sync::Arc,thread};
thread_local! {
    static RUNTIME:RefCell<Option<Runtime>>=const {RefCell::new(None)};
    static DRIVER:RefCell<Option<Proactor>>=const {RefCell::new(None)};
}
fn runtime<T>(f:impl FnOnce(&Runtime)->io::Result<T>)->io::Result<T>{
    RUNTIME.with(|c|{let mut slot=c.try_borrow_mut().map_err(io::Error::other)?;
        if slot.is_none(){*slot=Some(Runtime::new()?);}
        f(slot.as_ref().unwrap())})
}
fn driver<T>(f:impl FnOnce(&mut Proactor)->io::Result<T>)->io::Result<T>{
    DRIVER.with(|c|{let mut slot=c.try_borrow_mut().map_err(io::Error::other)?;
        if slot.is_none(){*slot=Some(Proactor::new()?);}
        f(slot.as_mut().unwrap())})
}
struct Frame{header:[u8;20],value:Vec<u8>}
impl IoVectoredBuf for Frame{
    fn iter_slice(&self)->impl Iterator<Item=&[u8]>{[self.header.as_slice(),self.value.as_slice()].into_iter()}
}
enum FileIo{Direct(File),CompioFs(compio_fs::File),Driver(Arc<File>)}
pub(super) struct Inline{
    io:FileIo,offset:u64,thread:thread::ThreadId,
    #[cfg(target_vendor="apple")] barrier: File,
}
impl Inline{
    pub(super) fn open(path:&Path)->io::Result<Option<Self>>{
        let mode=std::env::var("NAZO_FILE_IO").unwrap_or_default();
        let io=match mode.as_str(){
            "inline-native"=>{let mut f=File::options().write(true).open(path)?; f.seek(SeekFrom::End(0))?;FileIo::Direct(f)}
            "inline-full"=>FileIo::CompioFs(runtime(|rt|{eprintln!("file-owner inline-full {:?}",rt.driver_type()); rt.block_on(compio_fs::OpenOptions::new().write(true).open(path))})?),
            "inline-driver"=>FileIo::Driver(driver(|drv|{let f=File::options().write(true).open(path)?;
                drv.attach(f.as_raw_fd())?;eprintln!("file-owner inline-driver {:?}",drv.driver_type()); Ok(Arc::new(f))})?),
            _=>return Ok(None),
        };
        Ok(Some(Self{io,offset:std::fs::metadata(path)?.len(),thread:thread::current().id(),
            #[cfg(target_vendor="apple")]barrier:File::options().write(true).open(path)?}))
    }
    pub(super) fn frame(&mut self,data:Vec<u8>)->io::Result<()>{
        self.check_owner()?;
        let frame=Frame{header:super::frame_header(&data),value:data};
        let len=frame.total_len();
        match &mut self.io{
            FileIo::Direct(f)=>super::write_pair(f,&frame.header,&frame.value)?,
            FileIo::CompioFs(f)=>runtime(|rt|rt.block_on(f.write_vectored_all_at(frame,self.offset)).0)?,
            FileIo::Driver(f)=>driver(|driver|{
                let mut done=0;let mut frame=frame;
                while done<len{
                    let BufResult(result,op)=super::study::complete(driver,op::WriteVectoredAt::new(f.clone(),self.offset+done as u64,frame.slice(done)));
                    frame=op.into_inner().into_inner();
                    match result{
                        Ok(0)=>return Err(io::ErrorKind::WriteZero.into()),
                        Ok(n)=>done+=n,Err(e) if e.kind()==io::ErrorKind::Interrupted=>{},Err(e)=>return Err(e),
                    }
                }
                Ok(())
            })?,
        }
        self.offset+=len as u64;Ok(())
    }
    fn check_owner(&self)->io::Result<()>{
        if self.thread!=thread::current().id(){return Err(io::Error::other("caller-thread WAL study requires a single writer on its opening thread"));}
        Ok(())
    }
    pub(super) fn sync(&mut self)->io::Result<()>{
        self.check_owner()?;
        #[cfg(target_vendor="apple")] { return self.barrier.sync_data(); }
        #[cfg(not(target_vendor="apple"))]
        match &mut self.io{
            FileIo::Direct(f)=>f.sync_data(),
            FileIo::CompioFs(f)=>runtime(|rt|rt.block_on(super::study::fs_sync(f))),
            FileIo::Driver(f)=>driver(|drv|super::study::retry_interrupted(||super::study::complete(drv,op::Sync::new(f.clone(),true)).0.map(|_|()))),
        }
    }
}
