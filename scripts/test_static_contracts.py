"""Exercise the source/test boundary without modifying the checkout."""
import unittest

from verify_static_contracts import contains_tests


class TestSourceBoundary(unittest.TestCase):
    def test_rejects_inline_and_standalone_tests(self):
        for path, source in [
            ("session.rs", "#[test]\nfn runs() {}"),
            ("session.rs", '#[cfg(all(test, feature = "search"))]\nmod checks {}'),
            ("session/reply_tests.rs", "fn fixture() {}"),
            ("session/tests/helper.rs", ""),
        ]:
            with self.subTest(path=path, source=source):
                self.assertTrue(contains_tests(path, source))

    def test_allows_external_mount_and_fault_hook(self):
        source = '#[cfg(test)]\n#[path = "../tests/unit/session.rs"]\nmod tests;'
        self.assertFalse(contains_tests("session.rs", source))
        self.assertFalse(contains_tests("lanes.rs", "#[cfg(test)]\nfn pause() {}"))


if __name__ == "__main__":
    unittest.main()
