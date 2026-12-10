"""Negative controls for vector evidence, reference drift and RESP preservation."""
from copy import deepcopy
import unittest

from search_vector_nonfinite_order import compare, semantic, summarize


def bulk(value):
    return ['$', value.encode().hex()]


def result(protocol, hits):
    if protocol == 2:
        value = [[':', str(len(hits))]]
        for name, distance, label in hits:
            value.extend([bulk(name), ['*', [bulk('d'), bulk(distance), bulk('label'), bulk(label)]]])
        return ['*', value]
    return ['%', [[['+', 'results'], ['*', [
        ['%', [[['+', 'id'], bulk(name)],
               [['+', 'extra_attributes'], ['%', [[bulk('d'), bulk(distance)], [bulk('label'), bulk(label)]]]]]]
        for name, distance, label in hits]]], [['+', 'total_results'], [':', str(len(hits))]]]]


def observation(reply, label='query'):
    return dict(dataset='mixed-nonfinite', algorithm='FLAT', protocol=2, case=label,
                command=['FT.SEARCH', 'i', label], reply=reply)


class VectorEvidenceContract(unittest.TestCase):
    def test_only_nan_distance_sign_is_normalized_and_inputs_are_retained(self):
        for protocol in (2, 3):
            positive = result(protocol, [('one', 'nan', 'same')])
            negative = result(protocol, [('one', '-nan', 'same')])
            original = deepcopy(negative)
            self.assertEqual(semantic(positive), semantic(negative))
            self.assertNotEqual(positive, negative)
            self.assertEqual(negative, original)
            self.assertNotEqual(semantic(result(protocol, [('one', 'nan', 'nan')])),
                                semantic(result(protocol, [('one', 'nan', '-nan')])))

    def test_hit_identity_order_membership_and_distance_changes_fail(self):
        hits = [('one', 'nan', 'first'), ('two', '1', 'second')]
        for protocol in (2, 3):
            reference = semantic(result(protocol, hits))
            for changed in [list(reversed(hits)), hits[:1], hits + [hits[0]],
                            [('changed', 'nan', 'first'), hits[1]],
                            [('one', '0', 'first'), hits[1]],
                            [hits[0], ('two', '1.0', 'second')]]:
                with self.subTest(protocol=protocol, changed=changed):
                    self.assertNotEqual(reference, semantic(result(protocol, changed)))

    def test_resp_types_nulls_errors_and_field_types_are_not_erased(self):
        self.assertNotEqual(semantic(['-', 'ERR example']), semantic(bulk('ERR example')))
        self.assertNotEqual(semantic(['*', None]), semantic(['$', None]))
        for protocol in (2, 3):
            reference = result(protocol, [('one', 'nan', 'first')])
            candidate = deepcopy(reference)
            candidate[0] = '~' if protocol == 2 else '|'
            self.assertNotEqual(semantic(reference), semantic(candidate))
            candidate = deepcopy(reference)
            if protocol == 2:
                candidate[1][0][0] = '+'
            else:
                candidate[1][1][1][0] = '+'
            self.assertNotEqual(semantic(reference), semantic(candidate))
            candidate = deepcopy(reference)
            fields = candidate[1][2] if protocol == 2 else candidate[1][0][1][1][0][1][1][1]
            fields[0] = '~' if protocol == 2 else '|'
            self.assertNotEqual(semantic(reference), semantic(candidate))

    def test_reference_only_never_counts_a_candidate_match(self):
        reference = [observation(result(2, [('one', '1', 'first')]))]
        rows = compare(reference, reference)
        self.assertEqual(rows[0]['classification'], 'reference-only')
        self.assertIsNone(rows[0]['candidate'])
        self.assertIsNone(rows[0]['candidate_equal_to_reference'])
        self.assertIsNone(rows[0]['equal'])
        self.assertIsNone(rows[0]['reference_in_process'][0]['equal'])
        counts = summarize(rows, False)
        self.assertEqual(counts['mode'], 'reference-only')
        self.assertEqual(counts['reference_only'], 1)
        self.assertEqual(counts['candidate_checks'], 0)
        self.assertEqual(counts['matched'], 0)
        self.assertEqual(counts['in_process_unrepeated'], [1, 1])

    def test_cross_process_drift_does_not_bless_a_match_to_one_reference(self):
        first = [observation(result(2, [('one', '1', 'first')]))] * 2
        second = [observation(result(2, [('two', '2', 'second')]))] * 2
        rows = compare(first, second, first)
        self.assertTrue(all(row['classification'] == 'reference-unstable' for row in rows))
        self.assertTrue(all(row['equal'] is None for row in rows))
        self.assertEqual(rows[0]['candidate_equal_to_reference'], [True, False])
        self.assertEqual(rows[0]['reference_1'], first[0]['reply'])
        self.assertEqual(rows[0]['reference_2'], second[0]['reply'])
        counts = summarize(rows, True)
        self.assertEqual(counts['cross_process_drift'], 2)
        self.assertEqual(counts['in_process_drift'], [0, 0])
        self.assertEqual(counts['candidate_checks'], 0)
        self.assertEqual(counts['matched'], 0)

    def test_in_process_drift_invalidates_its_whole_repeated_request(self):
        one = observation(result(2, [('one', '1', 'first')]))
        two = observation(result(2, [('two', '2', 'second')]))
        rows = compare([one, two], [one, one], [one, one])
        self.assertTrue(rows[0]['reference_cross_process_equal'])
        self.assertFalse(rows[0]['reference_stable'])
        self.assertIsNone(rows[0]['equal'])
        counts = summarize(rows, True)
        self.assertEqual(counts['cross_process_drift'], 1)
        self.assertEqual(counts['in_process_drift'], [2, 0])
        self.assertEqual(counts['reference_unstable'], 2)
        self.assertEqual(counts['candidate_checks'], 0)

    def test_stable_candidate_difference_and_nan_raw_difference_remain_visible(self):
        first = [observation(result(2, [('one', 'nan', 'first')]))] * 2
        second = [observation(result(2, [('one', '-nan', 'first')]))] * 2
        rows = compare(first, second, first)
        counts = summarize(rows, True)
        self.assertEqual(counts['matched'], 2)
        self.assertEqual(counts['cross_process_drift'], 0)
        self.assertEqual(counts['raw_cross_process_drift'], 2)
        self.assertEqual(rows[0]['candidate_raw_equal_to_reference'], [True, False])
        candidate = [observation(result(2, []))] * 2
        rows = compare(first, second, candidate)
        counts = summarize(rows, True)
        self.assertEqual(counts['stable_differences'], 2)
        self.assertEqual(counts['candidate_checks'], 2)
        self.assertEqual(counts['matched'], 0)
        self.assertTrue(all(row['classification'] == 'stable-difference' for row in rows))

    def test_alignment_and_missing_observations_are_rejected(self):
        row = observation(result(2, []))
        with self.assertRaises(ValueError):
            compare([row], [])
        with self.assertRaises(ValueError):
            compare([row], [observation(result(2, []), 'other')])
        with self.assertRaises(ValueError):
            compare([row], [row], [])
        with self.assertRaises(ValueError):
            compare([row], [row | {'algorithm': 'HNSW'}])


if __name__ == '__main__':
    unittest.main()
