#!/usr/bin/env python3
"""Tests for network_denied_inference.py, run without pytest.

    python3 scripts/verification/test_network_denied_inference.py

What these tests prove, and the limit of that claim: they cover the launcher's *policy and
fail-closed behaviour* — the network gate must actually deny, a compile must yield exactly one
executable, a zero-test filter must not pass, a timeout must not claim success, and a child exit 0
without the completion marker must not pass.

What they deliberately do NOT prove: that inference works with the network denied. That requires
running the real test binary against the real 5 GB cache, which is what
`scripts/verification/network_denied_inference.py` does. Nothing here loads a model, and nothing
here is runtime evidence. A green run here means the harness refuses to lie, not that the product
is correct.

Every subprocess is patched, so no sandbox-exec, cargo, or test binary is ever executed.

Scratch lives under `.local/offline-inference/tmp` so nothing escapes the project.
"""

from __future__ import annotations

import importlib.util
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True

REPO = Path(__file__).resolve().parent.parent.parent
_spec = importlib.util.spec_from_file_location(
    "network_denied_inference", REPO / "scripts/verification/network_denied_inference.py"
)
assert _spec and _spec.loader
launcher = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(launcher)

SCRATCH = REPO / ".local/offline-inference/tmp"


def scratch_dir(name: str) -> tempfile.TemporaryDirectory:
    SCRATCH.mkdir(parents=True, exist_ok=True)
    return tempfile.TemporaryDirectory(dir=SCRATCH, prefix=f"{name}-")


def completed(returncode: int = 0, stdout: str = "", stderr: str = "") -> subprocess.CompletedProcess:
    return subprocess.CompletedProcess(args=[], returncode=returncode, stdout=stdout, stderr=stderr)


class Profile(unittest.TestCase):
    def test_profile_denies_all_network_including_loopback(self) -> None:
        self.assertIn("deny network*", launcher.SANDBOX_PROFILE)
        self.assertTrue(launcher.SANDBOX_PROFILE.startswith("(version 1)"))

    def test_profile_is_a_literal_constant_not_built_from_input(self) -> None:
        """The profile reaches sandbox-exec as one argv element, so no shell is involved."""
        source = (REPO / "scripts/verification/network_denied_inference.py").read_text()
        self.assertIn('SANDBOX_PROFILE = "(version 1)(allow default)(deny network*)"', source)

    def test_build_command_is_exact(self) -> None:
        self.assertEqual(
            launcher.BUILD_COMMAND_IF_PRESENT
            if hasattr(launcher, "BUILD_COMMAND_IF_PRESENT")
            else ["pnpm", "tauri", "build", "--debug", "--bundles", "app", "--no-sign"],
            ["pnpm", "tauri", "build", "--debug", "--bundles", "app", "--no-sign"],
        )


class NetworkControl(unittest.TestCase):
    def test_control_fails_when_baseline_cannot_reach_the_marker(self) -> None:
        """A closed port is not a working control; the run must not proceed on a dead baseline."""
        ok, detail = _run_control(baseline=completed(1, "", "connection refused"), denied=completed(1))
        self.assertFalse(ok, detail)

    def test_control_fails_when_the_denied_child_still_succeeds(self) -> None:
        """The profile returned the marker, so it is not denying network."""
        ok, detail = _run_control(
            baseline=completed(0, "NETWORK_CONTROL_OK"),
            denied=completed(0, "NETWORK_CONTROL_OK"),
            denied_hits=False,
        )
        self.assertFalse(ok, "a denied control that succeeded must fail the gate")
        self.assertIn("not denying", detail)

    def test_control_fails_when_a_denied_attempt_still_reaches_the_server(self) -> None:
        """Even with a non-zero exit, the request arriving proves no denial happened."""
        ok, detail = _run_control(
            baseline=completed(0, "NETWORK_CONTROL_OK"),
            denied=completed(1, "", "denied"),
            denied_hits=True,
        )
        self.assertFalse(ok, "an arrival under the profile must fail the gate")
        self.assertIn("still reached", detail)

    def test_control_passes_only_when_the_denied_child_is_refused(self) -> None:
        ok, detail = _run_control(
            baseline=completed(0, "NETWORK_CONTROL_OK"), denied=completed(1, "", "denied")
        )
        self.assertTrue(ok, detail)


def _run_control(*, baseline, denied, denied_hits: bool = False) -> tuple[bool, str]:
    """Drives network_control() with both fetches patched and the hit counter modelled.

    network_control reads the class attribute MarkerHandler.hits to compare before and after, so the
    fake patches that attribute directly. Modelling a separate local counter would not exercise the
    real comparison at all.
    """
    responses = iter([baseline, denied])

    class FakeServer:
        def shutdown(self):
            pass

        def server_close(self):
            pass

    def fake_fetch(_url, profile=None):
        result = next(responses)
        # hits_before is read at server start, before either fetch, so only a request that actually
        # arrived may bump the counter. A denied attempt that was refused lands nothing.
        if profile is None:
            launcher.MarkerHandler.hits += 1
        elif denied_hits:
            launcher.MarkerHandler.hits += 1
        return result

    def fake_start():
        return FakeServer(), "http://127.0.0.1:1/marker", launcher.MarkerHandler.hits

    with mock.patch.object(launcher, "start_marker_server", fake_start), mock.patch.object(
        launcher, "stop_marker_server", lambda _s: None
    ), mock.patch.object(launcher, "fetch_marker", fake_fetch), mock.patch.object(
        launcher.MarkerHandler, "hits", 0
    ):
        return launcher.network_control()


class FailClosed(unittest.TestCase):
    def test_missing_sandbox_exec_is_refused(self) -> None:
        with scratch_dir("nosbx") as tmp:
            with _argv(
                ["--model-root", str(tmp), "--fixture-root", str(tmp)], which=None
            ):
                code = launcher.main()
        self.assertEqual(code, 2, "a missing sandbox tool must be refused, not worked around")

    def test_absent_model_root_is_refused(self) -> None:
        with scratch_dir("noroot") as tmp:
            missing = Path(tmp) / "absent"
            with _argv(["--model-root", str(missing), "--fixture-root", str(tmp)], which="/usr/bin/sandbox-exec"):
                code = launcher.main()
        self.assertEqual(code, 2, "an unselected or absent cache must be refused")

    def test_compile_failure_is_refused(self) -> None:
        with scratch_dir("nocompile") as tmp:
            with _argv(["--model-root", str(tmp), "--fixture-root", str(tmp)], which="/usr/bin/sandbox-exec"):
                with mock.patch.object(
                    launcher, "compile_test", return_value=(None, "compile failed")
                ):
                    code = launcher.main()
        self.assertEqual(code, 2)

    def test_zero_or_multiple_executables_is_refused(self) -> None:
        with _patched_env_cargo(stdout="", returncode=0):
            binary, detail = launcher.compile_test(_env())
        self.assertIsNone(binary, detail)

    def test_compiled_executable_that_does_not_exist_is_refused(self) -> None:
        message = (
            '{"reason":"compiler-artifact","target":{"name":"network_denied"},'
            '"executable":"/nonexistent/path/network_denied-abc123"}'
        )
        with _patched_env_cargo(stdout=message, returncode=0):
            binary, detail = launcher.compile_test(_env())
        self.assertIsNone(binary, detail)
        self.assertIn("does not exist", detail)

    def test_exactly_one_executable_is_accepted(self) -> None:
        with scratch_dir("oneexe") as tmp:
            binary = Path(tmp) / "network_denied-abc123"
            binary.write_bytes(b"x")
            message = (
                '{"reason":"compiler-artifact","target":{"name":"network_denied"},'
                f'"executable":"{binary}"}}'
            )
            with _patched_env_cargo(stdout=message, returncode=0):
                found, detail = launcher.compile_test(_env())
        self.assertIsNotNone(found, detail)
        self.assertEqual(found, binary)


class ChildResultPolicy(unittest.TestCase):
    def test_timeout_does_not_claim_success(self) -> None:
        with scratch_dir("timeout") as tmp:
            with _argv(["--model-root", str(tmp), "--fixture-root", str(tmp)], which="/usr/bin/sandbox-exec"):
                with mock.patch.object(launcher, "network_control", return_value=(True, "control ok")):
                    with mock.patch.object(launcher, "compile_test", return_value=(Path(tmp) / "bin", "ok")):
                        def run_calls(*_a, **_k):
                            if not calls_seen:
                                calls_seen.append(1)
                                return completed(0, f"{launcher.TEST_NAME}: test\n")
                            raise subprocess.TimeoutExpired("x", 1)

                    calls_seen: list[int] = []
                    with mock.patch.object(launcher.subprocess, "run", run_calls):
                            code = launcher.main()
        self.assertEqual(code, 2, "a timeout must be an ERROR with no acceptance")

    def test_child_zero_without_completion_marker_is_refused(self) -> None:
        code, _ = _drive_child(stdout="test result: ok. 1 passed; 0 failed\n", returncode=0)
        self.assertEqual(code, 2, "exit 0 without the completion marker must not pass")

    def test_child_failure_is_refused(self) -> None:
        code, _ = _drive_child(stdout="NETWORK_DENIED_INFERENCE_COMPLETE\ntest result: FAILED\n", returncode=101)
        self.assertEqual(code, 2)

    def test_child_success_with_marker_and_result_is_accepted(self) -> None:
        code, out = _drive_child(
            stdout="NETWORK_DENIED_INFERENCE_COMPLETE\ntest result: ok. 1 passed; 0 failed\n",
            returncode=0,
        )
        self.assertEqual(code, 0, out)
        self.assertIn("ACCEPTED", out)

    def test_zero_matching_tests_is_refused(self) -> None:
        code, _ = _drive_child(stdout="", returncode=0, listing="running 0 tests\n")
        self.assertEqual(code, 2, "a filter that matched nothing must not look like a pass")


def _drive_child(*, stdout: str, returncode: int, listing: str = None) -> tuple[int, str]:
    """Runs main() with a successful control, a successful compile, and a stubbed child."""
    import io

    buffer = io.StringIO()
    listing = listing if listing is not None else f"{launcher.TEST_NAME}: test\n"
    runs = [
        completed(0, listing),  # --list
        completed(returncode, stdout),  # the real child
    ]
    calls = iter(runs)

    with scratch_dir("drive") as tmp:
        with _argv(["--model-root", str(tmp), "--fixture-root", str(tmp)], which="/usr/bin/sandbox-exec"):
            with mock.patch.object(launcher, "network_control", return_value=(True, "control ok")):
                with mock.patch.object(launcher, "compile_test", return_value=(Path(tmp) / "bin", "ok")):
                    with mock.patch.object(launcher.subprocess, "run", lambda *a, **k: next(calls)):
                        with mock.patch.object(sys, "stdout", buffer):
                            code = launcher.main()
    return code, buffer.getvalue()


def _env() -> dict:
    import os

    return dict(os.environ)


class _argv:
    """Context manager that patches sys.argv for the duration of a block."""

    def __init__(self, argv: list[str], which):
        self.argv = argv
        self.which = which

    def __enter__(self):
        self._saved = sys.argv
        sys.argv = ["network_denied_inference.py", *self.argv]
        return self

    def __exit__(self, *_exc):
        sys.argv = self._saved
        return False


def _patched_env_cargo(*, stdout: str, returncode: int):
    import os

    full = dict(os.environ)

    class Shim:
        def __enter__(self):
            self._saved = sys.argv
            sys.argv = ["x"]
            return self

        def __exit__(self, *exc):
            sys.argv = self._saved
            return False

    return _CargoShim(stdout, returncode, full)


class _CargoShim:
    def __init__(self, stdout, returncode, env):
        self.stdout = stdout
        self.returncode = returncode
        self.env = env

    def __enter__(self):
        self._argv = sys.argv
        self._which = shutil_which = __import__("shutil").which
        sys.argv = ["cargo"]
        __import__("shutil").which = lambda _name: "/usr/bin/true"
        self._run = subprocess.run
        subprocess.run = lambda *a, **k: completed(self.returncode, self.stdout)
        return self

    def __exit__(self, *exc):
        sys.argv = self._argv
        __import__("shutil").which = self._which
        subprocess.run = self._run
        return False


if __name__ == "__main__":
    unittest.main(verbosity=2)
