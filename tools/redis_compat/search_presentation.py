"""Search expansion, count/format, highlighting and summary command semantics."""
import json
import search_schema


def normalize(command, reply):
    # RESP2 represents each returned document's attribute map as field/value
    # pairs. Hash iteration order is not a document-order or content contract.
    # Keep the document sequence and every field/value exactly as observed.
    if command[0] != 'FT.SEARCH' or reply[0] != '*':
        return reply
    result = []
    for item in reply[1]:
        if item[0] == '*' and len(item[1]) % 2 == 0 and all(
                key[0] == '$' for key in item[1][::2]):
            pairs = sorted(zip(item[1][::2], item[1][1::2]), key=lambda pair: pair[0])
            item = ['*', [part for pair in pairs for part in pair]]
        result.append(item)
    return ['*', result]


def compare(command, actual, expected):
    return normalize(command, actual) == normalize(command, expected)


def cases():
    choices = [[], ['WITHCOUNT'], ['WITHOUTCOUNT'], ['TIMEOUT', 0], ['TIMEOUT', 1],
               ['TIMEOUT', -1], ['TIMEOUT', 'bad'], ['TIMEOUT'], ['FORMAT'],
               ['FORMAT', 'STRING'], ['FORMAT', 'EXPAND'], ['FORMAT', 'bad'],
               ['FORMAT', 'EXPAND', 'DIALECT', 1], ['DIALECT', 1, 'FORMAT', 'EXPAND'],
               ['FORMAT', 'EXPAND', 'DIALECT', 3], ['HIGHLIGHT'], ['SUMMARIZE'],
               ['HIGHLIGHT', 'FIELDS', 1, 't'], ['HIGHLIGHT', 'FIELDS', 0],
               ['HIGHLIGHT', 'FIELDS', 1, 'n'], ['HIGHLIGHT', 'FIELDS', 1, 'missing'],
               ['HIGHLIGHT', 'TAGS', '<em>', '</em>'], ['HIGHLIGHT', 'TAGS', 'one'],
               ['SUMMARIZE', 'LEN', 2], ['SUMMARIZE', 'FRAGS', 1, 'LEN', 2],
               ['SUMMARIZE', 'FIELDS', 1, 't', 'FRAGS', 2, 'LEN', 3, 'SEPARATOR', '|'],
               ['SUMMARIZE', 'LEN', 0], ['SUMMARIZE', 'FRAGS', 0], ['SUMMARIZE', 'LEN', -1],
               ['HIGHLIGHT', 'SUMMARIZE', 'LEN', 2], ['SUMMARIZE', 'HIGHLIGHT', 'TAGS', '[', ']'],
               ['HIGHLIGHT', 'FIELDS', 1, 't', 'SUMMARIZE', 'FIELDS', 1, 'other', 'LEN', 2]]
    choices += [['EXPANDER', name] for name in ['DEFAULT', 'SBSTEM', 'PHONETIC', 'SYNONYM',
                                                'default', 'NOOP', 'unknown', '']]
    choices += [['EXPANDER'], ['NOCONTENT', 'HIGHLIGHT'], ['RETURN', 0, 'SUMMARIZE']]
    text = 'Cats run. A cat is running towards the runners, then pauses. Cats sleep by the window.'
    other = 'A cat runs past old houses. More words follow, and another cat looks back.'
    for source in ['HASH', 'JSON']:
        yield ['FLUSHALL']
        prefix = '$.' if source == 'JSON' else ''
        yield ['FT.CREATE', 'i', 'ON', source, 'SCHEMA', prefix+'t', 'AS', 't', 'TEXT',
               prefix+'other', 'AS', 'other', 'TEXT', prefix+'n', 'AS', 'n', 'NUMERIC']
        for name, t, o, n in [('d:1', text, other, 3), ('d:2', 'Cat running.', 'running houses', 4)]:
            if source == 'JSON':
                yield ['JSON.SET', name, '$', json.dumps(dict(t=t, other=o, n=n, flag=True, value=None))]
            else:
                yield ['HSET', name, 't', t, 'other', o, 'n', n]
        for option in choices:
            yield ['FT.SEARCH', 'i', 'cat|running', *option]
            yield ['FT.SEARCH', 'i', 'cat|running', 'RETURN', 3, 't', 'other', 'n', *option]
        for expression in ['*', 'cats', 'runner', 'run*', '%runnig%', '"cat running"',
                           '@t:cat', 'cat -house', 'house ~cat', '(cat|house) running']:
            for suffix in [['HIGHLIGHT'], ['SUMMARIZE', 'FRAGS', 2, 'LEN', 2],
                           ['HIGHLIGHT', 'SUMMARIZE', 'FRAGS', 2, 'LEN', 3]]:
                yield ['FT.SEARCH', 'i', expression, 'RETURN', 2, 't', 'other', *suffix]
    for option in ['NOOFFSETS', 'NOHL', 'NOFREQS']:
        yield ['FLUSHALL']
        yield ['FT.CREATE', 'i', option, 'SCHEMA', 't', 'TEXT']
        yield ['HSET', 'd', 't', 'running cat']
        yield ['FT.SEARCH', 'i', 'cat', 'HIGHLIGHT']
        yield ['FT.SEARCH', 'i', 'cat', 'NOCONTENT', 'HIGHLIGHT']
        yield ['FT.SEARCH', 'i', 'cat', 'SUMMARIZE']


if __name__ == '__main__':
    search_schema.cases = cases
    search_schema.compare = compare
    search_schema.main()
