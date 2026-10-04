#!/usr/bin/env python3
"""Structural validation of a built macOS .app bundle for Hefty Search.

This checks the *shape* of a delivered artifact: identity, architecture, and whether the binary can
resolve every library it needs on a machine that has nothing from this project. It does not launch
the app, and it is not an acceptance test. A GUI is never started here, so this is safe to run while
a console session is held.

What it deliberately does NOT claim: that the app runs, that any route renders, that inference
produces an embedding, or that the app is signed. Those need a native review and a real launch, and
the unsigned debug bundle is not a release artefact.

Usage:
    python3 scripts/native-bundle-check.py [path/to/Hefty Search.app]

Exits 0 when every check passes, 1 otherwise, printing one line per check.
"""

from __future__ import annotations

import plistlib
import re
import shutil
import subprocess
import sys
from pathlib import Path

EXPECTED_BUNDLE_ID = "com.zeeshanhaque.heftysearch"
EXPECTED_ARCH = "arm64"
# Paths a machine without this project can still satisfy.
PLATFORM_PATH_PREFIXES = ("/System/", "/usr/lib/")
# Anything containing the user's home or a project-relative path is machine-specific.
MACHINE_PATH_MARKERS = ("/Users/", ".cargo/registry", "hefty-search/", "ort.pyke.io", "/tmp/")


def default_bundle() -> Path:
    here = Path(__file__).resolve().parent.parent
    return (
        here / ".local/backend/target/debug/bundle/macos/Hefty Search.app"
    )


def run(*argv: str) -> tuple[int, str]:
    proc = subprocess.run(argv, capture_output=True, text=True, check=False)
    return proc.returncode, (proc.stdout or "") + (proc.stderr or "")


def check(bundle: Path) -> list[tuple[bool, str]]:
    results: list[tuple[bool, str]] = []

    def ok(condition: bool, message: str) -> None:
        results.append((condition, message))

    ok(bundle.is_dir(), f"bundle exists at {bundle}")
    if not bundle.is_dir():
        return results

    plist_path = bundle / "Contents/Info.plist"
    ok(plist_path.is_file(), "Contents/Info.plist present")
    if not plist_path.is_file():
        return results

    with plist_path.open("rb") as handle:
        info = plistlib.load(handle)

    bundle_id = info.get("CFBundleIdentifier")
    ok(bundle_id == EXPECTED_BUNDLE_ID, f"CFBundleIdentifier == {EXPECTED_BUNDLE_ID} (got {bundle_id!r})")

    exe_name = info.get("CFBundleExecutable")
    ok(bool(exe_name), f"CFBundleExecutable is set ({exe_name!r})")
    if not exe_name:
        return results

    exe = bundle / "Contents/MacOS" / exe_name
    ok(exe.is_file(), f"executable present at Contents/MacOS/{exe_name}")
    if not exe.is_file():
        return results

    _, file_out = run("file", str(exe))
    is_arm64 = "arm64" in file_out and "Mach-O" in file_out
    ok(is_arm64, f"executable is a Mach-O {EXPECTED_ARCH} binary")
    ok("x86_64" not in file_out, "executable is not a universal/fat binary")

    # Every dylib and framework it links must be resolvable without this project.
    code, link_out = run("otool", "-L", str(exe))
    ok(code == 0, "otool -L succeeded")
    deps = [
        line.strip().split(" (")[0]
        for line in link_out.splitlines()[1:]
        if line.startswith("\t") and line.strip()
    ]
    ok(bool(deps), f"executable declares {len(deps)} linked libraries")
    off_platform = [d for d in deps if not d.startswith(PLATFORM_PATH_PREFIXES)]
    ok(
        not off_platform,
        "every linked library is a platform path"
        + (f" (offenders: {off_platform})" if off_platform else ""),
    )

    machine_specific = [d for d in deps if any(m in d for m in MACHINE_PATH_MARKERS)]
    ok(
        not machine_specific,
        "no linked library points at a build machine path"
        + (f" (found: {machine_specific})" if machine_specific else ""),
    )

    # LC_RPATH entries are searched before the platform paths, so a project-local one would make the
    # bundle resolve on this machine only.
    _, rpath_out = run("otool", "-l", str(exe))
    rpaths = re.findall(r"^\s*path (.+?) \(offset", rpath_out, re.MULTILINE)
    bad_rpaths = [p for p in rpaths if any(m in p for m in MACHINE_PATH_MARKERS)]
    ok(
        not bad_rpaths,
        f"no machine-specific LC_RPATH ({len(rpaths)} rpath(s) found)"
        + (f" (offenders: {bad_rpaths})" if bad_rpaths else ""),
    )

    # ONNX Runtime is statically linked, so it must be inside the binary rather than resolved at
    # runtime. This is what makes the bundle portable to a machine without an ORT install.
    if shutil.which("nm"):
        _, nm_out = run("nm", "-a", str(exe))
        has_ort = "_OrtGetApiBase" in nm_out
        ok(has_ort, "ONNX Runtime is statically linked into the executable (_OrtGetApiBase present)")
    else:
        ok(False, "nm unavailable, cannot confirm ONNX Runtime is statically linked")

    _, ldd_out = run("otool", "-L", str(exe))
    ok(
        "onnxruntime" not in ldd_out.lower(),
        "executable does not depend on an external onnxruntime dylib",
    )

    # Unsigned debug bundle: the linker signs ad hoc. A real Developer ID would be a different
    # artefact and is not expected here.
    if shutil.which("codesign"):
        code, cs_out = run("codesign", "-dv", str(bundle))
        adhoc = "adhoc" in cs_out
        ok(
            code != 0 or adhoc,
            "bundle is unsigned or ad hoc only, as expected for a debug bundle"
            f" ({'adhoc' if adhoc else 'unsigned' if code != 0 else cs_out.splitlines()[:1]})",
        )
    else:
        ok(False, "codesign unavailable, cannot inspect signature state")

    ok((bundle / "Contents/Resources").is_dir(), "Contents/Resources directory present")

    return results


def main() -> int:
    bundle = Path(sys.argv[1]) if len(sys.argv) > 1 else default_bundle()
    results = check(bundle)
    width = max((len(m) for _, m in results), default=10)
    for passed, message in results:
        print(f"[{'PASS' if passed else 'FAIL'}] {message:<{width}}")
    failures = [m for passed, m in results if not passed]
    print()
    print(f"{len(results) - len(failures)} passed, {len(failures)} failed for {bundle}")
    if failures:
        print("NOTE: structure only. This is not app acceptance and does not prove the app runs.")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
