"""Check the page-feedback stage without compiling Rust or reading host PFNs."""
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
from unittest import TestCase, main
from unittest.mock import patch

from residency import MappingUnavailable, refine, resident_pages


class LayoutTests(TestCase):
    def test_executable_pages_are_relative_to_load_base(self):
        with TemporaryDirectory() as tmp:
            proc = Path(tmp)
            (proc / "maps").write_text(
                "1000-2000 r--p 00000000 01:02 1 /server app\n"
                "3000-5000 r-xp 00001000 01:02 1 /server app\n"
                "5000-6000 r-xp 00000000 01:02 2 /other\n")
            (proc / "pagemap").write_bytes(struct.pack("=6Q", 0, 0, 0, 1 << 63, 0, 1 << 63))
            with patch("residency.PAGESIZE", 4096):
                self.assertEqual(resident_pages(proc, "/server app"), {2})
                with self.assertRaises(MappingUnavailable):
                    resident_pages(proc, "/unknown")

    def test_protocol_errors_do_not_disable_layout_silently(self):
        with TemporaryDirectory() as tmp, patch("residency.run", side_effect=ConnectionResetError()):
            with self.assertRaises(RuntimeError):
                refine(tmp, {}, {}, lambda _: None, lambda _: {})

    def test_only_consistent_neighbours_are_promoted(self):
        page = 4096
        symbols = {"hot": page, "_Rhelper": 2 * page, "_Rnear": 3 * page, "_Ralias": page}
        layouts = []

        def link(names):
            layouts.append(names)
            return Path("binary")

        def train(binary, directory, workload, phase, observe):
            observe(1, False)
            observe(1, True)

        def pages(pid, binary):
            return {1, 2, 3} if len(layouts) == 1 else {1, 2}

        with TemporaryDirectory() as tmp, patch("residency.run", train), \
                patch("residency.PAGESIZE", page), \
                patch("residency.resident_pages", pages):
            order = refine(tmp, symbols, {page: "hot"}, link, lambda _: symbols)
        self.assertEqual(order, ["hot", "_Rhelper"])


if __name__ == "__main__":
    main()
