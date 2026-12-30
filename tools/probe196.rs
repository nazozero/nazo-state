// Standalone Linux probe, linked against each release's own optimized libraries.
use nazo_state::{ByteStore, DurableStore, MemoryIntrospection};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use std::{fs, hint::black_box, sync::Barrier, thread, time::Instant};

fn cpu() -> u64 {
    fs::read_to_string("/proc/thread-self/schedstat").unwrap()
        .split_whitespace().next().unwrap().parse().unwrap()
}

fn report(name: &str, mut lat: Vec<u64>, wall: u128, cost: u64) {
    lat.sort_unstable();
    let n = lat.len();
    let p = |q: usize| lat[(n*q).div_ceil(1000)-1];
    println!("{} {} {} {} {} {}", name, n as u128*1_000_000_000/wall, cost as f64/n as f64, p(500), p(990), p(999));
}

fn sample(name: &str, n: usize, mut call: impl FnMut(usize) -> Vec<u8>) {
    for i in 0..(n/10).max(8) {
        let result = call(i);
        assert!(!result.is_empty() && result[0] != b'-');
    }
    let mut lat = Vec::with_capacity(n);
    let cost = cpu();
    let t = Instant::now();
    for i in 0..n {
        let start = Instant::now();
        let result = call(i);
        lat.push(start.elapsed().as_nanos() as u64);
        assert!(!result.is_empty() && result[0] != b'-');
        drop(black_box(result));
    }
    report(name, lat, t.elapsed().as_nanos(), cpu()-cost);
}

fn embedded() {
    let store = ByteStore::new(8);
    let db = EmbeddedCommands::memory(&store);
    let mut c = db.connect(RespVersion::Resp2);
    let keys: Vec<_> = (0..2048u32).map(u32::to_be_bytes).collect();
    let values = [[b'x';64],[b'y';64]];
    let ok = b"+OK\r\n";
    let one = b":1\r\n";
    for (id,k) in keys.iter().enumerate() {
        assert_eq!(c.command(&[b"SET",k,&values[0]]).unwrap(),ok);
        assert_eq!(c.command(&[b"HSET",b"h",k,k]).unwrap(),one);
        assert_eq!(c.command(&[b"SADD",b"s",k]).unwrap(),one);
        assert_eq!(c.command(&[b"ZADD",b"z",(id+1).to_string().as_bytes(),k]).unwrap(),one);
    }
    let value = [b"$64\r\n".as_slice(),&values[0],b"\r\n"].concat();
    let frame = b"*2\r\n$3\r\nGET\r\n$4\r\n\0\0\0\0\r\n";
    assert_eq!(c.request(frame).unwrap(),value);
    assert_eq!(c.command(&[b"GET",b"missing"]).unwrap(),b"$-1\r\n");
    let key = |i:usize| &keys[(i*397)%2048];
    let n=100000;
    sample("GET",n, |i|c.command(&[b"GET",key(i)]).unwrap());
    sample("GET-miss",n, |_|c.command(&[b"GET",b"missing"]).unwrap());
    sample("GET-wire",n, |_|c.request(frame).unwrap());
    sample("EXISTS",n, |i|c.command(&[b"EXISTS",key(i)]).unwrap());
    sample("STRLEN",n, |i|c.command(&[b"STRLEN",key(i)]).unwrap());
    sample("MGET",n, |i|c.command(&[b"MGET",key(i),b"missing",key(i+1)]).unwrap());
    sample("SET",n, |i|c.command(&[b"SET",b"write",&values[i%2]]).unwrap());
    assert_eq!(c.command(&[b"GET",b"write"]).unwrap(),[b"$64\r\n".as_slice(),&values[1],b"\r\n"].concat());
    sample("HGET",n, |_|c.command(&[b"HGET",b"h",&keys[0]]).unwrap());
    sample("HSET",n, |i|c.command(&[b"HSET",b"dest",b"f",&values[i%2]]).unwrap());
    sample("SISMEMBER",n, |i|c.command(&[b"SISMEMBER",b"s",key(i)]).unwrap());
    sample("ZSCORE",n, |i|c.command(&[b"ZSCORE",b"z",key(i)]).unwrap());
    {
        let mut reader=db.connect(RespVersion::Resp3);
        assert_eq!(reader.command(&[b"CLIENT",b"TRACKING",b"ON"]).unwrap(),ok);
        sample("GET-track",n, |i|reader.command(&[b"GET",key(i)]).unwrap());
        sample("TRACK-cycle",4000, |i|{
            let _ = reader.command(&[b"GET",b"write"]).unwrap();
            assert_eq!(c.command(&[b"SET",b"write",&values[i%2]]).unwrap(),ok);
            reader.drain_pushes().unwrap()
        });
    }
    for (cmd,k) in [("SSCAN","s"),("HSCAN","h"),("ZSCAN","z")] {
        for cnt in ["8","2048"] {
            sample(&format!("{cmd}/{cnt}"),if cnt=="8"{800}else{100}, |_|c.command(&[cmd.as_bytes(),k.as_bytes(),b"0",b"COUNT",cnt.as_bytes()]).unwrap());
        }
    }
    for (cmd,k) in [("SRANDMEMBER","s"),("HRANDFIELD","h"),("ZRANDMEMBER","z")] {
        for cnt in ["8","2047","-2047"] {
            sample(&format!("{cmd}/{cnt}"),100, |_|c.command(&[cmd.as_bytes(),k.as_bytes(),cnt.as_bytes()]).unwrap());
        }
    }
}

fn group<const N:usize>(case:&str, size:usize) {
    let dir=std::env::temp_dir().join(format!("group196-{}-{case}-{size}",std::process::id()));
    fs::create_dir(&dir).unwrap();
    let db=DurableStore::open_with_shards(&dir,N).unwrap();
    let keys:[Vec<u8>;N]=std::array::from_fn(|i|{
        let (id,shard)=match case {
            "same-key"=>(0,0),
            "one-shard"=>(i,0),
            "cross-shard"=>(i,i),
            _=>(i%2,i%2),
        };
        (0..).map(|j|format!("slot:{id}:{j:04}").into_bytes()).find(|k|db.key_shard(k)==Some(shard)).unwrap()
    });
    let count:usize=if size==64{128}else{48};
    let gate=Barrier::new(N);
    let data=thread::scope(|scope|{
        let mut handles=Vec::new();
        for (i,key) in keys.iter().enumerate() {
            let (db,gate)=(&db,&gate);
            handles.push(scope.spawn(move || {
                let mut bytes=vec![i as u8;size];
                let mut lat=Vec::with_capacity(count);
                gate.wait();
                let cost=cpu();
                let start=Instant::now();
                for j in 0..count {
                    bytes[1]=j as u8;
                    let t=Instant::now();
                    db.put(key,&bytes,None).unwrap();
                    lat.push(t.elapsed().as_nanos() as u64);
                }
                (start,Instant::now(),cpu()-cost,lat)
            }));
        }
        handles.into_iter().map(|h|h.join().unwrap()).collect::<Vec<_>>()
    });
    let wall=data.iter().map(|r|r.1).max().unwrap().duration_since(data.iter().map(|r|r.0).min().unwrap());
    let cost=data.iter().map(|r|r.2).sum();
    let lat=data.into_iter().flat_map(|r|r.3).collect();
    db.checkpoint().unwrap();
    drop(db);
    let reopened=DurableStore::open_with_shards(&dir,N).unwrap();
    for key in &keys {
        reopened.read(key,|v|{
            let v=v.unwrap();
            assert_eq!(key,&keys[v[0] as usize]);
            let mut expected=vec![v[0];size];
            expected[1]=(count-1) as u8;
            assert_eq!(v,expected);
        }).unwrap();
    }
    drop(reopened);
    fs::remove_dir_all(dir).unwrap();
    report(&format!("{case}/{size}"),lat,wall.as_nanos(),cost);
}


// Read ten pre-encoded batches from the driver, then signal each measured round.
fn tcp(addr: &str, clients:usize) {
    use std::io::{Read,Write};
    use std::net::TcpStream;
    let mut jobs=Vec::new();
    let mut input=std::io::stdin().lock();
    let mut receive=||{
        let mut size=[0u8;4];
        input.read_exact(&mut size).unwrap();
        let mut buf=vec![0u8;u32::from_be_bytes(size) as usize];
        input.read_exact(&mut buf).unwrap();
        buf
    };
    for _ in 0..clients {
        let mut s=TcpStream::connect(addr).unwrap();
        s.set_nodelay(true).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
        let init=receive();
        let ans=receive();
        if !init.is_empty() {
            s.write_all(&init).unwrap();
            let mut buf=vec![0;ans.len()];
            s.read_exact(&mut buf).unwrap();
            assert_eq!(buf,ans);
        }
        let mut batches=Vec::new();
        for _ in 0..10 {batches.push((receive(),receive()));}
        jobs.push((s,batches));
    }
    drop(receive);
    drop(input);
    println!("ready");
    for line in std::io::stdin().lines() {
        let n:usize=line.unwrap().trim().parse().unwrap();
        let gate=Barrier::new(clients);
        let data=thread::scope(|scope| {
            let mut handles=Vec::new();
            for (s,batches) in &mut jobs {
                let gate=&gate;
                handles.push(scope.spawn(move|| {
                    let mut buf=Vec::with_capacity(131072);
                    let mut lat=Vec::with_capacity(n);
                    gate.wait();
                    let start=Instant::now();
                    for j in 0..n {
                        let (q,a)=&batches[j%10];
                        let t=Instant::now();
                        s.write_all(q).unwrap();
                        buf.resize(a.len(),0);
                        s.read_exact(&mut buf).unwrap();
                        assert_eq!(&buf,a);
                        lat.push(t.elapsed().as_nanos() as u64);
                    }
                    (start,Instant::now(),lat)
                }));
            }
            handles.into_iter().map(|h|h.join().unwrap()).collect::<Vec<_>>()
        });
        let wall=data.iter().map(|r|r.1).max().unwrap().duration_since(data.iter().map(|r|r.0).min().unwrap());
        report("batch",data.into_iter().flat_map(|r|r.2).collect(),wall.as_nanos(),0);
    }
}

fn main(){
    let a:Vec<_>=std::env::args().collect();
    if a.len()==3 {
        return tcp(&a[1],a[2].parse().unwrap());
    }
    if let Some(arg)=std::env::args().nth(1) {
        let size=arg.parse().unwrap();
        for mode in ["same-key","one-shard","cross-shard"] {group::<4>(mode,size);}
        group::<8>("two-hot-keys",size);
    } else {embedded();}
}
