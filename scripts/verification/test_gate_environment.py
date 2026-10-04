"""Guard the real backend's environment names and project-local test artifacts."""

import os
from pathlib import Path
import tempfile
import unittest

from run_gate import gate_environment


class GateEnvironmentTests(unittest.TestCase):
    def test_native_paths_and_temporary_files_are_project_local(self):
        root = Path(__file__).resolve().parents[2]
        artifacts = root / ".local" / "gate-script-tests"
        artifacts.mkdir(parents=True, exist_ok=True)
        before = dict(os.environ)
        with tempfile.TemporaryDirectory(dir=artifacts) as directory:
            project = Path(directory)
            env = gate_environment(project)
            self.assertEqual(env["HEFTY_INDEX_DIR"], str(project / ".local/integration/native-test-index"))
            self.assertEqual(env["HEFTY_MODEL_ROOT"], str(project / ".local/integration/models"))
            self.assertEqual(env["CARGO_BUILD_JOBS"], "2")
            for name in ["CARGO_TARGET_DIR", "HEFTY_INDEX_DIR", "HEFTY_MODEL_ROOT", "TMPDIR", "TMP", "TEMP", "PLAYWRIGHT_BROWSERS_PATH"]:
                self.assertTrue(Path(env[name]).is_relative_to(project), name)
            self.assertTrue(Path(env["TMPDIR"]).is_dir())
            self.assertEqual(env["TMP"], env["TMPDIR"])
            self.assertEqual(env["TEMP"], env["TMPDIR"])
            self.assertEqual(dict(os.environ), before)


if __name__ == "__main__":
    unittest.main()
