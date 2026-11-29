#!/usr/bin/env python3
"""Independent field/rank audit of the uniform two-gain construction.

No candidate module is imported. Binary-field multiplication forms the full
carryless polynomial and then reduces it, rather than using the Rust loop.
Small-support certificates are found by solving restricted dense equations,
not by traversing the candidate's forbidden-edge components.
"""
import argparse
from collections import Counter
from functools import lru_cache, reduce
import hashlib
import itertools as it
import json
from pathlib import Path
import subprocess


class Field:
    def __init__(self, size, polynomial=None):
        self.size, self.polynomial = size, polynomial

    def add(self, a, b):
        return a ^ b if self.polynomial else (a + b) % self.size

    def neg(self, a):
        return a if self.polynomial else (-a) % self.size

    def sub(self, a, b):
        return self.add(a, self.neg(b))

    def mul(self, a, b):
        if not self.polynomial:
            return a * b % self.size
        product = 0
        for degree in range(b.bit_length()):
            if b & (1 << degree):
                product ^= a << degree
        modulus_degree = self.polynomial.bit_length() - 1
        while product.bit_length() - 1 >= modulus_degree:
            product ^= self.polynomial << (product.bit_length() - 1 - modulus_degree)
        return product

    @lru_cache(None)
    def inv(self, a):
        assert a != 0
        for value in range(1, self.size):
            if self.mul(a, value) == 1:
                return value
        raise AssertionError("not a field")

    def dot(self, left, right):
        result = 0
        for a, b in zip(left, right):
            result = self.add(result, self.mul(a, b))
        return result


def rank(vectors, field):
    basis = {}
    for source in vectors:
        value = list(source)
        for pivot, row in sorted(basis.items()):
            factor = value[pivot]
            value = [field.sub(a, field.mul(factor, b)) for a, b in zip(value, row)]
        pivot = next((i for i, a in enumerate(value) if a), None)
        if pivot is not None:
            scale = field.inv(value[pivot])
            basis[pivot] = [field.mul(scale, a) for a in value]
    return len(basis)


def affine_system(equations, values, variables, field):
    matrix = [list(row) + [value] for row, value in zip(equations, values)]
    pivot_rows = []
    active = 0
    for column in range(variables):
        pivot = next((r for r in range(active, len(matrix)) if matrix[r][column]), None)
        if pivot is None:
            continue
        matrix[active], matrix[pivot] = matrix[pivot], matrix[active]
        scale = field.inv(matrix[active][column])
        matrix[active] = [field.mul(scale, a) for a in matrix[active]]
        for r in range(len(matrix)):
            if r != active and matrix[r][column]:
                factor = matrix[r][column]
                matrix[r] = [field.sub(a, field.mul(factor, b))
                             for a, b in zip(matrix[r], matrix[active])]
        pivot_rows.append((column, active))
        active += 1
    if any(not any(row[:variables]) and row[-1] for row in matrix):
        return None
    free = [i for i in range(variables) if i not in {p for p, _ in pivot_rows}]
    base = [0] * variables
    for pivot, row in pivot_rows:
        base[pivot] = matrix[row][-1]
    directions = []
    for coordinate in free:
        vector = [0] * variables
        vector[coordinate] = 1
        for pivot, row in pivot_rows:
            vector[pivot] = field.neg(matrix[row][coordinate])
        directions.append(vector)
    return base, directions


def uniform_columns(h, field, gains):
    columns, coordinates = [], []
    for v in range(1, h):
        for u in range(v):
            for copy, gain in enumerate(gains):
                column = [0] * h
                column[u], column[v] = 1, field.neg(gain)
                assert len(columns) == v * (v - 1) + 2 * u + copy
                columns.append(column)
                coordinates.append([u, v, copy])
    assert len(columns) == h * (h - 1)
    return columns, coordinates


def witness(columns, q, target, forbidden, field):
    coefficients = [field.dot(q, column) for column in columns]
    assert coefficients[target] == 1 and all(coefficients[i] == 0 for i in forbidden)
    support = [i for i, c in enumerate(coefficients) if c and i != target]
    assert set(support).isdisjoint(set(forbidden) | {target})
    result = {"q": q, "raw": support, "coefficients": [coefficients[i] for i in support],
              "hints": [i for i, value in enumerate(q) if value]}
    result["cost"] = len(result["raw"]) + len(result["hints"])
    # Complete basis-coordinate cancellation; a field-linear identity for ALL
    # input values, independent of the finite sample payloads below.
    for coordinate, coefficient in enumerate(coefficients):
        cancelled = field.sub(coefficient, coefficient if coordinate in support else 0)
        assert cancelled == int(coordinate == target)
    return result


def smallest_support(columns, target, forbidden, field):
    h = len(columns[0])
    for count in range(1, 4):
        for selected in it.combinations(range(h), count):
            eqs = [[columns[i][j] for j in selected] for i in [target, *forbidden]]
            answer = affine_system(eqs, [1] + [0] * len(forbidden), count, field)
            if answer is not None:
                q = [0] * h
                for i, value in zip(selected, answer[0]):
                    q[i] = value
                out = witness(columns, q, target, forbidden, field)
                assert len(out["hints"]) == count
                assert out["cost"] == count * (2 * h - count - 1)
                return out
    raise AssertionError("no three-hint certificate")


def encode(columns, raw, field):
    return [field.dot([column[row] for column in columns], raw) for row in range(len(columns[0]))]


def recover(plan, hints, raw, field):
    answer = field.dot(plan["q"], hints)
    for i, coefficient in zip(plan["raw"], plan["coefficients"]):
        answer = field.sub(answer, field.mul(coefficient, raw[i]))
    return answer


def field_checks(field, gains):
    products = {field.mul(a, b) for a, b in it.product(gains, repeat=2)}
    assert len(set(gains)) == 2 and not set(gains) & products
    checked_ranks = Counter()
    certificates = 0
    stream = hashlib.sha256()
    for h in [3, 4, 5]:
        columns, _ = uniform_columns(h, field, gains)
        for size in [1, 2, 3]:
            for subset in it.combinations(columns, size):
                assert rank(subset, field) == size
                checked_ranks[str(size)] += 1
        for target in range(len(columns)):
            others = [i for i in range(len(columns)) if i != target]
            if h == 3:
                forbidden_sets = [subset for size in [0, 1, 2] for subset in it.combinations(others, size)]
            else:
                forbidden_sets = [(), (others[0],), (others[0], others[-1]),
                                  (others[len(others) // 2], others[-1])]
            for forbidden in forbidden_sets:
                plan = smallest_support(columns, target, forbidden, field)
                for trial in range(3):
                    raw = [(17 * i + 13 * trial + target) % field.size for i in range(len(columns))]
                    assert recover(plan, encode(columns, raw, field), raw, field) == raw[target]
                stream.update(json.dumps([h, target, forbidden, plan], sort_keys=True).encode() + b"\n")
                certificates += 1
    # Independent sequential histories; hint updates are rechecked by a full
    # fresh encoding, not by the candidate Rust implementation.
    history_steps = 0
    for h in [3, 5]:
        columns, _ = uniform_columns(h, field, gains)
        raw = [(29 * i + 7) % field.size for i in range(len(columns))]
        hints = encode(columns, raw, field)
        for step in range(64):
            updated = (step * 11 + 3) % len(columns)
            delta = 1 + step % (field.size - 1)
            raw[updated] = field.add(raw[updated], delta)
            changed = []
            for row, coefficient in enumerate(columns[updated]):
                if coefficient:
                    changed.append(row)
                    hints[row] = field.add(hints[row], field.mul(coefficient, delta))
            assert len(changed) == 2 and hints == encode(columns, raw, field)
            target = (step * 7 + 1) % len(columns)
            forbidden = [(target + 1) % len(columns), (target + 3) % len(columns)]
            plan = smallest_support(columns, target, forbidden, field)
            assert recover(plan, hints, raw, field) == raw[target]
            history_steps += 1
    return {"field_size": field.size, "polynomial": field.polynomial, "gains": gains,
            "products": sorted(products), "rank_subsets": dict(checked_ranks),
            "direct_certificates": certificates, "payload_samples_per_certificate": 3,
            "independent_dynamic_steps": history_steps, "certificate_stream_sha256": stream.hexdigest()}


def small_alphabet_obstruction():
    receipts = []
    for field in [Field(3), Field(4, 0b111)]:
        pairs = list(it.combinations(range(1, field.size), 2))
        count = 0
        sample = None
        for ab, bc, ac in it.product(pairs, repeat=3):
            products = {field.mul(a, b) for a, b in it.product(ab, bc)}
            assert products == set(range(1, field.size))
            balanced = [(a, b, c) for a, b, c in it.product(ab, bc, ac) if field.mul(a, b) == c]
            assert balanced
            a, b, c = balanced[0]
            triangle = [[1, field.neg(a), 0], [0, 1, field.neg(b)], [1, 0, field.neg(c)]]
            assert rank(triangle, field) == 2
            sample = sample or {"pair_gains": [ab, bc, ac], "balanced": balanced[0]}
            count += 1
        receipts.append({"field_size": field.size, "all_normalized_pair_set_triples": count,
                         "every_assignment_has_dependent_triangle": True, "sample": sample})
    return {"GF2": "only one nonzero gain, cannot form two nonproportional columns on a row pair",
            "larger_obstructions": receipts}


def dense_h4(field, gains):
    columns, _ = uniform_columns(4, field, gains)
    target, forbidden = 3, [0, 4]
    affine = affine_system([columns[i] for i in [target, *forbidden]], [1, 0, 0], 4, field)
    base, directions = affine
    assert len(directions) == 1
    all_costs = Counter()
    best = None
    for scalar in range(field.size):
        q = [field.add(a, field.mul(scalar, b)) for a, b in zip(base, directions[0])]
        plan = witness(columns, q, target, forbidden, field)
        all_costs[str(plan["cost"])] += 1
        if best is None or plan["cost"] < best["cost"]:
            best = plan
    local = smallest_support(columns, target, forbidden, field)
    assert local["cost"] == 12 and best["cost"] == 11
    if field.size == 256:
        unnormalized = [4, 2, 1, field.inv(2)]
        scale = field.inv(field.dot(unnormalized, columns[target]))
        normalized = [field.mul(value, scale) for value in unnormalized]
        given = witness(columns, normalized, target, forbidden, field)
        assert given["cost"] == 11
    return {"field_size": field.size, "target": target, "forbidden": forbidden,
            "all_normalized_solutions": field.size, "cost_histogram": dict(sorted(all_costs.items())),
            "local": local, "global": best}


def hall_control():
    # All singleton multiplicities 0/1 and pair multiplicities 0/1/2 for H=3.
    # No particular nonlinear encoder is assumed or searched.
    h = 3
    singles = [1 << i for i in range(h)]
    pairs = [(1 << i) | (1 << j) for i in range(h) for j in range(i + 1, h)]
    valid = 0
    for sm in it.product(range(2), repeat=len(singles)):
        for pm in it.product(range(3), repeat=len(pairs)):
            family = [mask for mask, count in zip(singles + pairs, sm + pm) for _ in range(count)]
            hall = all(reduce(int.__or__, group, 0).bit_count() >= size
                       for size in [1, 2, 3] for group in it.combinations(family, size))
            if hall:
                s = sum(sm)
                assert len(family) <= h * (h - 1) - s * (h - 2)
                valid += 1
    return {"H": h, "support_multisets": 216, "Hall_valid": valid,
            "scope": "combinatorial necessary-condition control, not enumeration of nonlinear encoding functions"}


def rust_control(binary, field):
    if binary is None:
        return None
    output = subprocess.check_output([str(binary.resolve()), "3", "--certificates"], text=True)
    columns, _ = uniform_columns(3, field, [2, 8])
    checked = 0
    for line in output.splitlines():
        entry = json.loads(line)
        if entry.get("kind") != "query":
            continue
        q = [0] * 3
        for index, coefficient in entry["q"]:
            q[index] = coefficient
        plan = witness(columns, q, entry["target"], entry["forbidden"], field)
        assert list(zip(plan["raw"], plan["coefficients"])) == [tuple(x) for x in entry["raw"]]
        assert plan["cost"] == len(entry["q"]) + len(entry["raw"])
        assert plan["cost"] == smallest_support(columns, entry["target"], entry["forbidden"], field)["cost"]
        checked += 1
    assert checked == 96
    return {"H": 3, "certificates": checked, "stdout_sha256": hashlib.sha256(output.encode()).hexdigest()}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--rust", type=Path)
    args = parser.parse_args()
    configurations = [(Field(5), [2, 3]), (Field(8, 0b1011), [2, 3]), (Field(256, 0x11B), [2, 8])]
    fields = [field_checks(field, gains) for field, gains in configurations]
    source_dir = Path(__file__).resolve().parents[1] / "algebra"
    receipt = {"status": "passed", "fields": fields, "alphabet_minimum": small_alphabet_obstruction(),
               "dense_H4": [dense_h4(field, gains) for field, gains in configurations],
               "nonlinear_footprint_hall_control": hall_control(),
               "rust_comparison": rust_control(args.rust, configurations[-1][0]),
               "source_sha256": {Path(__file__).name: hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                                 "gain_family.rs": hashlib.sha256((source_dir / "gain_family.rs").read_bytes()).hexdigest()},
               "scope": "fixed independent symbols, fixed two-coordinate columns, exact coefficient identities",
               "H5_original_search_executed": False, "hardware_timings": False,
               "arbitrary_adaptive_optimality": "mathematical zero-transcript span proof; no giant raw-state decision-tree enumeration"}
    Path(__file__).with_name("uniform-receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({"status": "passed", "rank_subsets": sum(sum(x["rank_subsets"].values()) for x in fields),
                      "direct_certificates": sum(x["direct_certificates"] for x in fields),
                      "dynamic_steps": sum(x["independent_dynamic_steps"] for x in fields),
                      "H4_all_normalized_solutions": 5 + 8 + 256}))


if __name__ == "__main__":
    main()
