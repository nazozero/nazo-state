from pathlib import Path
s=Path("meter.rs").read_text()
s=s.replace('let chunk=(1048576','let audit=env::var_os("AUDIT_ONLY").is_some(); let chunk=(1048576').replace('putinit(&mut initial_batch,&key(first+i,space,seed),s,&p);','if !audit {putinit(&mut initial_batch,&key(first+i,space,seed),s,&p);}')
k=s.index(' for mut w in workers{'); e=s.index(' println!("OK',k)
verify=s[k:e]
s=s.replace(' let ready=Barrier',' if audit {'+verify+' println!("AUDITED {total}");return Ok(()); }\n let ready=Barrier').replace('let sv=cpu(pid)-v;', '''let fence=env::var_os("FINAL_FENCE").is_some(); if fence {let mut c=Conn::open(port)?; let mut b=Batch::default();b.cmd(&[b"NZSYNC"],E::Ok);c.execute(&b,&p)?;} let fenced=expected_start.get().unwrap().elapsed().as_nanos() as u64;let sv=cpu(pid)-v;''').replace('((out,hist,wall,cl,sv))','((out,hist,if fence {fenced}else{wall},cl,sv))')
Path("meter-life.rs").write_text(s)
s=Path("common261.py").read_text().replace("[tmp+'/db','sync']","[tmp+'/db','write' if ack=='write' else 'sync']")
Path("support_life.py").write_text(s)
