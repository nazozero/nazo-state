#!/usr/bin/env python3
import signal,struct,time
import panel82 as q
def finish(proc,path):
 proc.send_signal(signal.SIGUSR2);until=time.monotonic()+3
 while not path.exists():assert time.monotonic()<until;time.sleep(.001)
 names=q.c.names+['event_read','event_write','fdatasync']
 result=dict(zip(names,struct.unpack('=11Q',path.read_bytes())))
 return result
q.c.finish=finish
if __name__=='__main__':q.main()

