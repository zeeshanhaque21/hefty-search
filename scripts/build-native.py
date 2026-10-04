#!/usr/bin/env python3
"""Builds the unsigned macOS debug .app bundle, optionally against a specific ONNX Runtime root.

Why this script exists at all: an offline native build needs ort-sys to link a prebuilt
`libonnxruntime` that is already on disk. ort-sys is told where that is with the `ORT_LIB_LOCATION`
environment variable, and the obvious place to put it, a global `.cargo/config.toml` `[env]` entry,
is wrong: an absolute path under one developer's home directory breaks every other checkout and
every non-macOS machine, and a statically linked artifact does not make the build configuration
portable.

So the setting is supplied here instead, to one chosen build subprocess, and nowhere else. An
ordinary `cargo build` or `pnpm tauri build` with no flag gets no `ORT_LIB_LOCATION` at all and uses
ort's own pinned resolver, exactly as before. This script never writes a config file.

The real command is not hidden or wrapped: this runs `pnpm tauri build` with the same arguments and
inherits stdout, stderr and exit status, so the terminal output is the genuine build output.

Scope, deliberately narrow:

- macOS debug `.app` only. This is not a cross-compilation helper. There is no `--target` option,
  because an ONNX Runtime archive is built for one host architecture and pretending otherwise by
  accepting a target and then ignoring it would be worse than not offering it. Ordinary `cargo` and
  `pnpm tauri build` remain the path for other platforms and are untouched.
- The root check proves a plausible file is present. It does NOT prove the archive is linkable,
  ABI-correct, or content-verified. Real linkability is evidenced by an actual build plus
  `scripts/native-bundle-check.py` against the real bundle.

Usage:
    python3 scripts/build-native.py --ort-lib-location <dir-containing-libonnxruntime>
    python3 scripts/build-native.py                      # ordinary build, ort resolves normally
    ORT_LIB_LOCATION=<dir> python3 scripts/build-native.py

Options:
    --ort-lib-location DIR   Directory holding libonnxruntime for this host. Validated before use.
    --dry-run                Print the command and the injected environment, run nothing.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent

# ort-sys names its macOS archive libonnxruntime.a; other hosts use a versioned soname. Both are
# accepted so the same selection check is not macOS-only in principle.
ORT_LIBRARY_NAMES = (
    "libonnxruntime.a",
    "libonnxruntime.dylib",
    "libonnxruntime.so",
    "libonnxruntime.so.1",
)

# The genuine build. Not parameterised, because this helper exists to run exactly one thing.
BUILD_COMMAND = ["pnpm", "tauri", "build", "--debug", "--bundles", "app", "--no-sign"]


def validate_ort_root(root: Path) -> list[str]:
    """Returns problems with `root` as an ONNX Runtime location. Empty means it is usable.

    Checks existence, directory-ness, and that a supported library is a regular non-empty file.
    Regular and non-empty matter: `Path.exists` alone accepts a directory named `libonnxruntime.a`
    and accepts a zero-length file, both of which would be handed to the linker as a real archive.

    This says nothing about whether the archive links, matches the ABI, or matches a checksum.
    """
    problems: list[str] = []
    if not root.exists():
        problems.append(f"{root} does not exist")
        return problems
    if not root.is_dir():
        problems.append(f"{root} is not a directory")
        return problems

    found = [name for name in ORT_LIBRARY_NAMES if (root / name).exists()]
    if not found:
        problems.append(
            f"{root} contains no ONNX Runtime archive (looked for {', '.join(ORT_LIBRARY_NAMES)})"
        )
        return problems

    for name in found:
        path = root / name
        if not path.is_file():
            problems.append(f"{name} is not a regular file")
        elif path.stat().st_size == 0:
            problems.append(f"{name} is empty (0 bytes)")
    return problems


def select_ort_root(explicit: Path | None) -> tuple[Path | None, list[str]]:
    """Resolves which root to use. An explicit flag wins over an inherited variable.

    Returns (root_or_None, problems). A problem means the caller must refuse to build.
    """
    chosen = explicit if explicit is not None else None
    if chosen is None:
        inherited = os.environ.get("ORT_LIB_LOCATION")
        if not inherited:
            return None, []
        chosen = Path(inherited).expanduser()

    resolved = chosen.resolve()
    return resolved, validate_ort_root(resolved)


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Build the unsigned macOS debug .app, optionally against a specific ORT root.",
        epilog=(
            "macOS debug .app only. For other platforms use ordinary cargo or "
            "'pnpm tauri build'; this helper does not cross-compile."
        ),
    )
    parser.add_argument(
        "--ort-lib-location",
        type=Path,
        default=None,
        help="directory containing a non-empty libonnxruntime for this host",
    )
    parser.add_argument("--dry-run", action="store_true", help="print what would run, run nothing")
    args = parser.parse_args()

    root, problems = select_ort_root(args.ort_lib_location)
    if problems:
        for problem in problems:
            print(f"error: {problem}", file=sys.stderr)
        print(
            "error: refusing to build, because the ONNX Runtime location was not usable",
            file=sys.stderr,
        )
        return 2

    env = dict(os.environ)
    env["CARGO_NET_OFFLINE"] = "true"
    if root is None:
        print(
            "note: no --ort-lib-location given and ORT_LIB_LOCATION is unset.\n"
            "      Building with ort's own resolver, which is the ordinary path.\n"
            "      Note that an offline build has been observed to fail even when the archive is\n"
            "      already in ort's cache, so pass --ort-lib-location explicitly if this fails."
        )
        env.pop("ORT_LIB_LOCATION", None)
    else:
        env["ORT_LIB_LOCATION"] = str(root)

    print(f"command: {' '.join(BUILD_COMMAND)}")
    print(f"cwd:     {REPO}")
    print("CARGO_NET_OFFLINE=true")
    print(f"ORT_LIB_LOCATION={env.get('ORT_LIB_LOCATION', '<unset, ort resolves normally>')}")

    if args.dry_run:
        return 0

    return subprocess.call(BUILD_COMMAND, cwd=str(REPO), env=env)


if __name__ == "__main__":
    sys.exit(main())
