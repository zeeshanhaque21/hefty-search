"""Run real development checks and persist their exact outcomes, not inferred passes."""

from __future__ import annotations

import argparse
import datetime
import json
import os
from pathlib import Path
import subprocess
import time


def gate_environment(root: Path) -> dict[str, str]:
    scratch = root / ".local" / "integration"
    temporary = scratch / "tmp"
    temporary.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ)
    env["CARGO_TARGET_DIR"] = str(scratch / "target")
    env["CARGO_BUILD_JOBS"] = "2"
    env["HEFTY_INDEX_DIR"] = str(scratch / "native-test-index")
    env["HEFTY_MODEL_ROOT"] = str(scratch / "models")
    env["PLAYWRIGHT_BROWSERS_PATH"] = str(root / ".local" / "playwright")
    for name in ["TMPDIR", "TMP", "TEMP"]:
        env[name] = str(temporary)
    return env


def verification_phases(include_real_models: bool = False) -> dict[str, list[list[str]]]:
    phases = {
        "frontend": [["pnpm", name] for name in ["typecheck", "lint", "test", "build"]],
        "inference": [
            ["cargo", "fmt", "--manifest-path", "crates/inference/Cargo.toml", "--check"],
            ["cargo", "test", "--manifest-path", "crates/inference/Cargo.toml", "--locked", "--lib", "--test", "unit", "--test", "preprocess", "--test", "url_policy"],
            ["cargo", "clippy", "--manifest-path", "crates/inference/Cargo.toml", "--all-targets", "--locked", "--", "-D", "warnings"],
        ],
        "backend": [
            ["cargo", "fmt", "--manifest-path", "src-tauri/Cargo.toml", "--check"],
            ["cargo", "test", "--manifest-path", "src-tauri/Cargo.toml", "--locked", "--lib", "--test", "backend_e2e", "--test", "namespace", "--test", "backend_media_actions", "--test", "backend_media_protocol", "--test", "protocol_spike", "--test", "protocol_dispatch", "--", "--test-threads=1"],
            ["cargo", "test", "--manifest-path", "src-tauri/Cargo.toml", "--locked", "--test", "backend_media_e2e", "occurrences_are_encrypted_survive_reopen_and_cascade", "--", "--exact", "--test-threads=1"],
            ["cargo", "test", "--manifest-path", "src-tauri/Cargo.toml", "--locked", "--test", "backend_media_e2e", "reindex_replaces_occurrences_instead_of_duplicating_them", "--", "--exact", "--test-threads=1"],
            ["cargo", "clippy", "--manifest-path", "src-tauri/Cargo.toml", "--all-targets", "--locked", "--", "-D", "warnings"],
            ["cargo", "fmt", "--manifest-path", "scripts/verification/ipc-probe/Cargo.toml", "--check"],
            ["cargo", "test", "--manifest-path", "scripts/verification/ipc-probe/Cargo.toml", "--locked", "--test", "transport", "--test", "media_transport", "--test", "corpus_transport", "--", "--test-threads=1"],
            ["cargo", "clippy", "--manifest-path", "scripts/verification/ipc-probe/Cargo.toml", "--all-targets", "--locked", "--", "-D", "warnings"],
        ],
        "native": [["pnpm", "tauri", "build", "--bundles", "app"]],
    }
    if include_real_models:
        phases["inference"].append(["cargo", "test", "--manifest-path", "crates/inference/Cargo.toml", "--locked", "--test", "real_models", "--", "--test-threads=1", "--nocapture"])
        phases["backend"].append(["cargo", "test", "--manifest-path", "src-tauri/Cargo.toml", "--locked", "--test", "backend_semantic_e2e", "--", "--test-threads=1", "--nocapture"])
        phases["backend"].append(["cargo", "test", "--manifest-path", "src-tauri/Cargo.toml", "--locked", "--test", "backend_media_e2e", "real_", "--", "--test-threads=1", "--nocapture"])
    return phases


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--phase", choices=["frontend", "inference", "backend", "native", "all"], default="all")
    parser.add_argument("--timeout", type=int, default=1200)
    parser.add_argument("--include-real-models", action="store_true", help="Explicitly rerun expensive real-model suites after a representative smoke passes.")
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    logs = root / ".local" / "verification" / stamp
    reports = root / "docs" / "verification"
    logs.mkdir(parents=True, exist_ok=False)
    reports.mkdir(parents=True, exist_ok=True)
    phases = verification_phases(args.include_real_models)
    selected = list(phases) if args.phase == "all" else [args.phase]
    env = gate_environment(root)
    outcomes = []
    for phase in selected:
        for command in phases[phase]:
            command = ["rtk", "proxy", *command]
            start = time.monotonic()
            log = logs / f"{len(outcomes):02d}-{phase}.log"
            error = None
            with log.open("wb") as handle:
                try:
                    result = subprocess.run(command, cwd=root, env=env, stdout=handle, stderr=subprocess.STDOUT, timeout=args.timeout)
                    code = result.returncode
                except subprocess.TimeoutExpired:
                    code, error = 124, "Check timed out; no pass claimed."
                except OSError as exc:
                    code, error = 127, str(exc)
            outcome = {
                "phase": phase,
                "command": command,
                "exitCode": code,
                "elapsedSeconds": round(time.monotonic() - start, 2),
                "log": str(log.relative_to(root)),
                "error": error,
            }
            outcomes.append(outcome)
            print(json.dumps(outcome), flush=True)
    report = {
        "startedAtUtc": stamp,
        "scope": "Development checks only; not semantic, OCR, native UI, visual parity, or Windows E2E proof.",
        "realModelSuitesRequested": args.include_real_models,
        "passed": all(item["exitCode"] == 0 for item in outcomes),
        "checks": outcomes,
    }
    report_path = reports / f"gate-{stamp}.json"
    report_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({"report": str(report_path.relative_to(root)), "passed": report["passed"]}))
    raise SystemExit(0 if report["passed"] else 1)


if __name__ == "__main__":
    main()
