#!/usr/bin/env python3
"""Tiny exact lease-polynomial control, not a native lifetime implementation."""

import argparse
import hashlib
import itertools
import json
import math
from pathlib import Path


def acquire(coefficients, handle, modulus=5):
    result = [0] * (len(coefficients) + 1)
    for i, coefficient in enumerate(coefficients):
        result[i] = (result[i] - handle * coefficient) % modulus
        result[i + 1] = (result[i + 1] + coefficient) % modulus
    return tuple(result)


def release(coefficients, handle, modulus=5):
    assert len(coefficients) > 1
    result = [0] * (len(coefficients) - 1)
    result[-1] = coefficients[-1]
    for i in range(len(result) - 1, 0, -1):
        result[i - 1] = (coefficients[i] + handle * result[i]) % modulus
    assert (coefficients[0] + handle * result[0]) % modulus == 0
    return tuple(result)


def product(multiset):
    coefficients = (1,)
    for handle in multiset:
        coefficients = acquire(coefficients, handle)
    return coefficients


def evaluate(coefficients, point):
    value = 0
    for coefficient in reversed(coefficients):
        value = (value * point + coefficient) % 5
    return value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path)
    args = parser.parse_args()
    images, checks, divisions, cases = set(), 0, 0, []
    for degree in range(3):
        for multiset in itertools.combinations_with_replacement(range(1, 5), degree):
            polynomial = product(multiset)
            padded = polynomial + (0,) * (3 - len(polynomial))
            assert padded not in images
            images.add(padded)
            for handle in range(1, 5):
                assert (evaluate(polynomial, handle) == 0) == (handle in multiset)
                checks += 1
            for handle in set(multiset):
                remainder = list(multiset)
                remainder.remove(handle)
                assert release(polynomial, handle) == product(remainder)
                divisions += 1
            cases.append({'multiset': multiset, 'coefficients_low_first': padded})
    assert len(images) == math.comb(4 + 2, 2) == 15
    assert product((1, 1)) == (1, 3, 1)
    assert release(product((1, 1)), 1) == (4, 1)
    receipt = {'schema': 1, 'scope': 'F5, four exact handles, at most two leases; arithmetic only',
               'complete': True, 'multisets': len(images), 'exact_root_tests': checks,
               'exact_factor_divisions': divisions, 'cases': cases,
               'does_not_verify': ['native references', 'request publication', 'grant acquisition',
                                   'reclamation', 'concurrent coefficient updates'],
               'source_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}
    text = json.dumps(receipt, indent=2) + '\n'
    if args.out:
        args.out.write_text(text)
    else:
        print(text, end='')


if __name__ == '__main__':
    main()
