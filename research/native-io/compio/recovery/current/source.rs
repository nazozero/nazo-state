enum Backend<'f>{
    Stock(&'f mut File), Matched(File), Full(compio_fs::File), Driver(SharedFd<File>)
}
pub struct Source<'f>{backend:Backend<'f>,offset:u64,reads:u64}
struct SynchronousRead;
impl Drop for SynchronousRead{
    fn drop(&mut self){
        // We never unwind a live operation into the caller that owns its buffer.
        if std::thread::panicking(){std::process::abort();}
    }
}
impl<'f> Source<'f>{
    pub fn open(f:&'f mut File)->io::Result<Self>{
        let mode=std::env::var("NAZO_REPLAY_IO").unwrap_or_default();
        let backend=match mode.as_str(){
            ""|"stock"=>Backend::Stock(f),
            "matched"=>Backend::Matched(reopen(f,false)?),
            "full"=>Backend::Full(runtime(|rt|{
                let file=reopen(f,true)?;rt.attach(file.as_raw_fd())?;Ok(full_file(file))
            })?),
            "driver"=>Backend::Driver(driver(|drv|{
                let file=reopen(f,true)?;drv.attach(file.as_raw_fd())?;Ok(SharedFd::new(file))
            })?),
            _=>return Err(io::Error::other("unknown replay method")),
        };
        Ok(Self{backend,offset:0,reads:0})
    }
    pub fn report(&self,borrow_frames:u64,borrow_bytes:u64,stream_frames:u64,stream_bytes:u64){
        let backend=match &self.backend{
            Backend::Stock(_)=>"stock".into(),Backend::Matched(_)=>"matched".into(),
            Backend::Full(_)=>runtime(|r|Ok(format!("full-{:?}",r.driver_type()))).unwrap(),
            Backend::Driver(_)=>driver(|d|Ok(format!("driver-{:?}",d.driver_type()))).unwrap()
        };
        eprintln!("SCAN {backend} {} {} {borrow_frames} {borrow_bytes} {stream_frames} {stream_bytes}",self.reads,self.offset);
    }
}
impl Read for Source<'_>{
    fn read(&mut self,dst:&mut[u8])->io::Result<usize>{
        if dst.is_empty(){return Ok(0)}
        let offset=self.offset;
        let result=match &mut self.backend{
            Backend::Stock(file)=>file.read(dst),
            Backend::Matched(file)=>{
                #[cfg(unix)]{use std::os::unix::fs::FileExt;file.read_at(dst,offset)}
                #[cfg(windows)]{use std::os::windows::fs::FileExt;file.seek_read(dst,offset)}
            }
            Backend::Full(file)=>{
                runtime(|rt|{
                    let _scope=SynchronousRead;
                    // The blocking call owns dst exclusively through terminal completion.
                    // Neither the reference nor a future can escape. Unwinding aborts.
                    let buf:&'static mut [u8]=unsafe{std::slice::from_raw_parts_mut(dst.as_mut_ptr(),dst.len())};
                    let BufResult(result,_buf)=rt.block_on(file.read_at(buf,offset));
                    result
                })
            }
            Backend::Driver(file)=>{
                driver(|drv|{
                    let _scope=SynchronousRead;
                    // As above. A poll error cannot relinquish the buffer while its key is pending.
                    let buf:&'static mut [u8]=unsafe{std::slice::from_raw_parts_mut(dst.as_mut_ptr(),dst.len())};
                    let mut entry=drv.push(op::ReadAt::new(file.clone(),offset,buf));
                    loop{match entry{
                        PushEntry::Ready(BufResult(result,_op))=>return result,
                        PushEntry::Pending(key)=>{
                            loop{match drv.poll(None){
                                Ok(())=>break,Err(e) if e.kind()==io::ErrorKind::Interrupted=>continue,
                                Err(_)=>std::process::abort(),
                            }}
                            entry=drv.pop(key);
                        }
                    }}
                })
            }
        };
        if let Ok(n)=result{self.offset+=n as u64;self.reads+=1;}
        result
    }
}
