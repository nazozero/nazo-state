"""Keep exact FT.SEARCH pagination errors and incomplete-group diagnostics."""
import search_field_scope as runner


def cases():
    yield ['FT.CREATE', 'idx', 'SCHEMA', 't', 'TEXT']
    yield ['HSET', 'doc', 't', 'apple']
    for args in [
            (), ('1',), ('a',), ('a', 1), (0, 'a'), (-1, 2), (1, -2), (-1, 0), (0, 0),
            (3, 0), ('-0', 2), ('+0', '+1'), ('01', '001'), (' 0', 1), ('0 ', 1),
            ('0.0', 1), ('0.5', 1), ('1e1', 1), (2**31-1, 1), (2**31, 1), (0, 2**31),
            (2**32, 1), (0, 2**32), (2**63-1, 1), (2**63, 1), (0, 2**64-1),
            (0, 1, 'LIMIT', 0, 1)]:
        yield ['FT.SEARCH', 'idx', '*', 'LIMIT', *args]
    for dialect in (1, 2, 3, 4):
        for query in [
                '(', ' (  ', '(apple', '(apple   ', '((apple', 'apple (', 'apple (pear',
                'apple | (', '@t:(', '@t:(apple', '@t:(apple |', '(apple world', '((apple)',
                '()', '((  ', '-(', '~(', 'apple)', '(apple))', '(apple|pear', '(apple|pear ',
                '(apple | pear)']:
            yield ['FT.SEARCH', 'idx', query, 'DIALECT', dialect]


if __name__ == '__main__':
    runner.cases = cases
    runner.main()
