"""#152 only: replace the data source below the original BufReader. Keep its actual borrow decisions."""
from pathlib import Path
import sys
here=Path(__file__).resolve().parent
root=Path(sys.argv[1]);up=Path(sys.argv[2]).resolve()
p=root/'Cargo.toml';s=p.read_text()
support=root/'replay-study-support';support.mkdir()
deps={'compio-driver':',default-features=false,features=["polling","io-uring"]','compio-buf':'','compio-fs':'','compio-io':'','compio-runtime':''}
(support/'Cargo.toml').write_text('[package]\nname="nazo-replay-study"\nversion="0.0.0"\nedition="2024"\npublish=false\n[lib]\npath="lib.rs"\n[dependencies]\n'+''.join(f'{k}={{path="{(up/k).as_posix()}"{v}}}\n' for k,v in deps.items()))
p.write_text(s.replace('[dependencies]\n','[dependencies]\nnazo-replay-study={path="replay-study-support"}\n'))
base=(here.parent/'reader.rs').read_text().split('enum Backend{')[0].replace('BufResult,IntoInner','BufResult')
(support/'lib.rs').write_text(base+(here/'source.rs').read_text())
p=root/'src/journal.rs';s=p.read_text()
def replace(old,new):
    global s
    assert s.count(old)==1,old
    s=s.replace(old,new)
replace('FnMut(&mut BufReader<&mut File>, usize, u32, u64)','FnMut(&mut BufReader<nazo_replay_study::Source<\'_>>, usize, u32, u64)')
replace('let capacity = length.clamp(1, 32 * 1024) as usize;', '''let limit=if std::env::var_os("NAZO_DIAGNOSTIC_BOUND8").is_some(){8192}else{32768};
    let capacity=length.clamp(1,limit) as usize;
    let trace=std::env::var_os("NAZO_REPLAY_TRACE").is_some();
    let (mut hit,mut borrowed,mut miss,mut fallback)=(0,0,0,0);''')
replace('BufReader::with_capacity(capacity, file)','BufReader::with_capacity(capacity,nazo_replay_study::Source::open(file)?)')
replace('        frame(&mut reader, payload_length, checksum, end)?;', '''        if trace{
            if payload_length<=reader.buffer().len(){hit+=1;borrowed+=payload_length as u64;}
            else{miss+=1;fallback+=payload_length as u64;}
        }
        frame(&mut reader, payload_length, checksum, end)?;''')
replace('    Ok((valid_end != length).then_some(valid_end))','    if trace {reader.get_ref().report(hit,borrowed,miss,fallback);}\n    Ok((valid_end != length).then_some(valid_end))')
p.write_text(s)
p=root/'src/durable/byte_recovery.rs';s=p.read_text()
replace('reader: &mut BufReader<&mut std::fs::File>,','reader: &mut BufReader<impl Read>,')
p.write_text(s)
