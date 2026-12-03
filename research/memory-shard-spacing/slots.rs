// Diagnostic control only. Each worker owns its portion before the starting barrier.
// All business objects are constructed by the same producer and synchronously dropped.
mod fixture {
    #![allow(dead_code)]
    include!("panel.rs");
    pub fn slots(seed:u64,cpus:&[usize]) {
        let n=65536;
        let full=Instant::now();
        let mut markers=Vec::with_capacity(n);
        let mut parts:Vec<Vec<Record>>=(0..cpus.len()).map(|_|Vec::with_capacity(n/cpus.len())).collect();
        for i in 0..n {
            let v=Record::seeded(i,seed);
            markers.push(v.marker());
            parts[i/(n/cpus.len())].push(v);
        }
        let load_ns=full.elapsed().as_nanos();
        let ready=Barrier::new(cpus.len()+1);
        let start=Barrier::new(cpus.len()+1);
        let end=Barrier::new(cpus.len()+1);
        let (wall_ns,cpu_ns,actual)=thread::scope(|scope| {
            let hs:Vec<_>=parts.into_iter().zip(cpus.iter()).map(|(part,&c)|{
                let (ready,start,end)=(&ready,&start,&end);
                scope.spawn(move||{
                    pin(c);
                    let mut v=part.into_iter();
                    let mut sum=0u64;
                    ready.wait();start.wait();
                    for record in &mut v { sum=sum.wrapping_add(black_box(record.marker())); }
                    end.wait();
                    sum
                })
            }).collect();
            ready.wait();let clock=cpu();let time=Instant::now();start.wait();end.wait();
            (time.elapsed().as_nanos(),cpu()-clock,hs.into_iter().map(|h|h.join().unwrap()).collect::<Vec<_>>())
        });
        for (t,got) in actual.into_iter().enumerate(){
            let span=n/cpus.len();
            assert_eq!(got,markers[t*span..(t+1)*span].iter().copied().fold(0u64,u64::wrapping_add));
        }
        println!("{}",serde_json::json!({"ops":n,"verified_keys":n,"wall_ns":wall_ns,"cpu_ns_op":cpu_ns as f64/n as f64,
            "ops_s":n as f64*1e9/wall_ns as f64,"load_ns":load_ns,"lifecycle_ns":full.elapsed().as_nanos()}));
    }
}
fn main() {
    let args:Vec<_>=std::env::args().collect();
    let cpus=args[2].split(',').map(|s|s.parse().unwrap()).collect::<Vec<_>>();
    fixture::slots(args[1].parse().unwrap(),&cpus);
}
