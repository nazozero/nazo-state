"""Negative controls keep metadata comparisons from concealing protocol errors."""
from copy import deepcopy
import unittest

from server_cases import compare


def bulk(value):
    return ["$", value.encode().hex()]


def module(name, path, protocol):
    pairs = [[bulk("name"), bulk(name)], [bulk("ver"), [":", "81200"]],
             [bulk("path"), bulk(path)], [bulk("args"), ["*", []]]]
    return ["%", pairs] if protocol == 3 else ["*", [v for pair in pairs for v in pair]]


class ModuleDiagnosticContract(unittest.TestCase):
    def test_paths_and_registration_order_are_not_capability_changes(self):
        for protocol in (2, 3):
            reference = ["*", [module("bf", "/reference/bloom.so", protocol),
                                module("ReJSON", "/reference/json.so", protocol)]]
            candidate = ["*", [module("ReJSON", "builtin", protocol),
                                module("bf", "builtin", protocol)]]
            self.assertNotEqual(reference, candidate)
            self.assertTrue(compare("module registry metadata", reference, candidate, ())[0])

    def test_capabilities_and_protocol_corruption_still_fail(self):
        reference = ["*", [module("bf", "/reference/bloom.so", 3)]]
        mutations = [
            lambda r: r[1].clear(),
            lambda r: r[1].append(deepcopy(r[1][0])),
            lambda r: r[1][0][1].pop(),
            lambda r: r[1][0][1][0].__setitem__(1, bulk("different")),
            lambda r: r[1][0][1][1].__setitem__(1, [":", "1"]),
            lambda r: r[1][0][1][1].__setitem__(1, bulk("81200")),
            lambda r: r[1][0][1][2].__setitem__(1, ["$", None]),
            lambda r: r[1][0][1][3].__setitem__(1, ["*", [bulk("changed")]]),
            lambda r: r[1][0][1][3].__setitem__(1, ["*", [[":", "2"]]]),
            lambda r: r.__setitem__(0, "~"),
            lambda r: r[1].__setitem__(0, module("bf", "builtin", 2)),
        ]
        for index, mutate in enumerate(mutations):
            with self.subTest(index=index):
                candidate = deepcopy(reference)
                mutate(candidate)
                self.assertFalse(compare("module registry metadata", reference, candidate, ())[0])


if __name__ == "__main__":
    unittest.main()
