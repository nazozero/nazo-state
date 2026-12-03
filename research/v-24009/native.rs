use nazo_state::WriteStore;
use serde::{Deserialize,Deserializer,Serialize};
use std::{env,fs::{self,File},io,os::fd::AsRawFd,path::Path,sync::Mutex};

static EVENTS:Mutex<Vec<String>>=Mutex::new(Vec::new());
#[derive(Serialize)]
struct Owner(u8,#[serde(skip)] File);
impl<'de> Deserialize<'de> for Owner {
    fn deserialize<D:Deserializer<'de>>(d:D)->Result<Self,D::Error>{
        let id=u8::deserialize(d)?;
        let f=File::open(env::var_os("V_LEASE").unwrap()).map_err(serde::de::Error::custom)?;
        f.try_lock().map_err(serde::de::Error::custom)?;
        EVENTS.lock().unwrap().push(format!("construct:{id}"));
        Ok(Self(id,f))
    }
}
impl Drop for Owner {
    fn drop(&mut self){
        assert!(self.1.as_raw_fd()>=0);
        EVENTS.lock().unwrap().push(format!("drop:{}",self.0));
    }
}
fn main()->io::Result<()>{
    let args:Vec<_>=env::args().collect();
    let dir=Path::new(&args[1]);let expected=&args[2];
    let res=WriteStore::<u8,Owner>::open(dir);
    assert_eq!(res.err().unwrap().kind(),io::ErrorKind::InvalidData);
    let got=EVENTS.lock().unwrap().join(",");
    assert_eq!(&got,expected);
    for p in [std::path::PathBuf::from(env::var_os("V_LEASE").unwrap()),dir.join(".lock")]{
        let f=File::open(p)?;f.try_lock().map_err(io::Error::other)?;
    }
    println!("InvalidData; events=[{got}]; directory and external owner lock reacquired");
    Ok(())
}

