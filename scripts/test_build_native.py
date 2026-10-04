#!/usr/bin/env python3
"""Tests for build-native.py, run without pytest.

    python3 scripts/test_build_native.py

The helper is small, but three of its failure modes were wrong in ways a passing build would not
reveal: an option that was parsed but never used, an inherited environment variable that skipped
validation, and a root validator that accepted a directory where a library belongs. Each has cases
here.

Scope of what these tests prove, stated plainly because it matters:

- They prove *selection and validation* logic: which root is chosen, what is rejected, and what
  environment a build subprocess would receive.
- They do NOT prove the ONNX Runtime archive is linkable, ABI-correct, or content-verified. The only
  fixture is a synthetic `b"archive"` file. Real linkability is evidenced separately by the actual
  native build and by `scripts/native-bundle-check.py` against the real bundle.

No `pnpm` process is ever spawned here: the command execution point is patched out.

Scratch files live under `.local/native-bundle/helper/tmp/` so nothing escapes the project, and each
case cleans up its own directory.
"""

from __future__ import annotations

import importlib.util
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True

REPO = Path(__file__).resolve().parent.parent
_spec = importlib.util.spec_from_file_location("build_native", REPO / "scripts/build-native.py")
assert _spec and _spec.loader
build_native = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(build_native)

SCRATCH = REPO / ".local/native-bundle/helper/tmp"


def scratch_dir(name: str) -> tempfile.TemporaryDirectory:
    """A temp directory inside the project, created on demand and removed by the caller."""
    SCRATCH.mkdir(parents=True, exist_ok=True)
    return tempfile.TemporaryDirectory(dir=SCRATCH, prefix=f"{name}-")


def make_root(base: Path, *, name: str = "dist", body: bytes = b"archive") -> Path:
    """Creates a directory containing one file that stands in for a runtime archive."""
    root = base / name
    root.mkdir(parents=True)
    (root / "libonnxruntime.a").write_bytes(body)
    return root


def run_helper(argv: list[str], env: dict | None = None):
    """Runs build_native.main() with command execution patched out.

    Returns (exit_code, captured_call_kwargs_or_None, stdout+stderr).
    """
    buffer = __import__("io").StringIO()
    calls: list[tuple] = []

    def fake_call(command, cwd=None, env=None):
        calls.append((command, cwd, env))
        return 0

    full_env = dict(os.environ)
    full_env.pop("ORT_LIB_LOCATION", None)
    if env:
        full_env.update(env)

    with mock.patch.object(build_native.subprocess, "call", fake_call), mock.patch.object(
        sys, "argv", ["build-native.py", *argv]
    ), mock.patch.object(sys, "stdout", buffer), mock.patch("sys.stderr", buffer), mock.patch.dict(
        os.environ, full_env, clear=True
    ):
        try:
            code = build_native.main()
        except SystemExit as exit_request:
            # argparse exits 2 for an unknown or malformed option rather than returning. That is the
            # correct behaviour for a removed option, so it is modelled here instead of prevented.
            code = int(exit_request.code or 0)

    out = buffer.getvalue()
    return code, (calls[0] if calls else None), out


class RootValidation(unittest.TestCase):
    def test_valid_root_is_accepted(self) -> None:
        with scratch_dir("valid") as tmp:
            root = make_root(Path(tmp))
            self.assertEqual(build_native.validate_ort_root(root), [])

    def test_missing_root_is_rejected(self) -> None:
        with scratch_dir("missing") as tmp:
            problems = build_native.validate_ort_root(Path(tmp) / "nope")
        self.assertTrue(problems, "a missing root must be rejected")

    def test_file_instead_of_directory_is_rejected(self) -> None:
        with scratch_dir("notdir") as tmp:
            target = Path(tmp) / "not-a-dir"
            target.write_bytes(b"x")
            problems = build_native.validate_ort_root(target)
        self.assertTrue(problems, "a file must not pass as a root directory")

    def test_root_without_any_library_is_rejected(self) -> None:
        with scratch_dir("nolib") as tmp:
            root = Path(tmp) / "empty"
            root.mkdir()
            problems = build_native.validate_ort_root(root)
        self.assertTrue(problems, "a root with no runtime library must be rejected")

    def test_directory_named_like_the_library_is_rejected(self) -> None:
        """BUG 3: `exists` accepted a directory called `libonnxruntime.a`."""
        with scratch_dir("dirlib") as tmp:
            root = Path(tmp) / "dist"
            (root / "libonnxruntime.a").mkdir(parents=True)
            problems = build_native.validate_ort_root(root)
        self.assertTrue(problems, "a directory named like the library must be rejected")
        joined = " ".join(problems).lower()
        self.assertIn("regular", joined, joined)

    def test_zero_length_library_is_rejected(self) -> None:
        with scratch_dir("zerolen") as tmp:
            root = make_root(Path(tmp), body=b"")
            problems = build_native.validate_ort_root(root)
        self.assertTrue(problems, "an empty archive must be rejected")
        joined = " ".join(problems).lower()
        self.assertIn("empty", joined, joined)


class Selection(unittest.TestCase):
    def test_explicit_flag_is_validated_and_injected(self) -> None:
        with scratch_dir("flagok") as tmp:
            root = make_root(Path(tmp))
            code, call, _ = run_helper(["--ort-lib-location", str(root)])
        self.assertEqual(code, 0)
        assert call is not None
        command, _cwd, env = call
        self.assertEqual(env["ORT_LIB_LOCATION"], str(root.resolve()))
        self.assertEqual(env["CARGO_NET_OFFLINE"], "true")
        self.assertEqual(
            command, ["pnpm", "tauri", "build", "--debug", "--bundles", "app", "--no-sign"]
        )

    def test_explicit_bad_root_exits_2_without_building(self) -> None:
        with scratch_dir("flagbad") as tmp:
            code, call, out = run_helper(["--ort-lib-location", str(Path(tmp) / "absent")])
        self.assertEqual(code, 2)
        self.assertIsNone(call, "no build may run when the root is rejected")
        self.assertIn("does not exist", out)

    def test_inherited_root_is_validated(self) -> None:
        """BUG 2: an inherited ORT_LIB_LOCATION skipped validation entirely."""
        with scratch_dir("inhbad") as tmp:
            bad = Path(tmp) / "absent"
            code, call, out = run_helper([], env={"ORT_LIB_LOCATION": str(bad)})
        self.assertEqual(code, 2)
        self.assertIsNone(call, "an invalid inherited root must not start a build")
        self.assertIn("does not exist", out)

    def test_valid_inherited_root_is_injected(self) -> None:
        with scratch_dir("inhok") as tmp:
            root = make_root(Path(tmp))
            code, call, _ = run_helper([], env={"ORT_LIB_LOCATION": str(root)})
        self.assertEqual(code, 0)
        assert call is not None
        self.assertEqual(call[2]["ORT_LIB_LOCATION"], str(root.resolve()))

    def test_explicit_flag_overrides_inherited_root(self) -> None:
        """One selected root. An explicit good flag must win over a bad inherited value."""
        with scratch_dir("override") as tmp:
            good = make_root(Path(tmp), name="good")
            bad = Path(tmp) / "bad"
            code, call, _ = run_helper(
                ["--ort-lib-location", str(good)], env={"ORT_LIB_LOCATION": str(bad)}
            )
        self.assertEqual(code, 0, "the bad inherited value must not be consulted")
        assert call is not None
        self.assertEqual(call[2]["ORT_LIB_LOCATION"], str(good.resolve()))

    def test_explicit_flag_overrides_valid_inherited_root(self) -> None:
        with scratch_dir("override2") as tmp:
            inherited = make_root(Path(tmp), name="inherited")
            chosen = make_root(Path(tmp), name="chosen")
            code, call, _ = run_helper(
                ["--ort-lib-location", str(chosen)], env={"ORT_LIB_LOCATION": str(inherited)}
            )
        self.assertEqual(code, 0)
        assert call is not None
        self.assertEqual(call[2]["ORT_LIB_LOCATION"], str(chosen.resolve()))

    def test_absent_variable_injects_no_ort_location(self) -> None:
        code, call, out = run_helper([])
        self.assertEqual(code, 0)
        assert call is not None
        self.assertNotIn("ORT_LIB_LOCATION", call[2])
        self.assertEqual(call[2]["CARGO_NET_OFFLINE"], "true")
        self.assertIn("resolver", out)

    def test_default_message_does_not_promise_the_cache_will_work(self) -> None:
        """An offline build with a populated cache was observed to fail, so do not imply otherwise."""
        _code, _call, out = run_helper([])
        lowered = out.lower()
        self.assertNotIn("unless the archive is already in ort's cache", lowered)


class RemovedOption(unittest.TestCase):
    def test_target_option_is_rejected(self) -> None:
        """BUG 1: --target was parsed but never reached the command, so it was silently ignored."""
        code, call, out = run_helper(["--target", "aarch64-pc-windows-msvc"])
        self.assertEqual(code, 2, "an unsupported option must exit 2 from argparse")
        self.assertIsNone(call, "no build may run when an unsupported option is given")
        self.assertIn("--target", out)

    def test_target_option_rejected_even_with_a_valid_root(self) -> None:
        with scratch_dir("targetflag") as tmp:
            root = make_root(Path(tmp))
            code, call, _ = run_helper(
                ["--target", "x86_64-apple-darwin", "--ort-lib-location", str(root)]
            )
        self.assertEqual(code, 2)
        self.assertIsNone(call)

    def test_no_target_option_is_advertised_in_help(self) -> None:
        buffer = __import__("io").StringIO()
        with mock.patch.object(sys, "argv", ["build-native.py", "--help"]), mock.patch.object(
            sys, "stdout", buffer
        ):
            with self.assertRaises(SystemExit):
                build_native.main()
        self.assertNotIn("--target", buffer.getvalue())


class CommandShape(unittest.TestCase):
    def test_command_is_the_real_mac_app_build_and_runs_in_the_repo(self) -> None:
        with scratch_dir("shape") as tmp:
            root = make_root(Path(tmp))
            _code, call, _ = run_helper(["--ort-lib-location", str(root)])
        assert call is not None
        command, cwd, _env = call
        self.assertEqual(
            command, ["pnpm", "tauri", "build", "--debug", "--bundles", "app", "--no-sign"]
        )
        self.assertEqual(Path(cwd), REPO)

    def test_build_exit_status_is_propagated(self) -> None:
        buffer = __import__("io").StringIO()
        with scratch_dir("prop") as tmp:
            root = make_root(Path(tmp))
            with mock.patch.object(
                build_native.subprocess, "call", lambda *a, **k: 17
            ), mock.patch.object(sys, "argv", ["build-native.py", "--ort-lib-location", str(root)]):
                with mock.patch.object(sys, "stdout", buffer), mock.patch.dict(os.environ, {}, clear=True):
                    os.environ["ORT_LIB_LOCATION"] = str(root)
                    code = build_native.main()
                    os.environ.pop("ORT_LIB_LOCATION", None)
        self.assertEqual(code, 17, "a failing build must not be reported as success")

    def test_dry_run_does_not_build(self) -> None:
        with scratch_dir("dry") as tmp:
            root = make_root(Path(tmp))
            code, call, out = run_helper(["--ort-lib-location", str(root), "--dry-run"])
        self.assertEqual(code, 0)
        self.assertIsNone(call, "--dry-run must not run the command")
        self.assertIn("pnpm tauri build", out)

    def test_no_global_config_is_created_or_mutated(self) -> None:
        """The repository must not gain a machine-specific override as a side effect of building."""
        with scratch_dir("noglobal") as tmp:
            root = make_root(Path(tmp))
            run_helper(["--ort-lib-location", str(root)])
        self.assertFalse((REPO / ".cargo" / "config.toml").exists())
        self.assertFalse((REPO / ".cargo").exists())

    def test_helper_does_not_mutate_the_ambient_environment(self) -> None:
        with scratch_dir("nomutate") as tmp:
            root = make_root(Path(tmp))
            run_helper(["--ort-lib-location", str(root)])
        self.assertNotIn("ORT_LIB_LOCATION", os.environ)


if __name__ == "__main__":
    unittest.main(verbosity=2)
