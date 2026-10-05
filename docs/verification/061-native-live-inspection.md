# Native live inspection, pre-watcher artifact

## Scope and artifact boundary

This lane ran the existing native macOS debug bundle in a fully isolated environment and attempted one representative real user selected synthetic-library search flow.
The artifact under test is `.local/backend/target/debug/bundle/macos/Hefty Search.app`.
Its inner executable `Contents/MacOS/hefty-search` has mtime `2026-10-04T10:08:19`.
Bundle metadata read from `Contents/Info.plist`: `CFBundleExecutable` = `hefty-search`, `CFBundleIdentifier` = `com.zeeshanhaque.heftysearch`, `CFBundleShortVersionString` = `0.1.0`, `CFBundleVersion` = `0.1.0`.

That artifact is a historical baseline built before the new watcher work.
It does not contain the current source.
HEAD at inspection time was `812bb8c839eaaf2e05d72b17ca554361d3df460f` on branch `feat/desktop-search`, with five modified `src-tauri` files and more modified during this lane.
Source files changed after the artifact was built:

- `src-tauri/src/indexer.rs` at `2026-10-04T10:58:41`
- `src-tauri/src/lib.rs` at `2026-10-04T10:28:32`
- `src-tauri/tests/backend_watcher.rs` at `2026-10-04T11:06:22`
- `src-tauri/src/state.rs` at `2026-10-04T11:08:00`
- `src-tauri/src/commands.rs` at `2026-10-04T11:08:00`
- `src-tauri/src/watcher.rs` at `2026-10-04T11:08:26`

Nothing in this document is an acceptance result for current source.
Every observation below describes only what the `10:08:19` binary did.

## Environment isolation

Launch used `.local/native-live/launch_app.py`, which uses `subprocess.Popen(..., start_new_session=True)` so a harness shell timeout cannot SIGTERM the process group.
The launcher writes one log and one metadata file per launch id and prints the PID.
It never builds and never writes outside `.local/native-live/`.

Isolation environment, confirmed present in the live process environment via `ps eww -p 34883`:

- `HEFTY_INDEX_DIR` = `<root>/.local/native-live/index`
- `HEFTY_MODEL_ROOT` = `<root>/.local/native-live/missing-models`
- `TMPDIR`, `TMP`, `TEMP` = `<root>/.local/native-live/tmp`

The model root was empty by design, so the run was configured for missing models rather than semantic readiness.
No GUI search or semantic_ready state read occurred, so lexical-only UI behavior was not exercised.
`.local/native-live/missing-models/` contained 0 entries after the run.

Synthetic fixtures only, created for this lane under `.local/native-live/fixtures/library/`.
No personal file and no installed reference state was read or indexed.
Fixture checksums recorded before launch and re-verified after shutdown:

- `field-notes.txt` `8f966bb1a86a5e439d3c380f1bb467fee95400f1dd28291ce7a4f33437b61a03`, containing the unique phrase `zephyrmark tidal ledger`
- `second-note.txt` `bd97d49bbb46864fcb05b9fc0c8c76e2a7906562989dc7227ad3e173d4aa9f04`, a near-duplicate distractor sharing the words `kettle`, `bent hinge` and `maintenance`

Both files were byte-identical after the run.
They were never indexed, because no folder could be selected, as recorded in the blocker below.

Isolation was additionally confirmed against the real user profile.
These paths were absent after the run, supporting that no state was created there.
Post-run absence alone does not establish an exhaustive file-read audit:

- `~/Library/Application Support/com.zeeshanhaque.heftysearch`
- `~/Library/Application Support/Hefty Search`
- `~/Library/Application Support/com.heftysearch.app`

## Installed reference app left untouched

Two processes named `Hefty Search` were running.
Ours was PID `34883`, bundle `com.zeeshanhaque.heftysearch`, launched from the leased worktree artifact path.
The other was PID `8926`, bundle `com.heftysearch.app`, at `/Users/zeeshanhaque/Applications/Hefty Search.app`, LaunchServices version `3`. That is the installed reference application.

All observation commands targeted only `com.zeeshanhaque.heftysearch`.
The reference app was never sent a click, key, hotkey, or menu action.
Its PID was re-verified alive after our shutdown, with 12 hours 41 minutes of uptime.
Shutdown identity was checked before signalling: PID `34883` command line was compared byte-for-byte against the artifact path and matched before `kill -TERM`.

## Console lock precondition

The earlier GUI block was a console lock, so the lock flags were rechecked before any UI claim.
`ioreg -n Root -d1` reported `IOConsoleLocked = No` and no `CGSSessionScreenIsLocked` token.
No lock token was `Yes`.

Orca computer preconditions were also confirmed:

- `orca computer permissions --json` reported `accessibility: granted` and `screenshots: granted`
- `orca computer capabilities --json` reported provider `orca-computer-use-macos`, `platform: darwin`, with `observation.screenshot: true`, `observation.elementFrames: true`, and actions `click`, `typeText`, `pasteText`, `setValue`, `pressKey`, `performAction`, `hotkey`, `scroll`, `drag` all true
- The same capabilities report `windows.focus: false`, `windows.moveResize: false`, `surfaces.dialogs: false`, `surfaces.menubar: false`

`ORCA_CLI_COMMAND` and `ORCA_DEV_REPO_ROOT` were both absent, so the resolved CLI was `orca` at `/opt/homebrew/bin/orca`, matching the session instruction.

## What the native artifact did prove, with coordinator evidence corrections

The app launched and stayed healthy for the whole inspection window.
PID `34883` had its own process group, PGID `34883`, and PPID `1`, so it was reparented to launchd and independent of the launching shell.
It ran about 3 minutes 38 seconds at a steady RSS near 110 MB with no crash and an empty stderr log of 0 bytes.

The native backend started through its configured OS-keychain-backed path without a prompt.
Store creation alone does not establish an across-restart keychain or encrypted-record round trip; that gate remains open.
`lsappinfo` showed the app registered as a LaunchServices foreground application with checkin time `2026-10-04T11:13:03`.
The backend created its store inside the isolated index directory at that same timestamp: `index.sqlite` at 4096 bytes, `index.sqlite-shm` at 32768 bytes, `index.sqlite-wal` at 119512 bytes, plus `scratch/media/`.
No keychain prompt agent was spawned for this access and no permission was clicked.
The app created only its own application-scoped store. No unrelated key was read, exported or deleted.

The real native backend created its full schema in the isolated store.
Tables present were `folders`, `records`, `vectors`, `media_occurrences`, `quarantine`, `jobs`, `meta`.
Every table held 0 rows, which is the correct empty state for an app that has never had a folder selected.
The WAL stopped growing after schema creation, so the backend reached a settled idle state rather than spinning.

Native WebKit helper processes were present.
`lsappinfo` showed WebKit helper processes under this app's coalition, including `Hefty Search Networking` with bundle `com.apple.WebKit.Networking`, `Hefty Search Graphics and Media`, and `ThemeWidgetControlViewService (Hefty Search)`.
The app was reported as the frontmost application.
Those process observations do not prove that the frontend bundle loaded successfully or rendered usable pixels.
No native rendering claim is accepted without an inspected window capture.

The store is plaintext SQLite at the file level, with application-level field sealing.
The file begins with the `SQLite format 3` magic, and `store.rs` documents the intended design as sealed ciphertext for paths, extracted text and vectors rather than whole-file encryption. This is consistent with the documented design and is not a finding.

## Observed GUI blocker: no accessible window after this launch

The app launched, initialised its keychain-backed store, started its webview, and became the frontmost application, yet it exposed zero windows.
`orca computer list-windows --app com.zeeshanhaque.heftysearch --json` returned `windows: []`.
`orca computer get-app-state --app com.zeeshanhaque.heftysearch --no-screenshot --json` returned `window_not_found` with the message that the app has no accessibility window.
One bounded retry with `--restore-window` returned the same `window_not_found`, which is the documented single retry before stopping.

The configuration deliberately requests hidden startup; this explains the observed hidden panel but does not by itself establish an unintended product defect.
Reliable app-owned explicit launch/reopen and shortcut-conflict fallback behavior is tracked separately in issue #12.
`src-tauri/tauri.conf.json` sets the single `main` window to `"visible": false`.
`src-tauri/src/window.rs` provides `show_and_focus`, which calls `show`, `unminimize` and `set_focus`.
There is no startup call site for it. The only `show_and_focus` call sites are inside `toggle`, inside the tray menu handlers for `settings` and `index_now`, and inside `handle_window_event` for the Command+, path.
`src-tauri/src/lib.rs` calls `window::install(app.handle())` during setup, and `install` builds the menu, creates the tray icon and registers the global shortcut, but never shows the window.
`src-tauri/src/main.rs` only calls `hefty_search::run()`.

So on this artifact the only two ways to make the window appear are a left click on the tray icon, handled by `toggle(tray.app_handle())`, and the Option+Space global shortcut, registered by `install_shortcut`.

Neither is reachable from this lane within the granted capabilities and the isolation rules.

The tray icon path is untargetable, because capabilities report `surfaces.menubar: false`, and locating it would require either a menu bar surface read or a blind coordinate click. A blind click is not acceptable here because the installed reference app is also running and is a tray application of the same product family, so the menu bar may contain two similar icons. Identifying them would also require a menu bar screenshot, which would collect unrelated user menu bar content.

The Option+Space path was deliberately not attempted.
Another running application might own the shortcut, but ownership and registration failure were not measured in this run.
The possibility of targeting the installed reference app was sufficient to avoid an unverified global hotkey action.
The registration failure's hidden-message branch is source-inspected, not observed runtime evidence of a collision.

A secondary consequence is visible in the same code. When shortcut registration fails, `install_shortcut` emits the message that the Option+Space shortcut is already claimed by another application. Because the window is hidden at that moment, that message is delivered to a window the user cannot see. The user therefore gets no visible explanation and no visible window. This compounds the primary defect into a silent dead end.

No permission reset, permission click or speculative code change was attempted, in line with the lane rules.

## What remains unverified

Everything below is unverified by this sample and is not claimed in either direction.

- No native window screenshot was captured because no accessible visible window was observed.
  .local/native-live/shots/ is empty, and native rendering, layout, panel chrome and 720 by 460 appearance remain unverified.
- No folder selection through the native picker was performed. The `tauri-plugin-dialog` based "Add folders" flow, and the `add_folders` command reached through the real UI, are unverified in the GUI.
- No real native indexing of a selected folder ran. The two synthetic fixtures were never indexed, so their checksums being unchanged proves only that nothing wrote to them, not that an indexing round trip preserved originals.
- No search query was issued through the UI. Lexical retrieval over extracted document text, the unique phrase match, the distractor ranking, and the lexical-only `semantic_ready` false warning are all unverified in the GUI.
- The watcher, the Backpack persistence work, and the encrypted native store selection persistence are unverified here. None of that code is in this artifact.
- Native ASR, media preview, image search, and offline inference are unverified in the GUI.
- Windows portability remains unverified, consistent with the standing deferral.
- No reference parity claim is made anywhere in this document. The installed reference app was never inspected or driven.

## Re-run recipe

Relaunch the artifact in isolation and confirm PID liveness with:

```sh
python3 .local/native-live/launch_app.py live-002
```

Observe the blocker with:

```sh
orca computer list-windows --app com.zeeshanhaque.heftysearch --json
orca computer get-app-state --app com.zeeshanhaque.heftysearch --no-screenshot --json
```

The next slice will test an explicit app-owned launch/reopen path and visible registration-failure fallback, without assuming that Option+Space was actually contended.
A human can also drive the flow manually by clicking the tray icon of the `com.zeeshanhaque.heftysearch` instance only, and a screenshot can then be captured into `.local/native-live/shots/`.
Neither route is claimed as verified here.
