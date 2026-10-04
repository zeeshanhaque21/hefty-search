#!/usr/bin/env python3
"""Tests for native-bundle-check.py, run without pytest.

    python3 scripts/test_native_bundle.py

The checker is the regression lock for the packaging contract, so these tests cover the logic that
decides pass or fail, using synthetic bundles under a temp directory. No real .app is built and no
process is launched as a GUI.

The negative cases matter most: a checker that only ever sees a good bundle would also pass if it
checked nothing.
"""

from __future__ import annotations

import plistlib
import struct
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import importlib.util  # noqa: E402

_spec = importlib.util.spec_from_file_location(
    "native_bundle_check", Path(__file__).resolve().parent / "native-bundle-check.py"
)
assert _spec and _spec.loader
checker = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(checker)

ARM64_MAGIC = 0xFEEDFACF  # MH_MAGIC_64
MH_CIGAM = 0xCFFAEDFE  # byte-swapped magic, what `file` sees on a little-endian arm64 Mach-O


def write_macho(path: Path, text: str) -> None:
    """A file whose `file` output looks like a Mach-O arm64 binary.

    The checker shells out to `file`, so the fixture only has to satisfy that probe's text match; it
    is not a loadable executable and is never executed.
    """
    header = struct.pack("<I", MH_CIGAM) + b"\x00" * 12
    path.write_bytes(header + text.encode())


def make_bundle(
    root: Path,
    *,
    bundle_id: str = checker.EXPECTED_BUNDLE_ID,
    dep_paths: list[str] | None = None,
    extra_rpaths: list[str] | None = None,
    has_ort: bool = True,
) -> Path:
    bundle = root / "Hefty Search.app"
    macos = bundle / "Contents/MacOS"
    resources = bundle / "Contents/Resources"
    macos.mkdir(parents=True)
    resources.mkdir(parents=True)

    info = {
        "CFBundleIdentifier": bundle_id,
        "CFBundleExecutable": "hefty-search",
        "LSMinimumSystemVersion": "11.0",
    }
    with (bundle / "Contents/Info.plist").open("wb") as handle:
        plistlib.dump(info, handle)

    deps = dep_paths if dep_paths is not None else [
        "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit",
        "/usr/lib/libSystem.B.dylib",
    ]
    write_macho(macos / "hefty-search", "platform-only\n")

    # The checker reads otool/nm/codesign output, so it is stubbed per test rather than faked here.
    return bundle


class FakeRunner:
    """Stands in for the shell probes so the decision logic is what is under test."""

    def __init__(self, *, deps, rpaths, symbols, file_text, codesign_text, codesign_code):
        self.deps = deps
        self.rpaths = rpaths
        self.symbols = symbols
        self.file_text = file_text
        self.codesign_text = codesign_text
        self.codesign_code = codesign_code

    def __call__(self, *argv: str) -> tuple[int, str]:
        tool = argv[0]
        if tool == "file":
            return 0, self.file_text
        if tool == "otool":
            if argv[1] == "-L":
                body = "".join(f"\t{d} (compatibility version 1.0.0)\n" for d in self.deps)
                return 0, f"{argv[2]}:\n{body}"
            body = "".join(f"          cmd LC_RPATH\n            path {p} (offset 12)\n" for p in self.rpaths)
            return 0, body
        if tool == "nm":
            return 0, self.symbols
        if tool == "codesign":
            return self.codesign_code, self.codesign_text
        return 0, ""


def install(bundle: Path, **kwargs) -> list[tuple[bool, str]]:
    """Runs the checker's decision logic against a synthetic bundle with stubbed probes."""
    checker.run = FakeRunner(**kwargs)
    return checker.check(bundle)


def good_runner(**overrides):
    base = dict(
        deps=["/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit", "/usr/lib/libSystem.B.dylib"],
        rpaths=[],
        symbols="00000001010eb714 T _OrtGetApiBase\n",
        file_text="Mach-O 64-bit executable arm64\n",
        codesign_text="CodeDirectory flags=0x20002(adhoc,linker-signed)\n",
        codesign_code=0,
    )
    base.update(overrides)
    return base


def failures(results) -> list[str]:
    return [m for passed, m in results if not passed]


def test_good_bundle_passes() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        bundle = make_bundle(Path(tmp))
        results = install(bundle,
        deps=[
            "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit",
            "/usr/lib/libSystem.B.dylib",
        ],
        rpaths=[],
        symbols="00000001010eb714 T _OrtGetApiBase\n",
        file_text=f"{bundle}: Mach-O 64-bit executable {checker.EXPECTED_ARCH}\n",
        codesign_text="CodeDirectory flags=0x20002(adhoc,linker-signed)\n",
        codesign_code=0,
    )
    assert not failures(results), failures(results)


def test_project_path_dependency_is_rejected() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        bundle = make_bundle(Path(tmp))
        results = install(bundle,
        deps=["/Users/someone/.cargo/registry/lib/libthing.dylib", "/usr/lib/libSystem.B.dylib"],
        rpaths=[],
        symbols="_OrtGetApiBase\n",
        file_text="Mach-O 64-bit executable arm64\n",
        codesign_text="adhoc\n",
        codesign_code=0,
    )
    assert any("platform path" in f for f in failures(results)), results
    assert any("build machine path" in f for f in failures(results)), results


def test_machine_specific_rpath_is_rejected() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        bundle = make_bundle(Path(tmp))
        results = install(bundle,
        deps=["/usr/lib/libSystem.B.dylib"],
        rpaths=["/Users/someone/project/.local/backend/target/debug"],
        symbols="_OrtGetApiBase\n",
        file_text="Mach-O 64-bit executable arm64\n",
        codesign_text="adhoc\n",
        codesign_code=0,
    )
    assert any("LC_RPATH" in f for f in failures(results)), results


def test_missing_static_ort_is_rejected() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        bundle = make_bundle(Path(tmp))
        results = install(bundle,
        deps=["/usr/lib/libSystem.B.dylib"],
        rpaths=[],
        symbols="no ort symbols here\n",
        file_text="Mach-O 64-bit executable arm64\n",
        codesign_text="adhoc\n",
        codesign_code=0,
    )
    assert any("statically linked" in f for f in failures(results)), results


def test_external_onnxruntime_dylib_is_rejected() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        bundle = make_bundle(Path(tmp))
        results = install(bundle,
        deps=["/usr/local/lib/libonnxruntime.1.23.0.dylib", "/usr/lib/libSystem.B.dylib"],
        rpaths=[],
        symbols="_OrtGetApiBase\n",
        file_text="Mach-O 64-bit executable arm64\n",
        codesign_text="adhoc\n",
        codesign_code=0,
    )
    assert any("external onnxruntime" in f for f in failures(results)), results


def test_wrong_architecture_is_rejected() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        bundle = make_bundle(Path(tmp))
        results = install(bundle,
        deps=["/usr/lib/libSystem.B.dylib"],
        rpaths=[],
        symbols="_OrtGetApiBase\n",
        file_text="Mach-O 64-bit executable x86_64\n",
        codesign_text="adhoc\n",
        codesign_code=0,
    )
    assert any("Mach-O" in f for f in failures(results)), results


def test_fat_binary_is_rejected() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        bundle = make_bundle(Path(tmp))
        results = install(bundle,
        deps=["/usr/lib/libSystem.B.dylib"],
        rpaths=[],
        symbols="_OrtGetApiBase\n",
        file_text="Mach-O universal binary with 2 architectures: [arm64:x86_64]\n",
        codesign_text="adhoc\n",
        codesign_code=0,
    )
    assert any("universal" in f for f in failures(results)), results


def test_wrong_bundle_id_is_rejected() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        bundle = make_bundle(Path(tmp), bundle_id="com.example.wrong")
        results = install(
            bundle,
            deps=["/usr/lib/libSystem.B.dylib"],
            rpaths=[],
            symbols="_OrtGetApiBase\n",
            file_text="Mach-O 64-bit executable arm64\n",
            codesign_text="adhoc\n",
            codesign_code=0,
        )
    assert any("CFBundleIdentifier" in f for f in failures(results)), results


def test_missing_bundle_fails_cleanly() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        results = checker.check(Path(tmp) / "Not There.app")
    assert failures(results), "a missing bundle must not report success"
    assert any("bundle exists" in f for f in failures(results)), results


TESTS = [v for k, v in sorted(globals().items()) if k.startswith("test_")]


def main() -> int:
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
