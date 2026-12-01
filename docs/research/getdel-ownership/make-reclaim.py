"""Derive the full-reclamation boundary control from the frozen lifetime driver."""
from pathlib import Path
import sys
s=(Path(__file__).parent/'lifetime.rs').read_text()
def change(old,new):
    global s
    assert s.count(old)==1,old
    s=s.replace(old,new)
change('let engine = match','let setup_start = cpu(libc::CLOCK_PROCESS_CPUTIME_ID);\n    let engine = match')
change('let finished = Barrier', 'let retained = Barrier::new(workers + 1);\n    let resume = Barrier::new(workers + 1);\n    let finished = Barrier')
change('let mut all = histogram();','let mut all = histogram();\n    let mut reclaimed = histogram();\n    let mut drain_cpu = 0;')
change('let (before, after, proc_cpu)', 'let (before, middle, after, setup_cpu, proc_cpu)')
change('handles.push(scope.spawn', 'let (retained,resume) = (&retained,&resume);\n            handles.push(scope.spawn')
change('''                let mut held = Vec::new();
                if op == "hold" {
                    held.resize_with(count, Vec::<u8>::new);
                    held.clear();
                }''','''                let mut tail = histogram();
                // Profiling storage is prepared equally on both arms.
                let mut starts = Vec::with_capacity(if stride == 0 {0} else {count.div_ceil(stride)});
                let mut held = Vec::new();''')
change('let cpu0 = cpu(libc::CLOCK_THREAD_CPUTIME_ID);','''let cpu0 = cpu(libc::CLOCK_THREAD_CPUTIME_ID);
                // The return-slot allocation and first writes are both charged.
                if op=="hold" { held.reserve_exact(count); }''')
change('h.record(t.elapsed().as_nanos().max(1) as u64).unwrap();','''let elapsed=t.elapsed().as_nanos().max(1) as u64;
                        h.record(elapsed).unwrap();
                        if op=="hold" { starts.push(t); } else { tail.record(elapsed).unwrap(); }''')
change('drop(black_box(held));','''retained.wait(); resume.wait();
                let clean0 = cpu(libc::CLOCK_THREAD_CPUTIME_ID);
                if op=="hold" {
                    if stride==0 { drop(black_box(held)); }
                    else {
                        for (j,v) in held.into_iter().enumerate() {
                            drop(v);
                            if j%stride==0 {
                                tail.record(starts[j/stride].elapsed().as_nanos().max(1) as u64).unwrap();
                            }
                        }
                    }
                }
                drop(starts);''')
change('(cpu1 - cpu0, cpu2 - cpu0, inner, full, h)','(cpu1 - cpu0, cpu2 - cpu0, inner, full, h,tail,cpu2-clean0)')
change('go.wait();\n        finished.wait();','go.wait();\n        retained.wait(); let middle=usage(); resume.wait();\n        finished.wait();')
change('let (ci, cf, wi, wf, h)', 'let (ci, cf, wi, wf, h, tail, clean)')
change('all.add(h).unwrap();','all.add(h).unwrap(); reclaimed.add(tail).unwrap(); drain_cpu+=clean;')
change('(before, after, pc)', '(before, middle, after, p0-setup_start, pc)')
change('    println!(', '    drop(engine);\n    let whole=cpu(libc::CLOCK_PROCESS_CPUTIME_ID)-setup_start;\n    println!(')
change('"process_ns":proc_cpu,','''"process_ns":proc_cpu,"setup_process_ns":setup_cpu,"incl_oracle_process_ns":whole,
        "retained_memory":middle,"cleanup_worker_ns":drain_cpu,
        "release_samples":reclaimed.len(),"release_p95":reclaimed.value_at_quantile(0.95),
        "release_p99":reclaimed.value_at_quantile(0.99),"release_p999":reclaimed.value_at_quantile(0.999),''')
Path(sys.argv[1]).write_text(s)
