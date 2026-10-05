#!/usr/bin/env python3
"""Proves local inference runs with the operating system denying network access.

`CARGO_NET_OFFLINE=true` constrains Cargo only. It says nothing about a running process, and it does
not constrain ONNX Runtime. This launcher closes that specific gap: it compiles the real Rust test,
applies a macOS sandbox profile that denies network, and runs the test binary under it against the
real pinned model cache.

Fail-closed by design. Every one of these is an ERROR with no acceptance:

- the sandbox tool is missing
- the compile step does not yield exactly one executable for the test target
- the test filter matches zero tests, so nothing actually ran
- the loopback control cannot reach its own marker before the run
- the loopback control still reaches the marker *under the profile*, so the profile is not denying
- the model run exceeds the bound
- the selected roots are absent

The control matters most. A closed port is not network denial, and a profile that was never
exercised is not evidence. So a tiny loopback HTTP server is started in this process, proven
reachable without the profile, then proven unreachable with the *same* profile string used for the
real run, and its hit counter is compared before and after.

Nothing here launches a GUI, touches the keychain, or modifies host firewall or network settings.
The server is a thread inside this process and is shut down and joined in a `finally` block. No
detached process, no `nohup`, no broad process kill.

Usage:
    python3 scripts/verification/network_denied_inference.py \
        --model-root <dir-with-verified-models> \
        --fixture-root <dir-with-fixtures> \
        [--timeout 180]

Both roots must be passed explicitly. There is no default and no home-directory fallback.
"""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent.parent
LOG_DIR = REPO / ".local/offline-inference/logs"

TEST_NAME = "real_semantic_retrieval_succeeds_with_network_denied"
TEST_FILE = "network_denied.rs"

# The profile is a literal constant, never built from dynamic input, and is passed to sandbox-exec as
# a single argv element rather than through a shell.
#   allow default : the child needs to read the selected model cache and write nothing outside the
#                   project. Denying the filesystem here would not test anything useful, since this
#                   is a network claim.
#   deny network* : all network operations, including loopback, are refused.
SANDBOX_PROFILE = "(version 1)(allow default)(deny network*)"

MARKER = b"NETWORK_CONTROL_OK"


class MarkerHandler(BaseHTTPRequestHandler):
    """Counts requests so a denied run can be shown never to have reached the server."""

    hits = 0

    def do_GET(self):  # noqa: N802 - required name
        MarkerHandler.hits += 1
        self.send_response(200)
        self.send_header("Content-Length", str(len(MARKER)))
        self.end_headers()
        self.wfile.write(MARKER)

    def log_message(self, *_args):
        pass


def log(message: str, *, stream=sys.stdout) -> None:
    stream.write(message + "\n")
    stream.flush()


def start_marker_server() -> tuple[HTTPServer, str, int]:
    server = HTTPServer(("127.0.0.1", 0), MarkerHandler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server, f"http://127.0.0.1:{server.server_address[1]}/marker", MarkerHandler.hits


def stop_marker_server(server: HTTPServer) -> None:
    server.shutdown()
    server.server_close()


def fetch_marker(url: str, profile: str | None) -> subprocess.CompletedProcess:
    code = (
        "import sys,urllib.request;"
        "sys.stdout.write(urllib.request.urlopen(sys.argv[1], timeout=5).read().decode())"
    )
    argv = [sys.executable, "-c", code, url]
    if profile is not None:
        argv = ["sandbox-exec", "-p", profile, *argv]
    return subprocess.run(argv, capture_output=True, text=True, timeout=30)


def network_control() -> tuple[bool, str]:
    """Proves the profile denies network, using the same profile string as the real run.

    Returns (ok, detail). A failure here means no acceptance is possible.
    """
    server, url, hits_before = start_marker_server()
    try:
        baseline = fetch_marker(url, profile=None)
        if baseline.returncode != 0 or MARKER.decode() not in baseline.stdout:
            return False, f"baseline control could not reach the marker: {baseline.stderr[:200]}"

        denied = fetch_marker(url, profile=SANDBOX_PROFILE)
        after = MarkerHandler.hits
        # Exactly one hit: the baseline. The denied attempt must not have arrived.
        if after != hits_before + 1:
            return False, f"denied control still reached the server: hits went {hits_before} -> {after}"
        if denied.returncode == 0 and MARKER.decode() in denied.stdout:
            return False, "denied control SUCCEEDED, so the profile is not denying network"
        return True, (
            f"baseline reached the marker; denied child exited {denied.returncode} with no "
            f"extra hit (hits {hits_before} -> {after})"
        )
    finally:
        stop_marker_server(server)


def compile_test(env: dict) -> tuple[Path | None, str]:
    """Compiles the test and derives its executable from cargo's JSON, not from a guessed filename."""
    cmd = [
        "cargo",
        "test",
        "--manifest-path",
        str(REPO / "crates/inference/Cargo.toml"),
        "--locked",
        "--offline",
        "--test",
        TEST_FILE.removesuffix(".rs"),
        "--no-run",
        "--message-format=json",
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, env=env, cwd=str(REPO))
    if proc.returncode != 0:
        return None, f"compile failed (exit {proc.returncode}): {proc.stderr[-800:]}"

    executables: list[Path] = []
    for line in proc.stdout.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if message.get("reason") != "compiler-artifact":
            continue
        if message.get("target", {}).get("name") != TEST_FILE.removesuffix(".rs"):
            continue
        if not message.get("executable"):
            continue
        executables.append(Path(message["executable"]))

    if len(executables) != 1:
        return None, f"expected exactly one test executable, found {len(executables)}"
    binary = executables[0]
    if not binary.is_file():
        return None, f"cargo reported an executable that does not exist: {binary}"
    return binary, f"derived executable {binary.name}"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model-root", type=Path, required=True, help="verified pinned model cache")
    parser.add_argument("--fixture-root", type=Path, required=True, help="text fixtures")
    parser.add_argument(
        "--timeout", type=int, default=180, help="bound on the model run in seconds (default 180)"
    )
    args = parser.parse_args()

    import os

    LOG_DIR.mkdir(parents=True, exist_ok=True)
    log_path = LOG_DIR / "network-denied-run.log"
    handle = log_path.open("w")

    def both(message: str) -> None:
        handle.write(message + "\n")
        handle.flush()
        log(message, stream=sys.stdout)

    try:
        for label, root in (("model", args.model_root), ("fixture", args.fixture_root)):
            if not root.is_dir():
                both(f"ERROR selected {label} root {root} does not exist; no acceptance")
                return 2

        if sys.platform != "darwin":
            both(f"ERROR this launcher is macOS only (platform is {sys.platform}); refusing to run")
            return 2
        if shutil.which("sandbox-exec") is None:
            both("ERROR sandbox-exec is unavailable; refusing to claim a denial that was not enforced")
            return 2
        both(f"sandbox-exec present; profile is a literal: {SANDBOX_PROFILE}")

        ok, detail = network_control()
        both(f"network control: {'PASS' if ok else 'FAIL'} - {detail}")
        if not ok:
            both("ERROR the network-denial gate itself is not proven, so nothing downstream counts")
            return 2

        env = dict(os.environ)
        env["HEFTY_OFFLINE_MODEL_ROOT"] = str(args.model_root)
        env["HEFTY_OFFLINE_FIXTURE_ROOT"] = str(args.fixture_root)

        binary, detail = compile_test(env)
        both(f"compile: {detail}")
        if binary is None:
            return 2

        # Confirm the filter matches exactly one test before running it, so a renamed test cannot
        # produce a silent "0 tests ran" that looks like success.
        listing = subprocess.run(
            [str(binary), "--list", "--ignored"], capture_output=True, text=True, timeout=60
        )
        matched = [line for line in listing.stdout.splitlines() if line.endswith(": test") and TEST_NAME in line]
        both(f"filter matched {len(matched)} test(s)")
        if len(matched) != 1:
            both(f"ERROR expected exactly one matching test, found {len(matched)}; nothing ran")
            return 2

        both(f"running the real test under the profile, bound {args.timeout}s")
        try:
            run = subprocess.run(
                ["sandbox-exec", "-p", SANDBOX_PROFILE, str(binary), "--ignored", "--exact",
                 TEST_NAME, "--nocapture", "--test-threads=1"],
                capture_output=True,
                text=True,
                env=env,
                timeout=args.timeout,
            )
        except subprocess.TimeoutExpired:
            both(f"ERROR the model run exceeded {args.timeout}s and was stopped; no output claimed")
            return 2

        both("--- child stdout ---")
        for line in run.stdout.splitlines():
            both(line)
        if run.stderr.strip():
            both("--- child stderr ---")
            for line in run.stderr.splitlines()[-40:]:
                both(line)
        both(f"--- child exit {run.returncode} ---")

        if run.returncode != 0:
            both("ERROR the network-denied inference run did not succeed; no acceptance")
            return 2
        if "NETWORK_DENIED_INFERENCE_COMPLETE" not in run.stdout:
            both("ERROR the run exited 0 without reaching its completion marker; output untrusted")
            return 2
        if "test result: ok." not in run.stdout:
            both("ERROR no passing test result in the child output")
            return 2

        both("ACCEPTED: real local semantic inference completed with the OS denying network")
        return 0
    finally:
        handle.close()


if __name__ == "__main__":
    sys.exit(main())
