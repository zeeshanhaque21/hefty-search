#!/usr/bin/env python3
"""Tests for native-bundle-check.py, run without pytest.

    python3 scripts/test_native_bundle.py

The checker is the regression lock for the packaging contract, so these tests cover the logic that
decides pass or fail, using synthetic bundles under a project-local scratch directory.

Two things this file exists to prevent:

1. A checker that only ever sees a good bundle would also pass if it checked nothing, so the negative
   cases are the point: project paths, machine rpaths, a missing static ONNX Runtime, an external
   onnxruntime dylib, wrong architecture, a fat binary, a wrong bundle id, a missing bundle.
2. A checker that treats an *unavailable probe* as an acceptable result would pass on a machine
   where the inspection never ran. So every required probe has a case where the tool fails, plus a
   case where it succeeds but returns nothing useful. Both must fail the check.

Scratch files live under `.local/native-bundle/test-tmp/` rather than the host temp directory, so no
artefact escapes the project. Each case cleans up its own directory.
"""

from __future__ import annotations

import contextlib
import importlib.util
import plistlib
import shutil
import struct
import sys
import tempfile
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True

_REPO = Path(__file__).resolve().parent.parent
_spec = importlib.util.spec_from_file_location(
    "native_bundle_check", _REPO / "scripts/native-bundle-check.py"
)
assert _spec and _spec.loader
checker = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(checker)

MH_CIGAM = 0xCFFAEDFE  # byte-swapped 64-bit Mach-O magic, what `file` reports on arm64


def scratch_dir(name: str) -> tempfile.TemporaryDirectory:
    """A temp directory inside the project, created on demand and removed by the caller."""
    root = _REPO / ".local/native-bundle/test-tmp"
    root.mkdir(parents=True, exist_ok=True)
    return tempfile.TemporaryDirectory(dir=root, prefix=f"{name}-")


def write_macho(path: Path, text: str) -> None:
    """Writes a file whose `file` output looks like a Mach-O arm64 binary.

    The checker shells out to `file`, so the fixture only has to satisfy that text probe. It is not a
    loadable executable and is never executed.
    """
    path.write_bytes(struct.pack("<I", MH_CIGAM) + b"\x00" * 12 + text.encode())


def make_bundle(
    root: Path,
    *,
    bundle_id: str = checker.EXPECTED_BUNDLE_ID,
    executable: str = "hefty-search",
    minimum_os: str = "11.0",
) -> Path:
    """Builds the minimum directory shape a real .app has."""
    bundle = root / "Hefty Search.app"
    macos = bundle / "Contents/MacOS"
    (bundle / "Contents/Resources").mkdir(parents=True)
    macos.mkdir(parents=True)
    info = {
        "CFBundleIdentifier": bundle_id,
        "CFBundleExecutable": executable,
        "LSMinimumSystemVersion": minimum_os,
    }
    with (bundle / "Contents/Info.plist").open("wb") as handle:
        plistlib.dump(info, handle)
    write_macho(macos / "hefty-search", "platform-only\n")
    return bundle


class FakeRunner:
    """Stands in for the shell probes so the decision logic is what is under test."""

    def __init__(
        self,
        *,
        deps,
        rpaths,
        symbols,
        file_text,
        codesign_text,
        codesign_code,
        # Per-tool overrides for the exit status, so a probe failure can be simulated.
        codes: dict | None = None,
        outputs: dict | None = None,
    ):
        self.deps = deps
        self.rpaths = rpaths
        self.symbols = symbols
        self.file_text = file_text
        self.codesign_text = codesign_text
        self.codesign_code = codesign_code
        self.codes = codes or {}
        self.outputs = outputs or {}

    def __call__(self, *argv: str) -> tuple[int, str]:
        tool, flag = argv[0], (argv[1] if len(argv) > 1 else "")
        key = f"{tool} {flag}".strip()
        if tool == "file":
            return self.codes.get("file", 0), self.outputs.get("file", self.file_text)
        if tool == "otool":
            if flag == "-L":
                body = "".join(f"\t{d} (compatibility version 1.0.0)\n" for d in self.deps)
                default = f"{argv[2]}:\n{body}"
            else:
                body = "".join(f"          cmd LC_RPATH\n            path {p} (offset 12)\n" for p in self.rpaths)
                default = body
            return self.codes.get(key, 0), self.outputs.get(key, default)
        if tool == "nm":
            return self.codes.get("nm", 0), self.outputs.get("nm", self.symbols)
        if tool == "codesign":
            return self.codes.get("codesign", self.codesign_code), self.outputs.get(
                "codesign", self.codesign_text
            )
        return 0, ""


# Probes the checker requires before it will trust an inspection. All four exist
# on macOS; none of the first three exist on a Linux runner.
REQUIRED_PROBES = ("file", "otool", "nm", "codesign")


@contextlib.contextmanager
def probe_tools(available: tuple[str, ...] = REQUIRED_PROBES):
    """Decides whether the probes are present, so the host does not decide it for us.

    The checker asks the host whether each probe exists before trusting its output.
    That is the correct behaviour for a real bundle and the wrong thing to leave to
    chance in a logic test: `FakeRunner` replaces what a probe RETURNS, not whether
    the checker believes one is installed. On a machine without `otool` the checker
    therefore refused every bundle, including the good-bundle control, and 9 of
    these 24 cases went red for a reason that had nothing to do with the logic being
    tested.

    Scoped to the `check()` call and restored on the way out, failure included.
    Nothing in the checker is weakened and no checker source is edited: a case that
    wants the probes missing passes `available=()` and gets the real refusal, which
    is covered by its own test below.
    """
    real_which = shutil.which
    resolved = {name: f"/synthetic/probe/{name}" for name in available}

    def which(name: str):
        # A required probe that was not offered is genuinely absent, not "ask the
        # host". Anything else is none of this test's business.
        if name in REQUIRED_PROBES:
            return resolved.get(name)
        return real_which(name)

    with mock.patch.object(checker.shutil, "which", which):
        yield


def install(bundle: Path, *, probes: tuple[str, ...] = REQUIRED_PROBES, **kwargs) -> list[tuple[bool, str]]:
    """Runs the checker's decision logic against a synthetic bundle with stubbed probes."""
    checker.run = FakeRunner(**kwargs)
    with probe_tools(probes):
        return checker.check(bundle)


def good(**overrides):
    """Probe state for a bundle that should pass every check."""
    base = dict(
        deps=[
            "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit",
            "/usr/lib/libSystem.B.dylib",
        ],
        rpaths=[],
        symbols="00000001010eb714 T _OrtGetApiBase\n",
        file_text="Mach-O 64-bit executable arm64\n",
        codesign_text="CodeDirectory v=20400 flags=0x20002(adhoc,linker-signed)\n",
        codesign_code=0,
    )
    base.update(overrides)
    return base


def failures(results) -> list[str]:
    return [message for passed, message in results if not passed]


def check_bundle(tmp: Path, **overrides):
    bundle = make_bundle(tmp)
    return install(bundle, **good(**overrides))


# --- the positive control ----------------------------------------------------------


def test_good_bundle_passes() -> None:
    with scratch_dir("good") as tmp:
        reported = failures(check_bundle(Path(tmp)))
    # Built once. An earlier version passed `check_bundle(...)` a second time as the
    # assertion message, which only ran when the assertion had already failed, and
    # then raised FileExistsError from rebuilding the bundle. That replaced the real
    # diagnostic with a confusing one exactly when it was needed.
    assert not reported, reported


def test_missing_probe_tools_are_reported_not_assumed() -> None:
    with scratch_dir("notools") as tmp:
        bundle = make_bundle(Path(tmp))
        results = install(bundle, probes=(), **good())

    reported = " ".join(failures(results))
    for tool in ("otool", "nm", "codesign"):
        assert f"{tool} is not available" in reported, (tool, results)
    # A good bundle whose inspection never ran must not read as a pass. This is the
    # case that would otherwise be green on a machine missing every probe.
    assert len(failures(results)) >= 3, results


# --- artifact content ---------------------------------------------------------------


def test_project_path_dependency_is_rejected() -> None:
    with scratch_dir("projdep") as tmp:
        results = check_bundle(
            Path(tmp),
            deps=["/Users/someone/.cargo/registry/lib/libthing.dylib", "/usr/lib/libSystem.B.dylib"],
        )
    assert any("platform path" in f for f in failures(results)), results


def test_machine_specific_rpath_is_rejected() -> None:
    with scratch_dir("rpath") as tmp:
        results = check_bundle(
            Path(tmp), rpaths=["/Users/someone/project/.local/backend/target/debug"]
        )
    assert any("LC_RPATH" in f for f in failures(results)), results


def test_missing_static_ort_is_rejected() -> None:
    with scratch_dir("noort") as tmp:
        results = check_bundle(Path(tmp), symbols="no ort symbols here\n")
    assert any("statically linked" in f for f in failures(results)), results


def test_external_onnxruntime_dylib_is_rejected() -> None:
    with scratch_dir("extort") as tmp:
        results = check_bundle(
            Path(tmp), deps=["/usr/local/lib/libonnxruntime.1.23.0.dylib", "/usr/lib/libSystem.B.dylib"]
        )
    assert any("external onnxruntime" in f for f in failures(results)), results


def test_wrong_architecture_is_rejected() -> None:
    with scratch_dir("arch") as tmp:
        results = check_bundle(Path(tmp), file_text="Mach-O 64-bit executable x86_64\n")
    assert any("Mach-O" in f for f in failures(results)), results


def test_fat_binary_is_rejected() -> None:
    with scratch_dir("fat") as tmp:
        results = check_bundle(
            Path(tmp), file_text="Mach-O universal binary with 2 architectures: [arm64:x86_64]\n"
        )
    assert any("universal" in f for f in failures(results)), results


def test_wrong_bundle_id_is_rejected() -> None:
    with scratch_dir("bundleid") as tmp:
        bundle = make_bundle(Path(tmp), bundle_id="com.example.wrong")
        results = install(bundle, **good())
    assert any("CFBundleIdentifier" in f for f in failures(results)), results


def test_wrong_minimum_os_is_rejected() -> None:
    with scratch_dir("minos") as tmp:
        bundle = make_bundle(Path(tmp), minimum_os="10.15")
        results = install(bundle, **good())
    assert any("LSMinimumSystemVersion" in f for f in failures(results)), results


def test_missing_bundle_fails_cleanly() -> None:
    with scratch_dir("absent") as tmp:
        results = checker.check(Path(tmp) / "Not There.app")
    assert any("bundle exists" in f for f in failures(results)), results


# --- probe unavailability must not read as success ----------------------------------


def test_otool_l_failure_is_named_as_unknown_not_as_clean() -> None:
    """The failure must say the closure is unknown, so it cannot read as a pass."""
    with scratch_dir("otoolLname") as tmp:
        results = check_bundle(Path(tmp), codes={"otool -L": 1})
    joined = " ".join(failures(results)).lower()
    assert "otool -l" in joined and "unknown" in joined, joined


def test_otool_l_empty_output_fails_the_check() -> None:
    with scratch_dir("otoolLempty") as tmp:
        results = check_bundle(Path(tmp), outputs={"otool -L": "path/to/exe:\n"})
    assert any("otool -L" in f for f in failures(results)), results


def test_otool_l_failure_is_not_masked_by_matching_on_path() -> None:
    """A matching bundle path must not carry a bundle whose dependencies were never inspected."""
    with scratch_dir("otoolLmask") as tmp:
        results = check_bundle(Path(tmp), codes={"otool -L": 1})
    joined = " ".join(failures(results)).lower()
    assert "otool -l" in joined and "unknown" in joined, joined


def test_otool_l_failure_is_distinct_from_a_clean_run() -> None:
    with scratch_dir("otoolLdist") as tmp:
        failing = check_bundle(Path(tmp), codes={"otool -L": 1})
    with scratch_dir("otoolLok") as tmp:
        clean = check_bundle(Path(tmp))
    assert len(failures(failing)) > len(failures(clean)), (failures(failing), failures(clean))


def test_nm_failure_fails_the_check() -> None:
    with scratch_dir("nmfail") as tmp:
        results = check_bundle(Path(tmp), codes={"nm": 1})
    assert any("nm" in f for f in failures(results)), results


def test_nm_missing_symbol_while_failing_is_not_success() -> None:
    with scratch_dir("nmboth") as tmp:
        results = check_bundle(Path(tmp), codes={"nm": 1}, symbols="no ort here\n")
    assert failures(results), results


def test_file_probe_failure_fails_the_check() -> None:
    with scratch_dir("filefail") as tmp:
        results = check_bundle(Path(tmp), codes={"file": 1})
    assert any("file" in f for f in failures(results)), results


def test_otool_l_failure_wins_over_codesign_state() -> None:
    """The signature check must not be able to carry a bundle whose deps were never inspected."""
    with scratch_dir("combo") as tmp:
        results = check_bundle(Path(tmp), codes={"otool -L": 1}, codesign_code=0)
    assert failures(results), results


# --- codesign must distinguish 'unsigned' from 'probe failed' -----------------------


def test_codesign_arbitrary_error_is_not_accepted_as_unsigned() -> None:
    with scratch_dir("cserr") as tmp:
        results = check_bundle(
            Path(tmp), codesign_code=3, codesign_text="codesign: internal error, cannot run\n"
        )
    assert any("codesign" in f for f in failures(results)), (
        "a codesign failure is not evidence the bundle is unsigned",
        results,
    )


def test_codesign_absent_output_is_rejected() -> None:
    with scratch_dir("csempty") as tmp:
        results = check_bundle(Path(tmp), codesign_code=0, codesign_text="")
    assert any("codesign" in f for f in failures(results)), results


def test_codesign_adhoc_still_passes() -> None:
    """The real debug bundle is ad hoc, so that must remain an accepted state."""
    with scratch_dir("csadhoc") as tmp:
        results = check_bundle(
            Path(tmp),
            codesign_code=0,
            codesign_text="CodeDirectory v=20400 flags=0x20002(adhoc,linker-signed)\n",
        )
    assert not failures(results), failures(results)


# --- Info.plist path containment ----------------------------------------------------


def test_executable_name_with_parent_traversal_is_rejected() -> None:
    with scratch_dir("escape") as tmp:
        bundle = make_bundle(Path(tmp), executable="../../../etc/passwd")
        results = install(bundle, **good())
    assert any("CFBundleExecutable" in f for f in failures(results)), results


def test_executable_name_with_subdirectory_is_rejected() -> None:
    with scratch_dir("subdir") as tmp:
        bundle = make_bundle(Path(tmp), executable="MacOS/hefty-search")
        results = install(bundle, **good())
    assert any("CFBundleExecutable" in f for f in failures(results)), results


def test_absolute_executable_name_is_rejected() -> None:
    with scratch_dir("absname") as tmp:
        bundle = make_bundle(Path(tmp), executable="/usr/bin/true")
        results = install(bundle, **good())
    assert any("CFBundleExecutable" in f for f in failures(results)), results


TESTS = [v for k, v in sorted(globals().items()) if k.startswith("test_")]


def main() -> int:
    if shutil.which("codesign") is None and sys.platform == "darwin":
        print("[WARN] codesign not on PATH; the real-bundle check will report that as a failure")
    passed = 0
    failed: list[str] = []
    for test in TESTS:
        try:
            test()
        except AssertionError as error:
            failed.append(f"{test.__name__}: {error}")
        except Exception as error:  # noqa: BLE001
            failed.append(f"{test.__name__}: unexpected {type(error).__name__}: {error}")
        else:
            passed += 1
    for line in failed:
        print(f"[FAIL] {line}")
    print(f"\n{passed} passed, {len(failed)} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
