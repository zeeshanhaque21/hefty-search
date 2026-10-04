"""Verify that application operations have not modified fixture originals."""

import argparse
import hashlib
import json
from pathlib import Path


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("manifest", type=Path)
    args = parser.parse_args()
    manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    root = Path(manifest["library"])
    failures = []
    for name, expected in manifest["sha256"].items():
        path = root / name
        if not path.is_file() or path.is_symlink():
            failures.append(f"Missing or replaced original: {name}")
        elif hashlib.sha256(path.read_bytes()).hexdigest() != expected:
            failures.append(f"Changed original: {name}")
    if failures:
        raise SystemExit("\n".join(failures))
    print(f"PASS: {len(manifest['sha256'])} original fixture checksums unchanged.")


if __name__ == "__main__":
    main()
