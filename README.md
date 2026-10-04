# Hefty Search

An independently implemented local-first cross-platform desktop search app.

Implementation is in progress.
macOS is the current validation target; Windows runtime validation is deferred.

- [Build plan](docs/PLAN.md)
- [Architecture RFC](docs/RFC-001-local-search.md)
- [Implementation contracts](docs/CONTRACTS.md)
- [Current execution status](docs/STATUS.md)
- [Progress page](docs/progress.html)
- [Acceptance gates](docs/ACCEPTANCE.md)

No commercial licence server is required.
Exact visual parity with the reference application remains unverified while its activation is blocked.

## Development checks

Use Node.js 22.12 or newer, pnpm 10.34.4, a Rust toolchain, and the macOS command-line developer tools for the Vision helper.

```sh
pnpm install --frozen-lockfile
python3 scripts/verification/run_gate.py --phase frontend
python3 scripts/verification/run_gate.py --phase backend
python3 scripts/verification/run_gate.py --phase inference
```

The runner writes command logs under .local/verification/ and generated reports under docs/verification/.
It isolates index, model, temporary-file, and Cargo build paths inside the project.
Ordinary development gates do not repeat the expensive real-model suites.
Only use --include-real-models after a representative real fixture smoke has passed and the pinned model cache is available.
That explicit option does not prove a launched native window, OS-keychain behavior, Windows runtime support, or reference parity.

## Native transport regression

The [tracked production-wrapper probe](scripts/verification/ipc-probe/README.md) captures real frontend invoke payloads and checks actual Tauri command deserialization.
It uses MockRuntime and synthetic test keys, without touching personal indexes or the login keychain.
This is transport validation, not a rendered desktop application.

## Safe native validation

Use project-local HEFTY_INDEX_DIR and HEFTY_MODEL_ROOT values during native validation.
Select only generated fixtures or files explicitly chosen by the user; there is no authorization to crawl a personal library automatically.
Use the independent com.zeeshanhaque.heftysearch bundle, data, and keychain namespace; namespace correction is a tracked gate before coordinator native launch.
The macOS console must be unlocked for accessibility and screenshot inspection.

Public-model inference and generated-fixture indexing have real test evidence, but the app remains unfinished.
Media extraction, visual repair, native feature integration, packaging, and independent acceptance are tracked separately.
Review capacity failures do not turn builder tests into independent acceptance.
