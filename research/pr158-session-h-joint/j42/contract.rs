//! External control only. Never linked into a timed command server.
use nazo_state::{ByteStore,DurableStore,WriteStore};
use nazo_state_server::{EmbeddedCommands,resp_codec::RespVersion};
use std::io::ErrorKind;
use std::path::Path;

fn on(runtime:&EmbeddedCommands<'_>,v:RespVersion,marker:u8) {
    let mut c=runtime.connect(v);
    let mut other=runtime.connect(v);
    let key=b"x\r\n\0\xff";
    let value=vec![marker;16384];
    let mut scratch=value.clone();
    assert_eq!(c.command(&[b"SET",key,&scratch]).unwrap(),b"+OK\r\n");
    scratch.fill(!marker);
    let mut expected=b"$16384\r\n".to_vec();
    expected.extend_from_slice(&value);expected.extend_from_slice(b"\r\n");
    assert_eq!(other.command(&[b"GET",key]).unwrap(),expected);
    let mut field=*b"A\0\xfe";
    assert_eq!(c.command(&[b"MULTI"]).unwrap(),b"+OK\r\n");
    assert_eq!(c.command(&[b"mSeT", &field, &field[1..], &field[..1], b""]).unwrap(),b"+QUEUED\r\n");
    field.fill(b'x');
    assert_eq!(c.command(&[b"EXEC"]).unwrap(),b"*1\r\n+OK\r\n");
    let args = [b"MGET".as_slice(),b"A\0\xfe",b"A",b"A\0\xfe"];
    let expected_many = b"*3\r\n$2\r\n\0\xfe\r\n$0\r\n\r\n$2\r\n\0\xfe\r\n";
    assert_eq!(c.command(&args).unwrap(),expected_many);
    assert_eq!(c.request(b"*4\r\n$4\r\nMGET\r\n$3\r\nA\0\xfe\r\n$1\r\nA\r\n$3\r\nA\0\xfe\r\n").unwrap(),expected_many);
    assert!(c.command(&[b"MSET",key,b"not committed",key]).unwrap().starts_with(b"-ERR"));
    assert_eq!(other.command(&[b"GET",key]).unwrap(),expected);
    let mut wide=vec![b"A\0\xfe".as_slice();4097];
    wide[0]=b"MGET";
    let mut want=b"*4096\r\n".to_vec();
    for _ in 0..4096{want.extend_from_slice(b"$2\r\n\0\xfe\r\n");}
    assert_eq!(c.command(&wide).unwrap(),want);
    // The same backing bytes can appear many times. Count logical lengths, not unique pointers.
    let block=[b'v';65536];
    let mut oversized=vec![&block[..];1027];
    oversized[0]=b"MGET";
    assert_eq!(c.command(&oversized).unwrap_err().kind(),ErrorKind::InvalidInput);
    assert_eq!(c.command(&[]).unwrap_err().kind(),ErrorKind::InvalidInput);
    assert_eq!(c.command(&vec![b"".as_slice();(1<<20)+1]).unwrap_err().kind(),ErrorKind::InvalidInput);
    assert!(c.command(&[b"",key]).unwrap().starts_with(b"-ERR"));
    assert!(c.command(&[b"GET\0",key]).unwrap().starts_with(b"-ERR"));
    assert_eq!(other.command(&[b"GET",key]).unwrap(),expected);
    assert_eq!(c.command(&[b"SET",b"ttl",b"ok",b"PX",b"600000"]).unwrap(),b"+OK\r\n");
}
fn recovered(r:&EmbeddedCommands<'_>,marker:u8){
    let mut c=r.connect(RespVersion::Resp2);
    let mut expected=b"$16384\r\n".to_vec();
    expected.extend_from_slice(&vec![marker;16384]);expected.extend_from_slice(b"\r\n");
    assert_eq!(c.command(&[b"GET",b"x\r\n\0\xff"]).unwrap(),expected);
    assert_eq!(c.command(&[b"MGET",b"A\0\xfe",b"A"]).unwrap(),b"*2\r\n$2\r\n\0\xfe\r\n$0\r\n\r\n");
    let ttl=c.command(&[b"PTTL",b"ttl"]).unwrap();
    let ms=std::str::from_utf8(&ttl[1..ttl.len()-2]).unwrap().parse::<u64>().unwrap();
    assert!((1..=600000).contains(&ms));
}
fn main(){
    let args:Vec<_>=std::env::args().collect();
    let folder=Path::new(&args[1]);
    let marker=args[2].parse().unwrap();
    if args[3]=="write"{
        let memory=ByteStore::new(16);
        let m=EmbeddedCommands::memory(&memory);
        let write=WriteStore::open(folder.join("write")).unwrap();
        let sync=DurableStore::open(folder.join("sync")).unwrap();
        for v in [RespVersion::Resp2,RespVersion::Resp3] {
            on(&m,v,marker);
            on(&EmbeddedCommands::write(&write),v,marker);
            on(&EmbeddedCommands::sync(&sync),v,marker);
        }
        write.sync().unwrap();
        recovered(&m,marker);
    }else{
        let write=WriteStore::open(folder.join("write")).unwrap();
        let sync=DurableStore::open(folder.join("sync")).unwrap();
        recovered(&EmbeddedCommands::write(&write),marker);
        recovered(&EmbeddedCommands::sync(&sync),marker);
    }
}
