//! The Linux research layout keeps payloads in [PAGE, edge) and advances
//! real EOF with frame headers. The active and spare names exchange only
//! after the complete replacement generation was synced.
use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

pub(crate) const MAGIC: &[u8; 8] = b"NZSPLT01";
pub(crate) const PAGE: u64 = 4096;
pub(crate) const EXTERNAL: u64 = 1 << 63;
pub(crate) const TEMP: &str = "state.start";
pub(crate) const SPARE: &str = "state.spare";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layout {
    Inline,
    Split { capacity: u64, filled: bool },
}

#[derive(Clone, Copy)]
pub(crate) struct Pool {
    pub(crate) edge: u64,
    pub(crate) pos: u64,
    pub(crate) generation: u64,
}

pub(crate) fn invalid(s: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData,s)
}

impl Layout {
    pub(crate) fn env() -> io::Result<Self> {
        let kind=std::env::var("NAZO_BOUNDARY_LAYOUT").unwrap_or_else(|_| "inline".into());
        if kind=="inline" { return Ok(Self::Inline); }
        let capacity=std::env::var("NAZO_BOUNDARY_CAPACITY").ok().and_then(|s|s.parse::<u64>().ok())
            .filter(|&n| (PAGE..=1024*1024*1024).contains(&n) && n.is_multiple_of(PAGE))
            .ok_or_else(|| invalid("invalid physical payload capacity"))?;
        let filled=match kind.as_str() {
            "sparse"=>false,
            "filled"=>true,
            _=>return Err(invalid("unknown layout")),
        };
        Ok(Self::Split{capacity,filled})
    }

    pub(crate) fn prepare(self,f:&mut File,active:Option<&File>,generation:u64)->io::Result<Pool>{
        let Self::Split{capacity,filled}=self else {return Err(invalid("split layout required"));};
        let edge=PAGE+capacity;
        if let Some(active)=active {
            let a=active.metadata()?;
            let b=f.metadata()?;
            if (a.dev(),a.ino())==(b.dev(),b.ino()) {return Err(invalid("spare aliases active inode"));}
        }
        // Only the unreachable generation can be reset. Retained positions
        // are not live until their new descriptor has actually extended EOF.
        let reusable=filled && f.metadata()?.len()>=edge &&
            self.read_header_at(f).is_ok();
        if !reusable {
            f.set_len(0)?;
        }
        f.set_len(edge)?;
        if filled && !reusable {
            let bytes=[0xa5;65536];
            f.seek(SeekFrom::Start(PAGE))?;
            let mut remaining=capacity;
            while remaining>0 {
                let n=remaining.min(bytes.len() as u64) as usize;
                f.write_all(&bytes[..n])?;
                remaining-=n as u64;
            }
        }
        let mut h=[0;28];
        h[..8].copy_from_slice(MAGIC);
        h[8..16].copy_from_slice(&capacity.to_le_bytes());
        h[16..24].copy_from_slice(&generation.to_le_bytes());
        let crc=crc32fast::hash(&h[..24]);
        h[24..].copy_from_slice(&crc.to_le_bytes());
        f.write_all_at(&h,0)?;
        f.seek(SeekFrom::Start(edge))?;
        Ok(Pool{edge,pos:PAGE,generation})
    }

    pub(crate) fn read_header_at(self,f:&File)->io::Result<Pool>{
        let Self::Split{capacity,..}=self else {return Err(invalid("split layout required"));};
        let mut h=[0;28];
        f.read_exact_at(&mut h,0).map_err(|e|if e.kind()==io::ErrorKind::UnexpectedEof {invalid("short split header")}else{e})?;
        let encoded=u64::from_le_bytes(h[8..16].try_into().unwrap());
        let generation=u64::from_le_bytes(h[16..24].try_into().unwrap());
        let crc=u32::from_le_bytes(h[24..].try_into().unwrap());
        if &h[..8]!=MAGIC || encoded!=capacity || generation==0 || crc!=crc32fast::hash(&h[..24]) ||
            f.metadata()?.len()<PAGE+capacity {
            return Err(invalid("invalid split header, generation or geometry"));
        }
        Ok(Pool{edge:PAGE+capacity,pos:PAGE,generation})
    }
}

impl Pool {
    pub(crate) fn place(&mut self,f:&File,payload:&[u8])->io::Result<bool> {
        let bytes=payload.len() as u64;
        if bytes>self.edge-self.pos {return Ok(false);}
        f.write_all_at(payload,self.pos)?;
        self.pos+=bytes;
        Ok(true)
    }

    pub(crate) fn reader<'a>(&self,f:&'a File)->PayloadReader<'a> {
        PayloadReader {file:f,next:PAGE,edge:self.edge}
    }

}

pub(crate) struct PayloadReader<'a> {
    file:&'a File,
    next:u64,
    edge:u64,
}
impl Read for PayloadReader<'_> {
    fn read(&mut self,dst:&mut [u8])->io::Result<usize>{
        let count=(self.edge-self.next).min(dst.len() as u64) as usize;
        let n=self.file.read_at(&mut dst[..count],self.next)?;
        self.next+=n as u64;
        Ok(n)
    }
}

pub(crate) fn file(p:&Path)->io::Result<File> {
    OpenOptions::new().read(true).write(true).create(true).truncate(false)
        .custom_flags(libc::O_NOFOLLOW).open(p)
}

pub(crate) fn exchange(a:&Path,b:&Path)->io::Result<()> {
    let a=CString::new(a.as_os_str().as_bytes()).map_err(|_|invalid("invalid active path"))?;
    let b=CString::new(b.as_os_str().as_bytes()).map_err(|_|invalid("invalid spare path"))?;
    // SAFETY: both CString pointers are valid for the duration of the call.
    let result=unsafe {libc::renameat2(libc::AT_FDCWD,a.as_ptr(),libc::AT_FDCWD,b.as_ptr(),libc::RENAME_EXCHANGE)};
    if result<0 { return Err(io::Error::last_os_error()); }
    Ok(())
}
