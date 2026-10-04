#!/usr/bin/env python3
"""Structural validation of a built macOS .app bundle for Hefty Search.

This checks the *shape* of a delivered artifact: identity, minimum OS, architecture, and whether the
binary can resolve every library it needs on a machine that has nothing from this project.

It never launches the app. That is deliberate: a GUI is not started here, so this is safe to run
while a console session is held, and no keychain or window-server access happens.

What it deliberately does NOT claim: that the app runs, that any route renders, that inference
produces an embedding, that the UI assets are usable, or that the app is signed. Those need a native
review and a real launch. An unsigned debug bundle is not a release artefact.

Every required probe must actually succeed. If `otool`, `nm`, `file` or `codesign` cannot run, or
succeed but return nothing parseable, the check FAILS. An inspection that did not run is not a
passing inspection, and a probe error must never be reported as "unsigned, which is fine".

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
EXPECTED_MINIMUM_OS = "11.0"

# Paths a machine without this project can still satisfy.
PLATFORM_PATH_PREFIXES = ("/System/", "/usr/lib/")

# Anything containing these is specific to the machine that built it.
MACHINE_PATH_MARKERS = ("/Users/", ".cargo/registry", "hefty-search/", "ort.pyke.io", "/tmp/")


def default_bundle() -> Path:
    here = Path(__file__).resolve().parent.parent
    return here / ".local/backend/target/debug/bundle/macos/Hefty Search.app"


def run(*argv: str) -> tuple[int, str]:
    proc = subprocess.run(argv, capture_output=True, text=True, check=False)
    return proc.returncode, (proc.stdout or "") + (proc.stderr or "")


def _tool_missing(results: list[tuple[bool, str]], tool: str) -> None:
    """Records the missing-tool failure. The caller must stop using that tool afterwards."""
    results.append((False, f"{tool} is not available, so this check could not be performed"))
    _MISSING.add(tool)


# Tools this process discovered to be absent. Checkers consult it so a later probe failure can say
# "could not be performed" rather than pretending the artifact was inspected.
_MISSING: set[str] = set()


def _is_safe_executable_name(name: str) -> bool:
    """True only for a bare filename inside the bundle.

    `CFBundleExecutable` comes from the artifact under inspection, so it is treated as untrusted
    input. Joining it onto `Contents/MacOS` without this check would let a crafted plist point the
    read at any file on the machine.
    """
    if not name or name in {".", ".."}:
        return False
    if name != Path(name).name:
        return False
    if "/" in name or "\\" in name or name.startswith("."):
        return False
    return name == name.strip() and "\x00" not in name


def check(bundle: Path) -> list[tuple[bool, str]]:
    results: list[tuple[bool, str]] = []
    _MISSING.clear()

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
    ok(
        bundle_id == EXPECTED_BUNDLE_ID,
        f"CFBundleIdentifier == {EXPECTED_BUNDLE_ID} (got {bundle_id!r})",
    )

    minimum_os = info.get("LSMinimumSystemVersion")
    ok(
        str(minimum_os) == EXPECTED_MINIMUM_OS,
        f"LSMinimumSystemVersion == {EXPECTED_MINIMUM_OS} (got {minimum_os!r})",
    )

    exe_name = info.get("CFBundleExecutable")
    ok(bool(exe_name), f"CFBundleExecutable is set ({exe_name!r})")
    ok(
        bool(exe_name) and _is_safe_executable_name(str(exe_name)),
        "CFBundleExecutable is a bare filename with no path separator",
    )
    if not exe_name or not _is_safe_executable_name(str(exe_name)):
        return results

    exe = bundle / "Contents/MacOS" / exe_name
    ok(exe.is_file(), f"executable present at Contents/MacOS/{exe_name}")
    if not exe.is_file():
        return results

    # --- architecture -------------------------------------------------------------------
    if shutil.which("file"):
        code, file_out = run("file", str(exe))
        ok(code == 0, "`file` probe succeeded on the executable")
        ok(
            code == 0 and "Mach-O" in file_out and EXPECTED_ARCH in file_out,
            f"executable is a Mach-O {EXPECTED_ARCH} binary",
        )
        ok(
            code == 0 and "x86_64" not in file_out,
            "executable is not a universal/fat binary",
        )
    else:
        _tool_missing(results, "file")
        ok(False, "architecture could not be determined because `file` is unavailable")

    # --- linked libraries ---------------------------------------------------------------
    deps: list[str] = []
    if shutil.which("otool"):
        code, link_out = run("otool", "-L", str(exe))
        ok(code == 0, "`otool -L` succeeded, so the dependency list was actually read")
        if code == 0:
            deps = [
                line.strip().split(" (")[0]
                for line in link_out.splitlines()[1:]
                if line.startswith("\t") and line.strip()
            ]
            ok(bool(deps), f"executable declares {len(deps)} linked libraries")
            if not deps:
                ok(False, "`otool -L` produced no parseable library entries, so portability is unverified")
        else:
            ok(False, "`otool -L` failed, so the dependency closure is unknown")
            ok(False, "cannot confirm every linked library is a platform path")
            ok(False, "cannot confirm no linked library points at a build machine path")
            ok(False, "cannot confirm the executable avoids an external onnxruntime dylib")
    else:
        _tool_missing(results, "otool")
        ok(False, "dependency closure could not be checked because `otool` is unavailable")

    off_platform = [d for d in deps if not d.startswith(PLATFORM_PATH_PREFIXES)]
    ok(not off_platform, "every linked library is a platform path" + (f" (offenders: {off_platform})" if off_platform else ""))

    machine_specific = [d for d in deps if any(m in d for m in MACHINE_PATH_MARKERS)]
    ok(
        not machine_specific,
        "no linked library points at a build machine path"
        + (f" (found: {machine_specific})" if machine_specific else ""),
    )

    # --- rpaths --------------------------------------------------------------------------
    if shutil.which("otool") and "otool" not in _MISSING:
        code, rpath_out = run("otool", "-l", str(exe))
        ok(code == 0, "`otool -l` succeeded, so load commands were actually read")
        if code == 0:
            rpaths = re.findall(r"^\s*path (.+?) \(offset", rpath_out, re.MULTILINE)
            bad_rpaths = [p for p in rpaths if any(m in p for m in MACHINE_PATH_MARKERS)]
            ok(
                not bad_rpaths,
                f"no machine-specific LC_RPATH ({len(rpaths)} rpath(s) found)"
                + (f" (offenders: {bad_rpaths})" if bad_rpaths else ""),
            )
        else:
            ok(False, "`otool -l` failed, so LC_RPATH entries are unknown")

    # --- ONNX Runtime is static ----------------------------------------------------------
    if shutil.which("nm"):
        code, nm_out = run("nm", "-a", str(exe))
        ok(code == 0, "`nm` succeeded, so the symbol table was actually read")
        ok(
            code == 0 and "_OrtGetApiBase" in nm_out,
            "ONNX Runtime is statically linked into the executable (_OrtGetApiBase present)",
        )
    else:
        _tool_missing(results, "nm")
        ok(False, "could not confirm ONNX Runtime is statically linked because `nm` is unavailable")

    ok(
        "onnxruntime" not in " ".join(deps).lower(),
        "executable does not depend on an external onnxruntime dylib",
    )

    # --- signature state ------------------------------------------------------------------
    # An unsigned or ad hoc debug bundle is expected here. A codesign *failure* is not: it means the
    # state is unknown, so it fails rather than being read as "unsigned".
    if shutil.which("codesign"):
        code, cs_out = run("codesign", "-dv", str(bundle))
        adhoc = "adhoc" in cs_out
        # codesign -dv exits non-zero for an unsigned bundle, so the code alone cannot decide this.
        known_unsigned = "code object is not signed at all" in cs_out or "not signed" in cs_out
        if not cs_out.strip():
            # Exited 0 with nothing to say: the signature state is unknown, not "fine".
            ok(False, "codesign produced no output, so the signature state could not be determined")
        elif adhoc:
            ok(True, "bundle is ad hoc signed, as expected for a debug bundle")
        elif known_unsigned and code != 0:
            ok(True, "bundle is unsigned, as expected for a debug bundle")
        elif code == 0:
            ok(True, "bundle carries a code signature (not a debug-bundle expectation, but not a failure)")
        else:
            ok(False, f"codesign could not determine the signature state (exit {code}): {cs_out.strip()[:120]}")
    else:
        _tool_missing(results, "codesign")
        ok(False, "signature state could not be checked because `codesign` is unavailable")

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
