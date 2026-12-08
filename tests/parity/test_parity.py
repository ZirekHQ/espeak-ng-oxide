"""Self-test of parity.py: python3 -I tests/parity/test_parity.py."""
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity


class CompileProbe(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.home = Path(scratch.name)
        self.output = self.home / "probe"

    def compile(self, source):
        (self.home / "probe.c").write_text(source)
        with mock.patch.object(parity, "HERE", self.home):
            parity.compile_probe(self.home, self.output, [])

    def test_a_failed_build_leaves_the_probe_other_runs_execute(self):
        self.compile("int main(void) { return 0; }\n")
        built = self.output.read_bytes()
        with self.assertRaises(parity.SetupError):
            self.compile("int missing(void); int main(void) { return missing(); }\n")
        self.assertEqual(self.output.read_bytes(), built)

    def test_a_build_leaves_only_an_executable_probe(self):
        self.compile("int main(void) { return 0; }\n")
        self.assertEqual(parity.sh([self.output]), b"")
        self.assertEqual(sorted(path.name for path in self.home.iterdir()), ["probe", "probe.c"])


if __name__ == "__main__":
    unittest.main()
