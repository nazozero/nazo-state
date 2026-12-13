
#[cfg(test)]
thread_local! { static HITS:Cell<[usize;8]> = const{Cell::new([0;8])}; }
#[cfg(test)]
pub(crate) fn h_mark(i: usize) { HITS.update(|mut a|{a[i]+=1;a}); }

#[test]
fn count_observation_entries() {
    use crate::{EmbeddedCommands,resp_codec::RespVersion};
    let s=nazo_state::ByteStore::new(16);
    let app=EmbeddedCommands::memory(&s);
    for version in [RespVersion::Resp2,RespVersion::Resp3] {
        let mut c=app.connect(version);
        let rows:&[(&str,&[&[u8]])]=&[
            ("set",&[b"SET",b"k",b"result"]),
            ("get",&[b"GET",b"k"]),
            ("mget",&[b"MGET",b"k",b"n"]),
            ("bad",&[b"GET"]),
            ("multi",&[b"MULTI"]),
            ("queued",&[b"GET",b"k"]),
            ("exec",&[b"EXEC"]),
            ("lua",&[b"EVAL",b"return redis.call('GET', KEYS[1])",b"1",b"k"]),
            ("wrong",&[b"INCR",b"k"]),
            ("absent",&[b"notacommand"]),
        ];
        for &(name,args) in rows {
            HITS.set([0;8]);
            let data=c.command(args).unwrap();
            let counts=HITS.get();
            assert_eq!(data[0]==b'-',matches!(name,"bad"|"wrong"|"absent"),"{name} {data:?}");
            if name=="get" || name=="lua" {assert_eq!(data,b"$6\r\nresult\r\n");}
            if name=="queued" {assert_eq!(data,b"+QUEUED\r\n");}
            if name=="exec" {assert_eq!(data,b"*1\r\n$6\r\nresult\r\n");}
            if matches!(name,"get"|"set"|"mget") {assert_eq!((counts[1],counts[3]),(1,1));}
            println!("OBS-H {:?} {} {:?} {:?}",version,name,counts,data);
        }
    }
}
