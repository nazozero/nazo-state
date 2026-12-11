"""Untimed spectator control for matched CLIENT TRACKING research states."""
import contextlib
import json
import socket
import time


class RespMap(list):
    pass


class RespSet(list):
    pass


def read_value(reader, budget=None, depth=0):
    """Read one bounded control reply; never consume a following reply or push."""
    if budget is None:
        budget = [1024*1024]
    if depth > 16:
        raise ValueError('control reply is too deeply nested')
    def take(length):
        if length < 0 or length > budget[0]:
            raise ValueError('control reply exceeds the 1 MiB bound')
        budget[0] -= length
        value = reader.read(length)
        if len(value) != length:
            raise EOFError('truncated control reply')
        return value
    marker = take(1)
    line = bytearray()
    while not line.endswith(b'\r\n'):
        line.extend(take(1))
        if len(line) > 4096:
            raise ValueError('control reply line is too long')
    line = bytes(line[:-2])
    def number():
        if not line or not line.removeprefix(b'-').isdigit():
            raise ValueError('invalid control reply integer')
        return int(line)
    if marker == b'+':
        return line
    if marker == b'-':
        raise ValueError('control command failed: '+line.decode('utf-8',errors='replace'))
    if marker == b':':
        value=number()
        if not -(1<<63) <= value < (1<<63):
            raise ValueError('control integer exceeds i64')
        return value
    if marker == b'_' and not line:
        return None
    if marker == b'$':
        length=number()
        if length == -1:
            return None
        value=take(length)
        if take(2) != b'\r\n':
            raise ValueError('invalid control bulk terminator')
        return value
    if marker in (b'*',b'%',b'~'):
        count=number()
        if marker==b'*' and count==-1:
            return None
        if not 0 <= count <= 1024:
            raise ValueError('control aggregate exceeds the item bound')
        if marker==b'%':
            return RespMap((read_value(reader,budget,depth+1),read_value(reader,budget,depth+1))
                           for _ in range(count))
        values=[read_value(reader,budget,depth+1) for _ in range(count)]
        return RespSet(values) if marker==b'~' else values
    raise ValueError('unexpected control reply type (including an unsolicited push): '+repr(marker))


def fields(value, protocol):
    if protocol==3:
        if not isinstance(value,RespMap):
            raise ValueError('RESP3 control reply must be a map')
        pairs=value
    else:
        if type(value) is not list or len(value)%2:
            raise ValueError('RESP2 control reply must be an even array')
        pairs=zip(value[::2],value[1::2])
    result={}
    for key,value in pairs:
        if not isinstance(key,bytes) or key in result:
            raise ValueError('control map has an invalid or repeated key')
        result[key]=value
    return result


def frame(arguments):
    return b'*'+str(len(arguments)).encode()+b'\r\n'+b''.join(
        b'$'+str(len(value)).encode()+b'\r\n'+value+b'\r\n' for value in arguments)


def serializable(value):
    if isinstance(value,bytes):
        return value.decode('utf-8',errors='replace')
    if isinstance(value,RespMap):
        return {'resp_map':[[serializable(key),serializable(item)] for key,item in value]}
    if isinstance(value,RespSet):
        return {'resp_set':[serializable(item) for item in value]}
    if isinstance(value,list):
        return [serializable(item) for item in value]
    return value


class Spectator:
    def __init__(self,sock,reader,log,state,protocol,maxclients):
        self.sock,self.reader,self.log=sock,reader,log
        self.state,self.protocol,self.maxclients=state,protocol,maxclients
        self.client_id=None
        self.observations=[]

    def record(self,**value):
        self.log.write(json.dumps(dict(monotonic_ns=time.monotonic_ns(),**value))+'\n')
        self.log.flush()

    def request(self,*arguments):
        self.record(command=serializable(list(arguments)))
        try:
            self.sock.sendall(frame(arguments))
            value=read_value(self.reader)
        except Exception as error:
            self.record(error_type=type(error).__name__,error=str(error))
            raise
        self.record(response=serializable(value))
        return value

    def initialize(self):
        if self.protocol==3:
            hello=fields(self.request(b'HELLO',b'3'),3)
            if hello.get(b'proto')!=3:
                raise ValueError('spectator HELLO did not confirm RESP3')
        arguments=(b'CLIENT',b'TRACKING',b'ON',b'OPTIN') if self.state=='peer' else (b'CLIENT',b'TRACKING',b'OFF')
        if self.request(*arguments)!=b'OK':
            raise ValueError('spectator tracking configuration was not acknowledged')
        self.verify('connected')

    def verify(self,phase):
        current_id=self.request(b'CLIENT',b'ID')
        if type(current_id) is not int or current_id<=0 or (self.client_id is not None and current_id!=self.client_id):
            raise ValueError('spectator connection identity changed or is invalid')
        self.client_id=current_id
        info=fields(self.request(b'CLIENT',b'TRACKINGINFO'),self.protocol)
        flags=info.get(b'flags')
        expected=[b'on',b'optin'] if self.state=='peer' else [b'off']
        expected_type=RespSet if self.protocol==3 else list
        if type(flags) is not expected_type or not all(isinstance(flag,bytes) for flag in flags) or sorted(flags)!=sorted(expected):
            raise ValueError('spectator has unexpected tracking flags')
        redirect=0 if self.state=='peer' else -1
        if info.get(b'redirect')!=redirect or type(info.get(b'prefixes')) is not list or info[b'prefixes']!=[]:
            raise ValueError('spectator has unexpected tracking redirect/prefixes')
        config=fields(self.request(b'CONFIG',b'GET',b'maxclients'),self.protocol)
        if config.get(b'maxclients')!=str(self.maxclients).encode():
            raise ValueError('server maxclients differs from the matched tracking configuration')
        row=dict(phase=phase,client_id=current_id,state=self.state,resp_version=self.protocol,
            flags=[flag.decode() for flag in flags],redirect=redirect,prefixes=[],maxclients=self.maxclients)
        self.observations.append(row)
        self.record(verified=row)


@contextlib.contextmanager
def spectator(port,state,protocol,maxclients,log_path):
    if state=='disabled':
        yield None
        return
    if state not in ('none','peer','self'):
        raise ValueError('unknown tracking research state')
    with log_path.open('w') as log, socket.create_connection(('127.0.0.1',port),timeout=30) as sock:
        sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
        with sock.makefile('rb') as reader:
            peer=Spectator(sock,reader,log,state,protocol,maxclients)
            peer.initialize()
            yield peer
