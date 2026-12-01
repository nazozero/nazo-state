use nazo_shadow_research::{Change,Config,ShadowStore};
use serde_json::json;
use std::error::Error;

fn write(db:&ShadowStore<Vec<u8>>,value:u8)->std::io::Result<()>{
    db.transaction([0,1],|_|([Change::set(vec![value;4096]),Change::set(vec![value+1;4096])],()))
}
fn main()->Result<(),Box<dyn Error>>{
    let args:Vec<_>=std::env::args().collect();
    let mode:i32=args[2].parse()?;
    let cfg=Config{slots:16,max_encoded_value:4192,shards:256};
    let db=ShadowStore::open(&args[1],cfg)?;
    write(&db,41)?;
    let arm=unsafe{
        let p=libc::dlsym(libc::RTLD_DEFAULT,c"nazo74_arm".as_ptr());
        assert!(!p.is_null());
        std::mem::transmute::<*mut libc::c_void,unsafe extern "C" fn(i32)>(p)
    };
    let observed=unsafe{
        let p=libc::dlsym(libc::RTLD_DEFAULT,c"nazo74_observed".as_ptr());
        assert!(!p.is_null());
        std::mem::transmute::<*mut libc::c_void,unsafe extern "C" fn()->i32>(p)
    };
    unsafe{arm(mode);}
    let error=write(&db,51).unwrap_err();
    assert_eq!(error.raw_os_error(),Some(libc::EIO));
    let got=unsafe{observed()};
    assert_eq!(mode,got);
    assert!(db.read(&0,|_| panic!("read exposed after error")).is_err());
    assert!(db.transaction([0,1],|_|->([Change<Vec<u8>>;2],()){panic!("callback exposed")}).is_err());
    drop(db);
    let db=ShadowStore::<Vec<u8>>::open(&args[1],cfg)?;
    let recovered=db.read(&0,|v| v.unwrap()[0])?;
    assert!(recovered==41 || recovered==51);
    if mode==2 {assert_eq!(recovered,51);}
    if mode>=3 {assert_eq!(recovered,41);}
    for k in [0u64,1u64]{assert!(db.read(&k,|v|v.unwrap()==&vec![recovered+k as u8;4096])?);}
    println!("{}",json!({"mode":mode,"observed":got,"recovered":recovered,"failed_before_publication":true,"acknowledged_before_fault":1}));
    Ok(())
}

