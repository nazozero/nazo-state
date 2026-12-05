from pathlib import Path
p=Path('source/src/byte_memory/table.rs');s=p.read_text();pat='crate::scope272::measured(4,||table.write())';assert pat in s;p.write_text(s.replace(pat,'table.write()'))
p=Path('test/driver/client/iface.rs');s=p.read_text()
a='        let idx=rank+if c.owned_keys()';s=s.replace(a,'        let rank=if delayed && j<4096 {rank % (span/2)} else {rank};\n'+a)
a='    ready.wait();go.wait();';s=s.replace(a,'    let delayed=std::env::var_os("DELAY_HALF_KEYS").is_some();\n'+a);s=s.replace('if delta[idx]==0 {0}', 'if delta[idx]==0 && j>=4096 {4} else if delta[idx]==0 {0}');p.write_text(s)
p=Path('source/src/scope272.rs');s=p.read_text().replace('[[u64;8];4]','[[u64;8];5]').replace('[[0;8];4]','[[0;8];5]');p.write_text(s)
