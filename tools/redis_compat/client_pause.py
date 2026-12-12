"""Client pause across connections, transactions, blocked requests and expiry."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import json
import os
from pathlib import Path
import reprlib
from tempfile import TemporaryDirectory
import time
import traceback

from hash_expiry import reference
from client_replies import frame
from streams import server
from wire import Connection


TIMING_ROW = 'ALL postpones UNPAUSE until the deadline'
REFERENCE_DELAY = .85
NATIVE_RESUME = .65


def preview(value):
    bounded = reprlib.Repr()
    bounded.maxstring = bounded.maxother = 240
    bounded.maxlist = bounded.maxtuple = bounded.maxdict = 4
    bounded.maxlevel = 3
    text = bounded.repr(value)
    return text if len(text) <= 400 else text[:397] + '...'


def failed(observation, error):
    frames = traceback.extract_tb(error.__traceback__, limit=-1)
    where = frames[-1] if frames else None
    message = json.dumps({'client_pause_failure': observation,
                          'error': type(error).__name__, 'detail': preview(error.args),
                          'location': None if where is None else
                          {'file': Path(where.filename).name, 'line': where.lineno}})
    print(message, flush=True)
    if os.environ.get('GITHUB_ACTIONS') == 'true':
        escaped = message.replace('%', '%25').replace('\r', '%0D').replace('\n', '%0A')
        print('::error title=Client pause contract::' + escaped, flush=True)
    raise SystemExit(1) from None


def flow(port, version, role, observation):
    rows = []
    with closing(Connection(port, version)) as control, closing(Connection(port, version)) as peer, ThreadPoolExecutor(max_workers=2) as pool:
        def query(client, *args):
            value = client.request(*args)
            rows.append([args[0], value])
            return value

        def paused(client, *args):
            future = pool.submit(client.request, *args)
            time.sleep(.03)
            assert not future.done(), (args, future.result())
            return future

        def completed(future, name):
            value = future.result(timeout=3)
            rows.append([name, value])
            return value

        query(control, 'FLUSHDB')
        for args in [(), ('-1',), ('x',), ('+1',), ('01',), (str(2**63-1),),
                     ('x', 'bad'), ('0', 'bad'), ('1', 'WRITE', 'extra'), ('0',), ('0', 'WRITE')]:
            query(control, 'CLIENT', 'PAUSE', *args)
        query(control, 'CLIENT', 'UNPAUSE', 'extra')
        query(control, 'CLIENT', 'UNPAUSE')
        peer_id = peer.request('CLIENT', 'ID')[1]

        query(control, 'SET', 'pause:key', 'old')
        query(control, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        pending = paused(peer, 'SET', 'pause:key', 'new')
        query(control, 'GET', 'pause:key')
        assert query(control, 'CLIENT', 'UNBLOCK', peer_id, 'TIMEOUT') == [':', '0']
        description = control.request('CLIENT', 'LIST', 'ID', peer_id)
        assert b'flags=b ' in bytes.fromhex(description[1]).removeprefix(b'txt:'), description
        query(control, 'CLIENT', 'UNPAUSE')
        completed(pending, 'resumed write')
        query(control, 'GET', 'pause:key')

        query(control, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        peer.sock.sendall(b''.join(map(frame, [('GET', 'pause:key'),
            ('SET', 'pause:key', 'pipeline'), ('GET', 'pause:key')])))
        rows.append(['pipeline read before postponed write', peer.read()])
        pending = pool.submit(lambda: [peer.read(), peer.read()])
        time.sleep(.03)
        assert not pending.done(), 'mixed pipeline bypassed the write pause'
        query(control, 'GET', 'pause:key')
        query(control, 'CLIENT', 'UNPAUSE')
        completed(pending, 'remaining mixed pipeline')

        started = time.monotonic()
        timing = observation['all_unpause'] = {'pause_ms': 1000}
        query(control, 'CLIENT', 'PAUSE', 1000, 'ALL')
        timing['pause_ack_ms'] = (time.monotonic() - started) * 1000
        query(control, 'GET')
        pending = paused(peer, 'GET', 'pause:key')
        # The pinned Redis 8.12.0 reference postpones UNPAUSE under ALL.
        # Nazo's Resume barrier clears that client pause early, while still
        # preserving controller, script and shutdown admission. Keep this one
        # observed row and assert each contract; every other row stays equal.
        timing['unpause_sent_ms'] = (time.monotonic() - started) * 1000
        query(control, 'CLIENT', 'UNPAUSE')
        unpause_elapsed = time.monotonic() - started
        timing['unpause_reply_ms'] = unpause_elapsed * 1000
        rows.append([TIMING_ROW, unpause_elapsed >= REFERENCE_DELAY])
        completed(pending, 'resumed read')
        read_elapsed = time.monotonic() - started
        timing['resumed_read_ms'] = read_elapsed * 1000
        if role == 'reference':
            assert unpause_elapsed >= REFERENCE_DELAY, 'Redis 8.12.0 ALL delay contract'
        else:
            assert role == 'nazo', role
            assert unpause_elapsed < NATIVE_RESUME, 'Nazo UNPAUSE did not reply in the early window'
            assert read_elapsed < NATIVE_RESUME, 'Nazo paused GET did not resume in the early window'

        query(control, 'CLIENT', 'PAUSE', 220, 'WRITE')
        query(control, 'CLIENT', 'PAUSE', 1, 'WRITE')
        started = time.monotonic()
        completed(paused(peer, 'SET', 'pause:key', 'deadline'), 'retained deadline')
        assert time.monotonic() - started >= .16

        query(peer, 'MULTI')
        query(peer, 'GET', 'pause:key')
        query(control, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        pending = paused(peer, 'SET', 'pause:key', 'queued')
        query(control, 'CLIENT', 'UNPAUSE')
        assert completed(pending, 'queued write after pause') == ['+', 'QUEUED']
        query(peer, 'EXEC')

        query(peer, 'MULTI')
        query(peer, 'SET', 'pause:key', 'exec')
        query(control, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        pending = paused(peer, 'EXEC')
        query(control, 'CLIENT', 'UNPAUSE')
        completed(pending, 'resumed EXEC')
        query(peer, 'MULTI')
        query(peer, 'GET', 'pause:key')
        query(control, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        query(peer, 'EXEC')
        query(control, 'CLIENT', 'UNPAUSE')

        for scoped in (False, True):
            query(peer, 'MULTI')
            query(peer, 'CLIENT', 'PAUSE', 1000, 'WRITE')
            query(peer, 'SET', 'pause:key', 'inside')
            if scoped:
                query(peer, 'EVAL', "return redis.call('SET',KEYS[1],'scoped')", 1, 'pause:key')
            query(peer, 'EXEC')
            query(control, 'GET', 'pause:key')
            pending = paused(peer, 'SET', 'pause:key', 'after')
            query(control, 'CLIENT', 'UNPAUSE')
            completed(pending, 'write after paused EXEC')

        query(peer, 'MULTI')
        query(peer, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        query(peer, 'CLIENT', 'UNPAUSE')
        query(peer, 'EXEC')
        query(peer, 'SET', 'pause:key', 'not paused')

        # Lazy field reads remain logically expired while their metadata is
        # retained; ordinary active expiry resumes after early UNPAUSE.
        query(control, 'HSET', 'pause:hash', 'short', 'x', 'long', 'y')
        query(control, 'HPEXPIRE', 'pause:hash', 80, 'FIELDS', 1, 'short')
        query(control, 'SADD', 'pause:set', 'short', 'long')
        query(control, 'SPEXPIRE', 'pause:set', 80, 'MEMBERS', 1, 'short')
        query(control, 'SET', 'pause:expiry', 'value', 'PX', 80)
        query(control, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        time.sleep(.12)
        query(control, 'HGET', 'pause:hash', 'short')
        query(control, 'HGETALL', 'pause:hash')
        assert query(control, 'HLEN', 'pause:hash') == [':', '2']
        query(control, 'SISMEMBER', 'pause:set', 'short')
        query(control, 'SMEMBERS', 'pause:set')
        assert query(control, 'SCARD', 'pause:set') == [':', '2']
        query(control, 'GET', 'pause:expiry')
        query(control, 'CLIENT', 'UNPAUSE')
        deadline = time.monotonic() + 3
        while control.request('HLEN', 'pause:hash') != [':', '1']:
            assert time.monotonic() < deadline, 'field expiry stayed suspended'
            time.sleep(.02)
        rows.append(['field maintenance resumed', [':', '1']])
        while control.request('SCARD', 'pause:set') != [':', '1']:
            assert time.monotonic() < deadline, 'set member expiry stayed suspended'
            time.sleep(.02)
        rows.append(['set maintenance resumed', [':', '1']])

        pending = paused(peer, 'BLPOP', 'pause:missing', .12)
        query(control, 'CLIENT', 'PAUSE', 1000, 'ALL')
        started = time.monotonic()
        completed(pending, 'already blocked request times out')
        assert time.monotonic() - started < .8
        query(control, 'CLIENT', 'UNPAUSE')
        query(control, 'GET', 'pause:key')
    return rows


def observed_flow(port, version, role, mode):
    observation = {'role': role, 'mode': mode, 'protocol': version}
    try:
        return flow(port, version, role, observation), observation
    except Exception as error:
        failed(observation, error)


def compare(before, actual, reference_observation, observation):
    context = {'role': 'comparison', 'mode': observation['mode'],
               'protocol': observation['protocol'],
               'reference': reference_observation['all_unpause'],
               'nazo': observation['all_unpause']}
    try:
        reference_rows = [i for i, row in enumerate(before) if row[0] == TIMING_ROW]
        native_rows = [i for i, row in enumerate(actual) if row[0] == TIMING_ROW]
        assert len(before) == len(actual), ('row counts', len(before), len(actual))
        assert len(reference_rows) == len(native_rows) == 1, ('timing row counts', len(reference_rows), len(native_rows))
        assert reference_rows == native_rows, ('timing row positions', reference_rows, native_rows)
        index = reference_rows[0]
        assert before[index] == [TIMING_ROW, True] and before[index][1] is True, ('reference timing row', preview(before[index]))
        assert actual[index] == [TIMING_ROW, False] and actual[index][1] is False, ('Nazo timing row', preview(actual[index]))
        differences = [i for i, pair in enumerate(zip(before, actual, strict=True)) if pair[0] != pair[1]]
        unexpected = [i for i in differences if i != index]
        context['unexpected_differences'] = len(unexpected)
        context['unexpected_examples'] = [
            {'row': i, 'reference': preview(before[i]), 'nazo': preview(actual[i])}
            for i in unexpected[:4]
        ]
        assert not unexpected, 'rows outside the single UNPAUSE timing contract differ'
        assert differences == [index], ('expected exactly one observed difference', differences[:4])
    except Exception as error:
        failed(context, error)
    print(json.dumps({'intentional_difference': TIMING_ROW,
                      'mode': observation['mode'], 'protocol': observation['protocol'],
                      'reference_contract': 'Redis 8.12.0 ALL delay >= 850ms',
                      'nazo_contract': 'UNPAUSE reply and resumed GET < 650ms',
                      'reference_actual': before[index][1], 'nazo_actual': actual[index][1],
                      'reference': reference_observation['all_unpause'],
                      'nazo': observation['all_unpause']}), flush=True)
    return len(differences)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('redis-server', 'nazo-server'):
        parser.add_argument('--' + name, required=True, type=lambda p: Path(p).resolve())
    args = parser.parse_args()
    checked = 0
    intentional = 0
    with reference(args) as redis:
        expected = {version: observed_flow(redis, version, 'reference', 'reference')
                    for version in (2, 3)}
        assert all(value for rows, _ in expected.values() for name, value in rows
                   if name == TIMING_ROW)
        for mode in (None, 'write-group', 'sync-group'):
            with TemporaryDirectory() as directory, server(args.nazo_server, Path(directory), mode) as nazo:
                for version, (before, reference_observation) in expected.items():
                    actual, observation = observed_flow(nazo, version, 'nazo', mode or 'memory')
                    intentional += compare(before, actual, reference_observation, observation)
                    checked += len(before)
    print(json.dumps({'client_pause_flow_checks': checked, 'differences': intentional,
                      'intentional_differences': intentional, 'unexpected_differences': 0,
                      'reference_contract_version': '8.12.0',
                      'modes': ['memory', 'write-group', 'sync-group'], 'protocols': [2, 3]}), flush=True)


if __name__ == '__main__':
    try:
        main()
    except Exception as error:
        failed({'role': 'setup or cleanup'}, error)
