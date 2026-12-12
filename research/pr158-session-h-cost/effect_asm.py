"""Emit the actual two dispatch call sites, no dynamic instruction-count claim."""
import re
import subprocess as sp
import sys

for a in sys.argv[1:]:
    binary = 'bin/'+a
    for l in sp.check_output(['nm','-SC',binary],text=True).splitlines():
        if not (l.endswith(' <nazo_state_server::Connection>::step_with_session::<nazo_state::byte_memory::ByteStore>') or
                ' nazo_state_server::engine::execute_with_reply::<nazo_state_server::database::Database<nazo_state::byte_memory::ByteStore>, <nazo_state_server::Connection>::step_with_session<' in l):
            continue
        addr,size,_,name=l.split(None,3)
        print(a,addr,size,name[:110])
        listing=sp.check_output(['objdump','-dC','--no-show-raw-insn','--start-address='+hex(int(addr,16)),
                                  '--stop-address='+hex(int(addr,16)+int(size,16)),binary],text=True).splitlines()
        for i,x in enumerate(listing):
            if 'call' in x and re.search('effects::Command>::(begin_enabled|finish_to|capture)',x):
                for ins in listing[max(0,i-15):i+1]:
                    print(ins.split(' <')[0].rstrip())
                print(x.split('effects::Command>::')[1].split('::')[0])
