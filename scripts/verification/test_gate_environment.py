"""Guard the real backend's environment names and project-local test artifacts."""

import os
from pathlib import Path
import tempfile
import unittest

from run_gate import gate_environment


class GateEnvironmentTests(unittest.TestCase):
    def test_backend_gate_keeps_native_namespace_regressions_enabled(self):
        from run_gate import verification_phases

        commands = verification_phases()["backend"]
        self.assertTrue(any("namespace" in command for command in commands if command[:2] == ["cargo", "test"]))

    def test_backend_gate_keeps_cheap_media_regressions_enabled(self):
        from run_gate import verification_phases

        commands = verification_phases()["backend"]
        for target in ["backend_media_actions", "backend_media_protocol", "protocol_spike", "protocol_dispatch"]:
            self.assertTrue(any(target in command for command in commands), target)
        for case in ["occurrences_are_encrypted_survive_reopen_and_cascade", "reindex_replaces_occurrences_instead_of_duplicating_them"]:
            self.assertTrue(any("backend_media_e2e" in command and case in command and "--exact" in command for command in commands), case)
        self.assertFalse(any("backend_media_profile" in command for command in commands))

    def test_backend_gate_checks_registered_media_transport_wrappers(self):
        from run_gate import verification_phases

        commands = verification_phases()["backend"]
        self.assertTrue(any(
            "scripts/verification/ipc-probe/Cargo.toml" in command
            and "transport" in command and "media_transport" in command
            and "corpus_transport" in command
            and "--test-threads=1" in command
            for command in commands
        ))

    def test_real_media_recognition_requires_explicit_opt_in(self):
        from run_gate import verification_phases

        regular = verification_phases()["backend"]
        self.assertFalse(any("backend_media_e2e" in command and "real_" in command for command in regular))
        opted_in = verification_phases(include_real_models=True)["backend"]
        self.assertTrue(any("backend_media_e2e" in command and "real_" in command and "--test-threads=1" in command for command in opted_in))

    def test_real_model_suites_require_explicit_opt_in(self):
        from run_gate import verification_phases

        for phase in ["inference", "backend"]:
            regular = verification_phases()[phase]
            cargo_tests = [command for command in regular if command[:2] == ["cargo", "test"]]
            self.assertTrue(cargo_tests)
            self.assertTrue(all("--lib" in command or "--test" in command for command in cargo_tests))
            self.assertFalse(any("real_models" in command or "backend_semantic_e2e" in command for command in regular))
        opted_in = verification_phases(include_real_models=True)
        self.assertTrue(any("real_models" in command for command in opted_in["inference"]))
        self.assertTrue(any("backend_semantic_e2e" in command for command in opted_in["backend"]))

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
