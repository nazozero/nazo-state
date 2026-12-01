#!/usr/bin/env python3
import argparse,errno,json,os,socket,tempfile,time
from pathlib import Path
from regress79 import server,peer,command,frame
p=argparse.ArgumentParser()
for x in ('binary','preload','output'):p.add_argument('--'+x,type=Path,required=True)
p.add_argument('--core',type=int,required=True);p.add_argument('--client',type=int,required=True)
a=p.parse_args();os.sched_setaffinity(0,{a.client});rows=[]
cases=[('accept',e,1,False) for e in (errno.ETIMEDOUT,errno.ECONNRESET,errno.EPERM,errno.ENOSR,errno.ESOCKTNOSUPPORT,errno.EPROTONOSUPPORT)]
cases += [('add',errno.ENOSPC,4,False),('add',errno.ENOMEM,4,False),('mod',errno.ENOMEM,1,False),
          ('accept',errno.EBADF,1,True),('add',errno.EINVAL,1,True)]
for kind,error,count,fatal in cases:
 with tempfile.TemporaryDirectory() as tmp:
  arm=Path(tmp)/'arm';log=Path(tmp)/'log'
  env=os.environ|dict(LD_PRELOAD=str(a.preload),NAZO79_ARM=str(arm),NAZO79_LOG=str(log))
  with server('nazo',a.binary,a.core,limit=2,env=env) as (addr,proc),peer(addr) as old:
   assert command(old,b'PING')==b'+PONG\r\n'
   if kind=='mod':assert command(old,b'SET',b'large',b'x'*524288)==b'+OK\r\n'
   if kind=='mod':
    new=socket.socket();new.setsockopt(socket.SOL_SOCKET,socket.SO_RCVBUF,1024);new.connect(addr)
    time.sleep(.03) # establish the second peer before arming MOD
   arm.write_text(f'{kind} {error} {count}')
   if kind=='mod':new.sendall(frame(b'GET',b'large')*32)
   else:new=socket.create_connection(addr,2)
   stop=time.monotonic()+5;ping=0
   while arm.exists() and proc.poll() is None:
    assert time.monotonic()<stop
    if not fatal:assert command(old,b'PING')==b'+PONG\r\n';ping+=1
    time.sleep(.005)
   if fatal:
    proc.wait(timeout=3);assert proc.returncode!=0
   else:
    assert command(old,b'PING')==b'+PONG\r\n';assert proc.poll() is None
   new.close()
   if not fatal:
    time.sleep(.08)
    with peer(addr) as replacement:assert command(replacement,b'PING')==b'+PONG\r\n'
   lines=log.read_text().splitlines();assert len(lines)==count
   rows.append(dict(syscall=kind,errno=error,injections=count,existing_ping_during_pressure=ping,
                    intended_fatal=fatal,correct=True))
a.output.write_text(''.join(json.dumps(x)+'\n' for x in rows));print(json.dumps(dict(cases=len(rows),correct=True)))

