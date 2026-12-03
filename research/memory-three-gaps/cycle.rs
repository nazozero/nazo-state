mod fixture {
    #![allow(dead_code)]
    include!("panel.rs");
    fn mem()->(u64,u64) {
        let s=std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
        let field=|key:&str|s.lines().find_map(|l|l.strip_prefix(key)).unwrap().split_whitespace().next().unwrap().parse().unwrap();
        (field("Rss:"),field("Pss:"))
    }
    fn repeat<B:Backend<Record>>(db:B,seed:u64,cpus:&[usize]) {
        let n=65536;let waves=12;let span=n/cpus.len();
        let start=Barrier::new(cpus.len()+1);let end=Barrier::new(cpus.len()+1);
        let init=Barrier::new(cpus.len()+1);let mut expected=vec![0u64;cpus.len()];
        let mut take_time=0;let mut take_cpu=0;let mut rss=Vec::new();let mut pss=Vec::new();
        let mut peak=0;let begin=Instant::now();let start_cpu=cpu();
        thread::scope(|scope|{
            let workers:Vec<_>=cpus.iter().enumerate().map(|(t,&c)|{
                let (db,start,end,init)=(&db,&start,&end,&init);
                scope.spawn(move||{
                    pin(c);
                    let mut sum=0u64;
                    init.wait();
                    for _ in 0..waves {
                        start.wait();
                        for i in 0..span {sum=sum.wrapping_add(black_box(db.take(&key(t*span+i))));}
                        end.wait();
                    }
                    sum
                })
            }).collect();
            init.wait();
            for w in 0..waves {
                for i in 0..n {
                    let value=Record::seeded(i,seed+w*65537);
                    expected[i/span]=expected[i/span].wrapping_add(value.marker());
                    db.put(key(i),value);
                }
                peak=peak.max(mem().0);
                let ct=cpu();let now=Instant::now();start.wait();end.wait();
                take_time+=now.elapsed().as_nanos();take_cpu+=cpu()-ct;
                for i in 0..n {assert!(!db.present(&key(i)));}
                let (r,s)=mem();rss.push(r);pss.push(s);peak=peak.max(r);
            }
            for (t,w) in workers.into_iter().enumerate(){assert_eq!(w.join().unwrap(),expected[t]);}
        });
        drop(db);
        let (rss_end,pss_end)=mem();
        let life_ns=begin.elapsed().as_nanos();let life_cpu=cpu()-start_cpu;
        let ops=n as u64*waves;
        println!("{}",serde_json::json!({"ops":ops,"waves":waves,"take_ns":take_time,"take_cpu_ns":take_cpu,
            "life_ns":life_ns,"life_cpu_ns":life_cpu,"peak_sample_rss":peak,"after_take_rss":rss,
            "after_take_pss":pss,"after_drop_rss":rss_end,"after_drop_pss":pss_end}));
    }
    pub fn entry(){
        let a:Vec<_>=std::env::args().collect();
        let cpus=a[3].split(',').map(|s|s.parse().unwrap()).collect::<Vec<_>>();
        let seed=a[2].parse().unwrap();
        match a[1].as_str() {
          "nazo"=>repeat(Store::with_shards(0,8),seed,&cpus),
          "kevy"=>repeat(Kevy::open(Config::default().with_shards(8).with_ttl_reaper_manual()).unwrap(),seed,&cpus),
          _=>panic!("invalid engine"),
        }
    }
}
fn main(){fixture::entry()}
