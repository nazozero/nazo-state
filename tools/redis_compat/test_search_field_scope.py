import unittest

from search_field_scope import observation


class FieldScopeEvidenceTests(unittest.TestCase):
    def test_reference_only_does_not_claim_candidate_verification(self):
        row = observation(['+', 'OK'], ['+', 'OK'], None)
        self.assertTrue(row['reference_stable'])
        self.assertIsNone(row['candidate'])
        self.assertIsNone(row['equal'])
        self.assertEqual(row['comparison'], 'reference-only')

    def test_disagreeing_references_do_not_claim_a_stable_candidate_match(self):
        row = observation([':', 1], [':', 2], [':', 1])
        self.assertFalse(row['reference_stable'])
        self.assertIsNone(row['equal'])
        self.assertEqual(row['comparison'], 'reference-unstable')
        self.assertEqual(row['candidate'], [':', 1])

    def test_hit_order_and_resp_types_are_not_normalized(self):
        expected = ['*', [[':', 2], ['$', '61'], ['$', '62']]]
        for actual in [
                ['*', [[':', 2], ['$', '62'], ['$', '61']]],
                ['*', [[':', 2], ['+', 'a'], ['$', '62']]],
                ['*', [[':', 1], ['$', '61']]]]:
            row = observation(expected, expected, actual)
            self.assertFalse(row['equal'])
            self.assertEqual(row['comparison'], 'stable-difference')


if __name__ == '__main__':
    unittest.main()
