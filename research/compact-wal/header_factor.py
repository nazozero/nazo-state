"""Apply the isolated NZSTATE2 experiment to ordinary WAL code."""
from pathlib import Path
import sys
p=Path(sys.argv[1])/"src/journal.rs"
s=p.read_text().replace('b"NZSTATE1"','b"NZSTATE2"')
def one(old,new):
    global s
    assert s.count(old)==1,old
    s=s.replace(old,new)
anchor="// Both WAL formats publish a fresh file"
one(anchor,'''// 0..=254 use a one-byte length and complement; ff/00 escapes to V1's
// full length/complement and CRC. Snapshot backpatching uses the long form.
fn escaped_header(length:u64, crc:u32)->[u8;22] {
    let mut h=[0;22];
    h[0]=255;
    h[2..].copy_from_slice(&frame_header_from_parts(length,crc));
    h
}
fn data_header(payload:&[u8])->[u8;22] {
    let n=payload.len();
    let crc=crc32fast::hash(payload);
    if n>=255 {return escaped_header(n as u64,crc)}
    let mut h=[0;22];
    h[0]=n as u8;
    h[1]=!h[0];
    h[2..6].copy_from_slice(&crc.to_le_bytes());
    h
}
fn used_header(h:&[u8;22])->&[u8] {
    if h[0]==255 {h} else {&h[..6]}
}
'''+anchor)
one('payload, frame_header_from_parts)?;', 'payload, escaped_header)?;')
one('file.write_all(&frame_header(payload))?', 'file.write_all(used_header(&data_header(payload)))?')
one('write_pair(file, &frame_header(payload), payload)','write_pair(file, used_header(&data_header(payload)), payload)')
one('file.write_all(&frame_header(payload.as_ref()))?', 'file.write_all(used_header(&data_header(payload.as_ref())))?')
one('map(|p| frame_header(p.as_ref()))','map(|p| data_header(p.as_ref()))')
one('slices.push(IoSlice::new(header));','slices.push(IoSlice::new(used_header(header)));')
one('let end = FRAME_HEADER_LEN + payload.len();\n    frame[..FRAME_HEADER_LEN].copy_from_slice(&frame_header(payload));\n    frame[FRAME_HEADER_LEN..end].copy_from_slice(payload);',
'''let h = data_header(payload);
    let header = used_header(&h);
    let end = header.len() + payload.len();
    frame[..header.len()].copy_from_slice(header);
    frame[header.len()..end].copy_from_slice(payload);''')
a=s.index('        if remaining < FRAME_HEADER_LEN as u64 {')
b=s.index('        let payload_length',a)
s=s[:a]+'''        if remaining < 6 { break; }
        let mut prefix=[0;2];
        reader.read_exact(&mut prefix)?;
        if prefix[0] != !prefix[1] {return Err(invalid("journal frame length checksum mismatch"))}
        let (record_header,frame_length,checksum)=if prefix[0]==255 {
            if remaining<22 {break}
            let mut h=[0;20];
            reader.read_exact(&mut h)?;
            let n=u64::from_le_bytes(h[..8].try_into().unwrap());
            if n!= !u64::from_le_bytes(h[8..16].try_into().unwrap()) {
                return Err(invalid("journal frame length checksum mismatch"))
            }
            (22,n,u32::from_le_bytes(h[16..].try_into().unwrap()))
        } else {
            let mut crc=[0;4];reader.read_exact(&mut crc)?;
            (6,u64::from(prefix[0]),u32::from_le_bytes(crc))
        };
        if frame_length > remaining-record_header {break}
'''+s[b:]
one('        let checksum = u32::from_le_bytes(header[16..].try_into().unwrap());\n','')
one('valid_end += FRAME_HEADER_LEN as u64 + frame_length;', 'valid_end += record_header + frame_length;')
s+='''
#[test]
fn experiment_v2_checks_every_truncated_suffix_and_every_corrupt_header_byte() -> io::Result<()> {
    let d=std::env::temp_dir().join(format!("nazo-header-gate-{}",std::process::id()));
    std::fs::create_dir(&d)?;
    let p=d.join(WAL_NAME);
    let mut file=std::fs::OpenOptions::new().create_new(true).read(true).write(true).open(&p)?;
    let previous=b"signed -128";
    let mut seed=MAGIC.to_vec();
    seed.extend(used_header(&data_header(previous)));
    seed.extend(previous);
    let mut verified=0;
    for n in [0,1,254,255,260] {
        let body=vec![0xa5;n];
        let h=data_header(&body);
        let header=used_header(&h);
        let mut full=seed.clone();
        full.extend(header);
        full.extend(&body);
        for cut in seed.len()..=full.len() {
            file.set_len(0)?;file.rewind()?;file.write_all(&full[..cut])?;file.rewind()?;
            let mut got=Vec::new();
            recover(&mut file,&mut |r,length,crc|{
                let mut buf=vec![0;length];r.read_exact(&mut buf)?;
                assert_eq!(crc32fast::hash(&buf),crc);got.push(buf);Ok(())
            })?;
            let complete=cut==full.len();
            assert_eq!(file.metadata()?.len() as usize,if complete {full.len()} else {seed.len()});
            assert_eq!(got[0],previous);
            assert_eq!(got.len(),1+usize::from(complete));
            if complete {assert_eq!(got[1],body)}
            verified+=1;
        }
        for i in 0..header.len()+usize::from(n>0) {
            let mut corrupt=full.clone();corrupt[seed.len()+i]^=1;
            file.set_len(0)?;file.rewind()?;file.write_all(&corrupt)?;file.rewind()?;
            let e=recover(&mut file,&mut |r,length,crc| {
                let mut buf=vec![0;length];r.read_exact(&mut buf)?;
                if crc32fast::hash(&buf)!=crc {return Err(invalid("CRC mismatch"))}
                Ok(())
            }).unwrap_err();
            assert_eq!(e.kind(),io::ErrorKind::InvalidData);
            assert_eq!(file.metadata()?.len() as usize,full.len());
            verified+=1;
        }
    }
    drop(file); std::fs::remove_dir_all(d)?;
    println!("header native cuts/corruptions={verified}");
    Ok(())
}
'''
p.write_text(s)
