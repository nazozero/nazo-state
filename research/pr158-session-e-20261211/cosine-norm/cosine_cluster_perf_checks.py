#!/usr/bin/env python3
"""Pure-Python research checks; no product, sockets, compilers or load."""
import argparse
import copy
import json
import math
from pathlib import Path
import sys

sys.dont_write_bytecode = True
import cosine_cluster_perf as study


def check_histogram(observer):
    values = [0, 1, 1023, 1024, 2047, 2048, 2049, 4095, 4096, (1 << 32) - 1, (1 << 64) - 1]
    for value in values:
        bins = [0] * (64 * 1024)
        study.histogram_add(bins, value)
        result = study.histogram_result(bins, 1, 1, observer)
        assert result['p99_ns_lower'] <= value <= result['p99_ns']
    bins = [0] * (64 * 1024)
    for value in list(range(100)):
        study.histogram_add(bins, value)
    result = study.histogram_result(bins, 100, 1000, observer)
    assert result['p99_ns_lower'] == result['p99_ns'] == 98
    bad = copy.deepcopy(result)
    bad['operations'] += 1
    try:
        observer.measurement_metrics(bad)
    except RuntimeError:
        pass
    else:
        raise AssertionError('Corrupt histogram count was accepted')


def check_model(model, routing, old):
    for case in study.CASES:
        fixture = study.prepare_case(case, model, routing, old)
        docs, dim = fixture['documents'], case['dimension']
        assert len(docs) == 3 * case['per_primary']
        assert len({doc['key'] for doc in docs}) == len(docs)
        assert docs[0]['points'] == docs[1]['points'] and docs[0]['key'] > docs[1]['key']
        for query in fixture['queries']:
            q = query['spec']['query']
            qnorm = math.sqrt(sum(v * v for v in q))
            assert qnorm in (4, 16)
            # Different expression from the integer disagreement model. For
            # this declared fixture all divisions/products and sums are dyadic.
            brute = []
            for doc in docs:
                p = doc['points'][0]
                norm = math.sqrt(sum(v * v for v in p))
                value = 1 - sum((a / norm) * (b / qnorm) for a, b in zip(p, q, strict=True))
                assert value == model.distance(doc['points'], q)
                brute.append((doc, value))
            local = []
            for node in range(3):
                selected = sorted((item for item in brute if item[0]['node'] == node),
                    key=lambda item: (item[1], item[0]['sequence'], item[0]['key'].encode()))[:case['k']]
                local.extend(selected)
            selected = sorted(local, key=lambda item: (item[1], item[0]['key'].encode()))[:case['k']]
            response = {'total': len(selected), 'hits': [{'key': doc['key'], 'distance': value}
                                                       for doc, value in selected]}
            assert response == query['oracle']['response']
            assert old.decode_search(query['expected_frame'], 2) == response
            changed = copy.deepcopy(query['expected_frame'])
            changed[1][0] = [':', str(response['total'] + 1)]
            assert changed != query['expected_frame']
            changed = copy.deepcopy(query['expected_frame'])
            changed[1][2][1].append(['$', '6578747261'])
            assert changed != query['expected_frame']


def check_resource_and_gates(common):
    def process(ticks):
        return {'starttime_ticks': 7, 'cpu_ticks': ticks, 'VmRSS': 2048, 'Pss': 1024}
    before = {'servers': [process(0), process(10), process(20)], 'client': process(30)}
    after = {'servers': [process(2), process(13), process(24)], 'client': process(35)}
    cost = study.resource_metrics(before, after, 100)
    assert cost['cpu_delta_ticks'] == 9
    assert cost['cpu_ns_per_op'] == 9 * cost['cpu_tick_ns'] / 100
    assert cost['combined_cpu_ns_per_op'] == 14 * cost['cpu_tick_ns'] / 100
    assert cost['rss_kib'] == 6144 and cost['pss_kib'] == 3072
    assert cost['combined_rss_kib'] == 8192 and cost['combined_pss_kib'] == 4096
    changed = copy.deepcopy(after)
    changed['servers'][1]['starttime_ticks'] += 1
    try:
        study.resource_metrics(before, changed, 100)
    except ValueError:
        pass
    else:
        raise AssertionError('Reused process identity was accepted')
    roles = ['baseline_a', 'baseline_b']
    config = {'roles': dict.fromkeys(roles), 'cases': list(study.CASES)}
    schedule = common.expected_schedule(config, study.PAIRS)
    assert len(schedule) == 16
    for case in study.CASES:
        first = [entry['role'] for entry in schedule if entry['case'] == case][::2]
        assert first.count('baseline_a') == first.count('baseline_b') == 2
    assert len(schedule) * 2 * study.MILLISECONDS / 1000 == 160
    rows = [{**copy.deepcopy(cost), **entry, 'ops_per_second': 1000, 'p99_ns': 1024,
             'measured': {'operations': 5000}} for entry in schedule]
    labels = [case['label'] for case in study.CASES]
    result = study.paired_summary(common, rows, labels, roles, True)
    assert result['passed'] and not result['cases'][0]['p99_sample_floor_met']
    original_failure = copy.deepcopy(rows)
    for row in original_failure:
        if row['role'] == 'baseline_b':
            row['ops_per_second'] *= 1.06
    result = study.paired_summary(common, original_failure, labels, roles, True)
    assert not result['passed']
    assert not result['cases'][0]['gates']['ops_per_second']['passed']
    client_failure = copy.deepcopy(rows)
    for row in client_failure:
        if row['role'] == 'baseline_b':
            row['combined_cpu_ns_per_op'] *= 1.06
    result = study.paired_summary(common, client_failure, labels, roles, True)
    assert not result['passed'] and result['cases'][0]['gates']['cpu_ns_per_op']['passed']
    assert not result['cases'][0]['gates']['combined_cpu_ns_per_op']['passed']


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--frozen-harness', type=Path, required=True)
    args = parser.parse_args()
    common, observer, model, routing, old = study.dependencies(args.frozen_harness.resolve())
    check_histogram(observer)
    check_model(model, routing, old)
    check_resource_and_gates(common)
    print(json.dumps({'passed': True, 'scope': 'Python-only fixture/histogram/resource/schedule/gate checks',
                      'product_builds': 0, 'product_processes': 0, 'performance_observations': 0}))


if __name__ == '__main__':
    main()
