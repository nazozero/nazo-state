from pathlib import Path
p=Path('meter.rs');s=p.read_text()
a=' assert!(space.is_power_of_two()';assert a in s
s=s.replace(a,''' let repeat:usize=env::var("GET_REPETITIONS").ok().map(|s|s.parse().unwrap()).unwrap_or(1);assert!((1..=16).contains(&repeat) && (repeat==1 || op=="GET"));
'''+a)
a='Vec::with_capacity(worker.batches.len());';assert a in s;s=s.replace(a,'Vec::with_capacity(worker.batches.len()*repeat);')
a='for b in &worker.batches{let t=Instant';assert a in s;s=s.replace(a,'for b in worker.batches.iter().cycle().take(worker.batches.len()*repeat){let t=Instant')
s=s.replace(' println!("OK {total}', ' let total=total*repeat;println!("OK {total}');Path('repeat.rs').write_text(s)
