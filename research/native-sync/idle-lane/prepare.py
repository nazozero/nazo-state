"""Reuse the original sparse 0/4 vs 0/1 public workload with an independently observed WAL count."""
from pathlib import Path
import sys
orig,out=map(Path,sys.argv[1:]);s=orig.read_text()
a="                    pin([182,184][owner as usize]);"
assert s.count(a)==1
s=s.replace(a,'''                    let mask=std::env::var("SPARSE_CPUS").unwrap();
                    let cpus:Vec<_>=mask.split(',').map(|s|s.parse::<usize>().unwrap()).collect();
                    pin(cpus[owner as usize]);''')
a='        assert_eq!(kinds.len(),if mode=="same"{1}else{2});'
assert s.count(a)==1
s=s.replace(a,'''        if std::env::var("NAZO_STUDY_IDLE_LANE").as_deref()!=Ok("1") {
            assert_eq!(kinds.len(),if mode=="same"{1}else{2});
        } else { assert!(!kinds.is_empty() && kinds.len()<=4); }''')
out.write_text(s)
