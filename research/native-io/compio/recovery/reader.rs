//! Ordinary recovery study. Each arm transfers the same blocks into the same parser.
use compio_buf::{BufResult,IntoInner};
use compio_driver::{op,AsRawFd,Proactor,PushEntry,SharedFd};
use compio_io::AsyncReadAt;
use compio_runtime::Runtime;
use std::{cell::RefCell,fs::File,io::{self,Read}};
thread_local!{
    static RT:RefCell<Option<Runtime>>=const{RefCell::new(None)};
    static DRV:RefCell<Option<Proactor>>=const{RefCell::new(None)};
}
fn runtime<T>(f:impl FnOnce(&Runtime)->io::Result<T>)->io::Result<T>{
    RT.with(|c|{let mut slot=c.try_borrow_mut().map_err(io::Error::other)?;
        if slot.is_none(){*slot=Some(Runtime::new()?);}
        f(slot.as_ref().unwrap())})
}
fn driver<T>(f:impl FnOnce(&mut Proactor)->io::Result<T>)->io::Result<T>{
    DRV.with(|c|{let mut slot=c.try_borrow_mut().map_err(io::Error::other)?;
        if slot.is_none(){*slot=Some(Proactor::new()?);}
        f(slot.as_mut().unwrap())})
}
#[cfg(unix)]
fn reopen(file:&File,_overlapped:bool)->io::Result<File>{file.try_clone()}
#[cfg(windows)]
fn reopen(file:&File,overlapped:bool)->io::Result<File>{
    use std::os::windows::io::{AsRawHandle,FromRawHandle,RawHandle};
    #[link(name="kernel32")]unsafe extern "system"{fn ReOpenFile(file:RawHandle,access:u32,share:u32,flags:u32)->RawHandle;}
    let handle=unsafe{ReOpenFile(file.as_raw_handle(),0x8000_0000,7,if overlapped{0x4000_0000}else{0})};
    if handle as isize == -1{return Err(io::Error::last_os_error());}
    Ok(unsafe{File::from_raw_handle(handle)})
}
#[cfg(unix)]
fn full_file(file:File)->compio_fs::File{
    use std::os::fd::{IntoRawFd,FromRawFd};
    // Runtime::attach completed before transfer of the unique descriptor.
    unsafe{compio_fs::File::from_raw_fd(file.into_raw_fd())}
}
#[cfg(windows)]
fn full_file(file:File)->compio_fs::File{
    use std::os::windows::io::{IntoRawHandle,FromRawHandle};
    // This newly reopened OVERLAPPED handle was attached to exactly this runtime.
    unsafe{compio_fs::File::from_raw_handle(file.into_raw_handle())}
}
enum Backend{Native(File),Full(compio_fs::File),Driver(SharedFd<File>)}
pub(super) struct Reader{backend:Backend,buf:Vec<u8>,used:usize,valid:usize,offset:u64,copies:u64,fills:u64}
impl Reader{
    pub(super) fn open(original:&File)->io::Result<Option<Self>>{
        let mode=std::env::var("NAZO_REPLAY_IO").unwrap_or_default();
        let backend=match mode.as_str(){
            ""|"stock"=>return Ok(None),
            "matched"=>Backend::Native(reopen(original,false)?),
            "full"=>Backend::Full(runtime(|rt|{
                let file=reopen(original,true)?;rt.attach(file.as_raw_fd())?;
                Ok(full_file(file))
            })?),
            "driver"=>Backend::Driver(driver(|drv|{
                let file=reopen(original,true)?;drv.attach(file.as_raw_fd())?;
                Ok(SharedFd::new(file))
            })?),
            _=>return Err(io::Error::other("unknown recovery backend"))
        };
        let cap:usize=std::env::var("NAZO_REPLAY_BUFFER").unwrap_or_else(|_|"8192".into()).parse().map_err(io::Error::other)?;
        if !(1..=1024*1024).contains(&cap){return Err(io::Error::other("invalid read window"));}
        Ok(Some(Self{backend,buf:vec![0;cap],used:0,valid:0,offset:0,copies:0,fills:0}))
    }
    fn fill(&mut self)->io::Result<()>{
        let offset=self.offset;
        loop{
            let result=match &self.backend{
                Backend::Native(f)=>{
                    #[cfg(unix)]{use std::os::unix::fs::FileExt;f.read_at(&mut self.buf,offset)}
                    #[cfg(windows)]{use std::os::windows::fs::FileExt;f.seek_read(&mut self.buf,offset)}
                }
                Backend::Full(f)=>{
                    let buf=std::mem::take(&mut self.buf);
                    let BufResult(result,buf)=runtime(|rt|Ok(rt.block_on(f.read_at(buf,offset))))?;
                    self.buf=buf;result
                }
                Backend::Driver(f)=>{
                    let buf=std::mem::take(&mut self.buf);
                    let BufResult(result,op)=driver(|drv|{
                        let mut e=drv.push(op::ReadAt::new(f.clone(),offset,buf));
                        loop{match e{PushEntry::Ready(r)=>return Ok(r),PushEntry::Pending(key)=>{
                            loop{match drv.poll(None){Ok(())=>break,Err(e)if e.kind()==io::ErrorKind::Interrupted=>{},Err(e)=>{eprintln!("terminal read unavailable: {e}");std::process::abort()}}}
                            e=drv.pop(key)
                        }}}
                    })?;
                    self.buf=op.into_inner();result
                }
            };
            match result{
                Ok(n)=>{self.used=0;self.valid=n;self.offset+=n as u64;self.fills+=1;return Ok(())}
                Err(e)if e.kind()==io::ErrorKind::Interrupted=>continue,
                Err(e)=>return Err(e)
            }
        }
    }
}
impl Read for Reader{
    fn read(&mut self,out:&mut[u8])->io::Result<usize>{
        if out.is_empty(){return Ok(0)}
        if self.used==self.valid{self.fill()?;}
        let n=out.len().min(self.valid-self.used);
        out[..n].copy_from_slice(&self.buf[self.used..self.used+n]);
        self.used+=n;self.copies+=n as u64;Ok(n)
    }
}
impl Drop for Reader{
    fn drop(&mut self){
        if std::env::var_os("NAZO_REPLAY_TRACE").is_some(){
            let backend=match &self.backend{Backend::Native(_)=>"matched".to_owned(),Backend::Full(_)=>runtime(|r|Ok(format!("full-{:?}",r.driver_type()))).unwrap(),Backend::Driver(_)=>driver(|d|Ok(format!("driver-{:?}",d.driver_type()))).unwrap()};
            eprintln!("SCAN {backend} {} {} {}",self.fills,self.offset,self.copies)
        }
    }
}
