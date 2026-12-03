"""Apply to an isolated baseline checkout solely for recovery stage measurements."""
from pathlib import Path
p=Path('src/journal.rs')
s=p.read_text().replace('        payload.resize(payload_length, 0);','''        let measured = payload_length >= 1024*1024;
        let mut tick = std::time::Instant::now();
        let mut stage = |name: &str| { if measured {
            let elapsed=tick.elapsed().as_nanos();
            let status=std::fs::read_to_string("/proc/self/status").unwrap();
            let rss=status.lines().find(|l|l.starts_with("VmRSS:")).unwrap();
            eprintln!("{name} {elapsed} {rss}"); tick=std::time::Instant::now();
        }};
        payload.resize(payload_length, 0);
        stage("resize");''').replace('        let checksum =','        stage("read");\n        let checksum =').replace('        replay(&payload)?;', '        stage("crc");\n        replay(&payload)?;\n        stage("replay");')
p.write_text(s)
p=Path('src/durable.rs')
s=p.read_text().replace('            let (operations, remaining):','            let start=Instant::now();\n            let (operations, remaining):',1).replace('            for operation in operations {','''            if bytes.len()>1024*1024 {
                let ns=start.elapsed().as_nanos();
                let status=std::fs::read_to_string("/proc/self/status").unwrap();
                eprintln!("decode {} {}",ns,status.lines().find(|l|l.starts_with("VmRSS:")).unwrap());
            }
            let start=Instant::now();
            for operation in operations {''',1).replace('            Ok(())\n        })?;', '            if bytes.len()>1024*1024 {eprintln!("apply {}",start.elapsed().as_nanos());}\n            Ok(())\n        })?;',1)
p.write_text(s)
