#!/usr/bin/env python3
"""Bounded exact checks for HIGHER-DIMENSIONAL-FRAMES.md; no timing or old screen.

Run only after this exact source has been frozen and published. Stdlib only.
The parameterized proof, rather than these finite cases, establishes the theorem.
"""
from itertools import combinations, product
import json


def shift(site, delta, side):
    return tuple((x + y) % side for x, y in zip(site, delta))


def unit(dimension, axis):
    return tuple(int(i == axis) for i in range(dimension))


def operators(dimension, side, prime):
    sites = list(product(range(side), repeat=dimension))
    vertex_id = {v: i for i, v in enumerate(sites)}
    edges = [(axis, site) for axis in range(dimension) for site in sites]
    edge_id = {edge: i for i, edge in enumerate(edges)}
    faces = [(i, j, site) for i, j in combinations(range(dimension), 2) for site in sites]
    incidence = [[0] * len(edges) for _ in sites]
    boundary = [[0] * len(faces) for _ in edges]
    for col, (axis, site) in enumerate(edges):
        head = shift(site, unit(dimension, axis), side)
        incidence[vertex_id[site]][col] = (-1) % prime
        incidence[vertex_id[head]][col] = 1
    for col, (i, j, site) in enumerate(faces):
        for edge, sign in [
            ((i, site), 1),
            ((j, shift(site, unit(dimension, i), side)), 1),
            ((i, shift(site, unit(dimension, j), side)), -1),
            ((j, site), -1),
        ]:
            boundary[edge_id[edge]][col] = sign % prime
    return sites, edges, faces, incidence, boundary


def transpose(matrix):
    return [list(column) for column in zip(*matrix)]


def matvec(matrix, vector, prime):
    return [sum(a * b for a, b in zip(row, vector)) % prime for row in matrix]


def rank(matrix, prime):
    values = [row[:] for row in matrix]
    pivot_row = 0
    for col in range(len(values[0])):
        pivot = next((r for r in range(pivot_row, len(values)) if values[r][col]), None)
        if pivot is None:
            continue
        values[pivot_row], values[pivot] = values[pivot], values[pivot_row]
        inverse = pow(values[pivot_row][col], -1, prime)
        values[pivot_row] = [(entry * inverse) % prime for entry in values[pivot_row]]
        for row in range(pivot_row + 1, len(values)):
            multiplier = values[row][col]
            if multiplier:
                values[row] = [
                    (x - multiplier * y) % prime
                    for x, y in zip(values[row], values[pivot_row])
                ]
        pivot_row += 1
        if pivot_row == len(values):
            break
    return pivot_row


def direction(vector, prime):
    first = next(value for value in vector if value)
    inverse = pow(first, -1, prime)
    return tuple((value * inverse) % prime for value in vector)


def correlation(left, right, edges, edge_id, translation, side, prime):
    return sum(
        left[index] * right[edge_id[(axis, shift(site, translation, side))]]
        for index, (axis, site) in enumerate(edges)
    ) % prime


def check_case(dimension, side, prime):
    sites, edges, faces, incidence, boundary = operators(dimension, side, prime)
    vertex_id = {v: i for i, v in enumerate(sites)}
    edge_id = {edge: i for i, edge in enumerate(edges)}
    face_id = {face: i for i, face in enumerate(faces)}
    coboundary = transpose(incidence)
    for face_column in transpose(boundary):
        assert not any(matvec(incidence, face_column, prime))
    rank_d = rank(incidence, prime)
    rank_b = rank(boundary, prime)
    n = len(sites)
    assert rank_d == n - 1
    assert rank_b == (dimension - 1) * n - dimension + 1
    face_directions = {direction(column, prime) for column in transpose(boundary)}
    vertex_directions = {direction(column, prime) for column in transpose(coboundary)}
    assert len(face_directions) == len(faces)
    assert len(vertex_directions) == n
    # The logical factor tag makes the two collections disjoint in the direct sum.
    projective_count = len(face_directions) + len(vertex_directions)
    assert projective_count == (dimension * (dimension - 1) // 2 + 1) * n
    logical_dimension = rank_b + rank_d
    assert logical_dimension == dimension * n - dimension

    # Two distinct columns cannot cancel. This stays nontrivial in characteristic two.
    a = [0] * len(faces)
    a[0], a[-1] = 1, prime - 1
    b = [0] * n
    b[0], b[n // 2] = 1, prime - 1
    x_base = [0] * len(edges)
    y_base = [0] * len(edges)
    for index in (0, n + 1, len(edges) - 1):
        x_base[index] = (index % (prime - 1)) + 1
    for index in (1, n // 2, len(edges) - 2):
        y_base[index] = (index % (prime - 1)) + 1
    x_delta = matvec(boundary, a, prime)
    y_delta = matvec(coboundary, b, prime)
    assert any(x_delta), "left compatible update must be nonzero"
    assert any(y_delta), "right compatible update must be nonzero"
    x = [(r + v) % prime for r, v in zip(x_base, x_delta)]
    y = [(r + v) % prime for r, v in zip(y_base, y_delta)]
    p = matvec(transpose(boundary), y_base, prime)
    q = matvec(incidence, x_base, prime)
    nonzero_c = 0
    for translation in sites:
        c = correlation(x_base, y_base, edges, edge_id, translation, side, prime)
        nonzero_c += int(c != 0)
        result = c
        negative = tuple(-value for value in translation)
        for at, (i, j, site) in enumerate(faces):
            result += p[at] * a[face_id[(i, j, shift(site, negative, side))]]
        for at, site in enumerate(sites):
            result += q[at] * b[vertex_id[shift(site, translation, side)]]
        direct = correlation(x, y, edges, edge_id, translation, side, prime)
        assert result % prime == direct
    kx = sum(value != 0 for value in x_base)
    ky = sum(value != 0 for value in y_base)
    assert sum(value != 0 for value in p) <= 2 * (dimension - 1) * ky
    assert sum(value != 0 for value in q) <= 2 * kx
    assert nonzero_c <= kx * ky
    return {
        "dimension": dimension,
        "side": side,
        "prime": prime,
        "vertices": n,
        "edges": len(edges),
        "faces": len(faces),
        "rank_incidence": rank_d,
        "rank_face_boundary": rank_b,
        "logical_dimension": logical_dimension,
        "one_write_cells": projective_count,
        "necessary_excess": projective_count - logical_dimension,
        "exact_translation_queries_checked": n,
    }


def check_routes(side, prime):
    sites, edges, faces, _, boundary = operators(2, side, prime)
    edge_id = {edge: i for i, edge in enumerate(edges)}
    face_id = {face: i for i, face in enumerate(faces)}

    def path(u, v, amplitude):
        value = [0] * len(edges)
        for x in range(u):
            value[edge_id[(0, (x, 0))]] = amplitude
        for y in range(v):
            value[edge_id[(1, (u, y))]] = amplitude
        return value

    checks = 0
    max_repair = 0
    for u in range(side - 1):
        for v in range(1, side):
            for amplitude in range(1, prime):
                old = path(u, v, amplitude)
                new = path(u + 1, v, amplitude)
                old[edge_id[(0, (u, v))]] = (
                    old[edge_id[(0, (u, v))]] + amplitude
                ) % prime
                required = [(x - y) % prime for x, y in zip(old, new)]
                repair = [0] * len(faces)
                for y in range(v):
                    repair[face_id[(0, 1, (u, y))]] = (-amplitude) % prime
                assert matvec(boundary, repair, prime) == required
                minimum = min(
                    sum((value + constant) % prime != 0 for value in repair)
                    for constant in range(prime)
                )
                assert minimum == v
                max_repair = max(max_repair, minimum)
                checks += 1
    return {
        "side": side,
        "prime": prime,
        "all_amplitude_strip_cases": checks,
        "largest_minimum_explicit_repair": max_repair,
    }


def main():
    cases = [
        check_case(dimension, side, prime)
        for dimension, side in [(2, 3), (2, 4), (3, 3)]
        for prime in [2, 3, 5]
    ]
    routes = [check_routes(side, prime) for side in [3, 4, 7] for prime in [2, 3, 5]]
    print(json.dumps({
        "status": "pass",
        "scope": "new bounded exact higher-dimensional frame checks; no timing",
        "matrix_cases": cases,
        "canonical_route_cases": routes,
        "total_translation_queries": sum(case["exact_translation_queries_checked"] for case in cases),
        "total_strip_amplitude_cases": sum(case["all_amplitude_strip_cases"] for case in routes),
        "all_assertions_passed": True,
    }, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
