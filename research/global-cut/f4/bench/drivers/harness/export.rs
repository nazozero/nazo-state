// Reuse the same fixture and openers as the recovery control.
#[allow(dead_code)]
mod same_fixture {
    include!("recovery.rs");
    use std::io::{BufWriter,Write};
    fn copy<T>(output:&Path,open:impl FnOnce()->T,read:impl Fn(&T,&[u8],&mut BufWriter<fs::File>)) {
        let c=cpu(); let t=Instant::now(); let db=open(); let opened=t.elapsed().as_nanos();
        let mut dest=BufWriter::with_capacity(65536,fs::File::create_new(output).unwrap());
        for i in 0..N {
            let k=key(i);dest.write_all(&k).unwrap();read(&db,&k,&mut dest);
        }
        dest.flush().unwrap();dest.get_ref().sync_all().unwrap();drop(dest);drop(db);
        let total=t.elapsed().as_nanos();let used=cpu()-c;
        println!("{}",serde_json::json!({"open_ns":opened,"total_ns":total,"cpu_ns":used,"peak_kib":kb("/proc/self/status","VmHWM:"),"keys":N}));
    }
    pub fn export() {
        let args:Vec<_>=env::args().collect();let dir=Path::new(&args[2]);let dest=Path::new(&args[3]);
        match args[1].as_str(){
            "generic"|"explicit"=>copy(dest,||{
                let path=dir.join("nazo");let clock=FixedClock::new();
                if args[1]=="generic"{Db::open_with_shards_and_clock(&path,64,clock)}else{Db::open_bytes_with_shards_and_clock(&path,64,clock)}.unwrap()
            },|db,k,out| db.read(k,|v|out.write_all(v.unwrap()).unwrap()).unwrap()),
            "kevy"=>copy(dest,||kevy(&dir.join("kevy")),|db,k,out|db.get_with(k,|v|out.write_all(v.unwrap()).unwrap()).unwrap()),
            _=>panic!("unknown arm"),
        }
    }
}
fn main(){same_fixture::export()}

