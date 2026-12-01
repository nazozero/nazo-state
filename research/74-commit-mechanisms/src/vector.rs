use std::{fs::File,io,os::fd::AsRawFd};

#[derive(Clone,Copy)]
pub(crate) enum Mode { Plain, Vector, DataSync }

impl Mode {
    pub(crate) fn env()->io::Result<Self> {
        match std::env::var("NAZO_MECHANISM").as_deref() {
            Err(_) | Ok("plain") => Ok(Self::Plain),
            Ok("vector") => Ok(Self::Vector),
            Ok("dsync") => Ok(Self::DataSync),
            Ok(_) => Err(io::Error::other("unknown commit mechanism")),
        }
    }
}

fn header(bytes:&[u8])->[u8;20] {
    let len=bytes.len() as u64;
    let mut h=[0;20];
    h[..8].copy_from_slice(&len.to_le_bytes());
    h[8..16].copy_from_slice(&(!len).to_le_bytes());
    h[16..].copy_from_slice(&crc32fast::hash(bytes).to_le_bytes());
    h
}

pub(crate) fn append<'a>(file:&File,payloads:impl IntoIterator<Item=&'a [u8]>,mode:Mode)->io::Result<()> {
    // The independent experiment starts at most eight clients. A larger
    // pending queue is outside this interface's measured domain.
    let mut bodies:[&[u8];8]=[&[];8];
    let mut heads=[[0u8;20];8];
    let mut n=0;
    let mut size=0usize;
    for body in payloads {
        if n==8 {return Err(io::Error::other("experimental iovec capacity exceeded"));}
        bodies[n]=body;
        heads[n]=header(body);
        size=size.checked_add(body.len()+20).ok_or_else(||io::Error::other("iovec length overflow"))?;
        n+=1;
    }
    let mut iov=[libc::iovec{iov_base:std::ptr::null_mut(),iov_len:0};16];
    for i in 0..n {
        iov[2*i]=libc::iovec{iov_base:heads[i].as_ptr().cast_mut().cast(),iov_len:20};
        iov[2*i+1]=libc::iovec{iov_base:bodies[i].as_ptr().cast_mut().cast(),iov_len:bodies[i].len()};
    }
    let flags=if matches!(mode,Mode::DataSync) {libc::RWF_DSYNC} else {0};
    loop {
        // SAFETY: the shared slices outlive the synchronous call; the journal
        // serializes access to its open fd position. No buffer is mutated.
        let wrote=unsafe{libc::pwritev2(file.as_raw_fd(),iov.as_ptr(),(n*2) as i32,-1,flags)};
        if wrote<0 {
            let e=io::Error::last_os_error();
            if e.kind()==io::ErrorKind::Interrupted {continue;}
            return Err(e);
        }
        if wrote as usize!=size {
            // An unknown prefix can be committed. Abort this batch and
            // refuse future work until existing recovery checks the EOF.
            return Err(io::Error::new(io::ErrorKind::WriteZero,"partially written vectored batch"));
        }
        break;
    }
    if flags==0 {file.sync_data()?;}
    Ok(())
}
