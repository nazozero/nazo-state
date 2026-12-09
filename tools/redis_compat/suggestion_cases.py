"""Suggestion command arguments, Unicode, scores, mutations and atomic execution."""
import random


def cases(protocol):
    key = f'p{protocol}/suggest/dictionary'
    label = 'suggestion dictionary native commands'
    for command in (["FT.SUGADD", key, "word", 1], ["FT.SUGDEL", key, "word"],
                    ["FT.SUGGET", key, "wo", "WITHSCORES"], ["FT.SUGLEN", key]):
        for subcommand in ("GETKEYS", "GETKEYSANDFLAGS"):
            yield label, ["COMMAND", subcommand, *command]
    for request in [
        ['FT.SUGLEN', key], ['FT.SUGGET', key, ''], ['FT.SUGDEL', key, 'missing'],
        ['FT.SUGADD', key, 'Hello', 2], ['FT.SUGADD', key, 'help', 3, 'PAYLOAD', b'p\0q'],
        ['FT.SUGADD', key, 'HELLO', 4], ['FT.SUGADD', key, 'he', 2],
        ['FT.SUGADD', key, 'negative', -1], ['FT.SUGADD', key, 'zero', 0],
        ['FT.SUGADD', key, 'infinity', 'inf'], ['FT.SUGADD', key, 'underflow', '1e-400'],
        ['FT.SUGADD', key, 'éclat', 5], ['FT.SUGADD', key, 'Éclair', 6],
        ['FT.SUGADD', key, 'Straße', 2], ['FT.SUGADD', key, 'STRASSE', 2],
        ['FT.SUGADD', key, 'Σ', 1], ['FT.SUGADD', key, 'σ', 1], ['FT.SUGADD', key, 'ς', 1],
        ['FT.SUGADD', key, '𐐀', 1], ['FT.SUGADD', key, 'İ', 1], ['TYPE', key],
    ]:
        yield label, request
    for collapse in (False, True):
        branch = key + ':branch:' + str(collapse)
        requests = [
            ['FT.SUGADD', branch, 'he', 20, 'PAYLOAD', 'retained'],
            ['FT.SUGADD', branch, 'help', 1], ['FT.SUGADD', branch, 'hero', 2],
            ['FT.SUGDEL', branch, 'he'], ['FT.SUGDEL', branch, 'he'], ['FT.SUGLEN', branch],
        ]
        if collapse:
            requests += [['FT.SUGDEL', branch, 'hero']]
        requests += [
            ['FT.SUGADD', branch, 'he', 3, 'INCR'],
            ['FT.SUGGET', branch, 'h', 'WITHSCORES', 'WITHPAYLOADS'], ['DEL', branch],
        ]
        for request in requests:
            yield 'suggestion deleted branch payload', request
    edge = key + ':edge'
    for request in [
        ['FT.SUGADD', edge, 'HELLO', 8], ['FT.SUGADD', edge, 'HELLO', 2],
        ['FT.SUGADD', edge, 'he', -1], ['FT.SUGADD', edge, 'ac', 2],
        ['FT.SUGDEL', edge, 'Hello'], ['FT.SUGADD', edge, 'HELLO', 2, 'INCR'],
        ['FT.SUGADD', edge, 'hero', 8],
        ['FT.SUGGET', edge, 'Í', 'MAX', 20, 'WITHSCORES', 'WITHPAYLOADS', 'FUZZY'],
        ['DEL', edge],
    ]:
        yield 'suggestion absent delete compressed edge', request
    astral = key + ':astral'
    for request in [
        ['FT.SUGADD', astral, '\U0001d800', 3, 'PAYLOAD', 'surrogate'],
        ['FT.SUGADD', astral, '\U00010000', 1], ['FT.SUGADD', astral, '\U00010041', 2],
        ['FT.SUGGET', astral, '', 'WITHSCORES', 'WITHPAYLOADS', 'MAX', 100],
        ['FT.SUGDEL', astral, '\U0001d800'], ['FT.SUGLEN', astral], ['DEL', astral],
    ]:
        yield 'suggestion valid supplementary Unicode input', request
    transfer = key + ':transfer'
    for request in [
        ['FT.SUGADD', transfer, 'word', 1, 'PAYLOAD', 'payload'],
        ['COPY', transfer, transfer + ':copy'], ['EXISTS', transfer + ':copy'],
        ['SET', transfer + ':copy', 'unchanged'], ['COPY', transfer, transfer + ':copy'],
        ['COPY', transfer, transfer + ':copy', 'REPLACE'], ['GET', transfer + ':copy'],
        ['RENAME', transfer, transfer + ':renamed'], ['FT.SUGLEN', transfer + ':renamed'],
        ['FT.SUGGET', transfer + ':renamed', 'wo', 'WITHPAYLOADS'],
        ['UNLINK', transfer + ':renamed'], ['DEL', transfer + ':copy'],
    ]:
        yield 'suggestion generic key operations', request
    for prefix in ('', 'h', 'he', 'HEL', 'hello', 'hx', 'helllo', 'é', 'écl', 'stras', 'σ', 'i', '𐐨'):
        for options in ([], ['FUZZY'], ['WITHSCORES', 'WITHPAYLOADS'],
                        ['FUZZY', 'WITHSCORES', 'WITHPAYLOADS'], ['FUZZY', 'TRIM', 'OPTIMIZE']):
            yield label, ['FT.SUGGET', key, prefix, *options]
    for request in [
        ['FT.SUGADD', key, 'Hello', 1, 'INCR'], ['FT.SUGADD', key, 'help', 7],
        ['FT.SUGADD', key, 'help', 2, 'INCR', 'PAYLOAD', ''],
        ['FT.SUGGET', key, 'help', 'WITHSCORES', 'WITHPAYLOADS'],
        ['FT.SUGDEL', key, 'HELLO'], ['FT.SUGDEL', key, 'Hello'], ['FT.SUGDEL', key, 'absent'],
        ['FT.SUGGET', key, 'h', 'WITHSCORES', 'WITHPAYLOADS'],
        ['PEXPIREAT', key, 2000000000123], ['FT.SUGADD', key, 'Hello', 1],
        ['PEXPIRETIME', key], ['FT.SUGDEL', key, 'Hello'], ['PEXPIRETIME', key],
        ['FT.SUGADD', key, '', 1], ['FT.SUGADD', key, 'x'*256, 1],
        ['FT.SUGADD', key, 'x'*513, 1], ['FT.SUGADD', key, 'x\0rest', 1],
        ['FT.SUGADD', key, 'x'*255, 1], ['FT.SUGLEN', key],
    ]:
        yield label, request
    for limit in ('0', '-1', '1', '10', '100', '1.99', '0x4', '01', '+2',
                  '4294967295', '4294967296', 'inf', 'nan', '18446744073709551615'):
        yield label, ['FT.SUGGET', key, 'h', 'MAX', limit]
    for request in [
        ['FT.SUGGET', key, 'h', 'MAX'], ['FT.SUGGET', key, 'h', 'bogus'],
        ['FT.SUGADD', key, 'x', 1, 'bogus'], ['FT.SUGADD', key, 'x', 1, 'PAYLOAD'],
        ['FT.SUGADD', key, 'x', 'bad'], ['FT.SUGADD', key, 'x', 'nan'],
        ['FT.SUGGET', key, 'h'*101], ['FT.SUGGET', key, 'h'*201],
        ['FT.SUGLEN', key, 'extra'], ['FT.SUGDEL', key, 'x', 'extra'],
        ['FT.SUGADD', key, 'x', 1, 'INCR', 'INCR', 'INCR', 'INCR'],
        ['SET', key+':string', 'v'], ['FT.SUGADD', key+':string', 'x', 'bad'],
        ['FT.SUGDEL', key+':string', 'x'], ['FT.SUGGET', key+':string', ''],
        ['FT.SUGLEN', key+':string'], ['FT.SUGADD', key+':empty', '', 1],
        ['EXISTS', key+':empty'], ['FT.SUGDEL', key+':empty', 'absent'], ['EXISTS', key+':empty'],
        ['MULTI'], ['FT.SUGADD', key+':exec', 'alpha', 1, 'PAYLOAD', 'data'],
        ['FT.SUGADD', key+':exec', 'alpine', 2], ['FT.SUGLEN', key+':exec'],
        ['FT.SUGGET', key+':exec', 'al', 'WITHPAYLOADS'], ['FT.SUGDEL', key+':exec', 'alpha'],
        ['FT.SUGGET', key+':exec', 'al'], ['EXEC'],
        ['EVAL', "redis.call('FT.SUGADD',KEYS[1],'alpha',3);return redis.call('FT.SUGGET',KEYS[1],'al','WITHPAYLOADS')", 1, key+':script'],
        ['MULTI'], ['FT.SUGADD', key+':abort', 'alpha', 1], ['FT.SUGLEN'], ['EXEC'],
        ['EXISTS', key+':abort'], ['DEL', key, key+':string', key+':empty', key+':exec', key+':script'],
    ]:
        yield label, request


def randomized_cases(protocol, steps=350, seed=7613):
    rng = random.Random(seed)
    key = f'p{protocol}/suggest/random'
    words = ['hello', 'Hello', 'HELLO', 'he', 'help', 'hero', 'heron', 'hé', 'éclair',
             'Straße', 'STRASSE', 'Σ', 'σ', 'ς', '中文', '𐐀', 'Í', 'a', 'A', 'ac', 'ad']
    for i in range(steps):
        kind = rng.randrange(4)
        if kind < 2:
            word = rng.choice(words)
            score = rng.choice([0, .5, 1, 1, 2, 3, -1, 8])
            options = ['INCR'] if rng.randrange(2) else []
            if rng.randrange(3) == 0: options += ['PAYLOAD', 'data-'+str(i)]
            yield 'suggestion randomized mutations', ['FT.SUGADD', key, word, score, *options]
        elif kind == 2:
            yield 'suggestion randomized mutations', ['FT.SUGDEL', key, rng.choice(words)]
        else:
            prefix = rng.choice(words)[:rng.randrange(4)]
            options = ['MAX', rng.choice([1, 2, 5, 20]), 'WITHSCORES', 'WITHPAYLOADS']
            if rng.randrange(2): options += ['FUZZY']
            yield 'suggestion randomized mutations', ['FT.SUGGET', key, prefix, *options]
