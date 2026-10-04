# Watcher privacy, restart, and revocation

Scope: the three acceptance gaps left open after the native watcher slice.

Each gap is stated, then the mechanism that closes it, then the falsifier that proves the test would fail without it.
A test that cannot go red is not evidence.

Every result below was produced by a command that actually ran.
Counts are transcribed from the printed `test result` lines, not estimated.

## Gap 1: a selected ancestor that contains this app's own private directories

### The problem

The watcher and the scanner both treat the selected root as fair game.
When a user selects a directory that happens to contain the app's index, scratch and model directories, two things go wrong.

First, private bytes get extracted and indexed.
The encrypted database lives inside a directory the app writes to constantly.

Second, the watcher's own writes land inside the watched tree.
Every scan writes to the index, which is under the selected root, which produces another notification.

The previous slice guarded this with a directory NAME list: `index`, `scratch`, `models`.
That is wrong in a way that costs real user data.
A user folder that happens to be called `index` is ordinary content, and blanket name-based exclusion silently drops documents the user selected and asked to be searched.

### The mechanism

Private directories are derived from where the store and model cache actually live, not from a name pattern.

`AppState::private_roots()` returns the exact paths: the index directory, the scratch directory inside it, and the model root.
They travel in `ScanContext.private_roots` to both the scanner and the watcher.

Two consumers:

`indexer::collect_files_excluding` prunes those exact paths at the directory level during the walk, so a large private subtree costs one comparison rather than one per entry.
The root itself is never excluded, because refusing to walk a root the user genuinely selected would be worse than walking it.

The watcher callback drops any event whose paths are all inside a private root.
This is a pure comparison on the callback thread: no IO, no database lock.

Matching uses `Path::starts_with` against exact paths, so a user directory named `index` elsewhere is untouched, and a sibling whose name merely shares a prefix is also untouched.

### The falsifier

`AppState::private_roots()` was made to return an empty vector, which disables every exclusion at its single source.
Nothing else was touched.

    private_directory_bytes_are_never_indexed_under_an_ancestor_selection  FAILED  left: 3  right: 0

Three private files entered the corpus: one in the index directory, one in scratch, one in the model directory.

Two earlier attempts at this falsifier stayed green and were discarded rather than reported as evidence.
The first disabled only the watcher's exclusion while the fixture still indexed through the manual command path.
The second disabled the two struct-field exclusions but not the walk argument in `index_folder_sync`.
A falsifier has to remove the whole mechanism.

### What the loop test actually proves

`internal_writes_do_not_produce_a_scan_feedback_loop` asserts the revision stops advancing across a 2.5 second quiet window, and then that private content is absent.

The honest finding: with the exclusion removed, the revision assertion still PASSES.
The internal-write loop is self-limiting.
The scanner skips unchanged files, so the second pass writes nothing new, produces no new events, and the corpus settles.

So the loop was never an unbounded spin.
The real defect was the private-content leak, which is severe, plus wasted extra rescans.
The revision assertion is kept as a regression guard against a future change that reintroduces a genuine spin, but it is not by itself evidence that a loop existed.

I am stating this rather than letting the test name imply something stronger than it demonstrates.

## Gap 2: reopen the encrypted store and resume persisted roots

### The problem

The previous slice started the watcher after registering the folder in the same process.
Across an actual restart, the selection has to come back from the store, and the watcher has to resume from that alone.

### The mechanism

No new code was needed for persistence.
The selection already lives in the encrypted store and `sync_to_selected_roots()` already reads it from the authoritative folder list.
What was missing was proof.

### The proof

One temp directory holds the library, the app data and the database.

Session one selects through the real selection command, indexes, asserts the body is searchable, then drops the state so every file handle is released exactly as an app quit would.

Before session two, the on-disk database and its write-ahead log are read as bytes and searched.
Neither the indexed body text nor the indexed absolute path appears in plaintext, so the fixture is genuinely encrypted and not merely reloaded from a plaintext file.

Session two reopens with the same test key, asserts the persisted folder list is exactly the one selection, and asserts the corpus still answers the original query.
Then the watcher is started exactly as startup does, with no re-selection, and a real edit is written to disk with no manual refresh.
The test polls the published corpus until the new marker is present and asserts the revision advanced.

## Gap 3: the in-flight revocation race

### The problem

Removing a folder did two things: it dropped the OS watch, and `remove_folder` deleted every row for that folder.
A rescan already running for that folder kept writing rows for it.
Those writes landed AFTER the delete, and the worker then published them, so records for a folder the user had just handed back reappeared in the corpus.

Dropping the watch cannot prevent this.
It only suppresses the NEXT notification.

### The mechanism

Three narrow changes, no rewrite.

`ScanContext.cancels` holds one `AtomicBool` per watched root.
It lives on `ScanContext` rather than on the controller because both the controller, which revokes, and the worker thread, which runs the scan, need it, and the worker is a free function carrying only a `ScanContext`.

`unwatch` calls `cancel_root` before touching the watch map, so an in-flight scan is signalled.
`run_scan` already rechecks its cancel flag every 64 files and already skips the deletion reconcile when it is set, so no new cancellation machinery was introduced.

`ScanContext::scan_root_and_publish_cancellable` shares the caller's flag with `run_scan` rather than copying it, and returns without publishing when the flag was set.
A cancelled run never installs a half-finished corpus.

The worker re-checks authorization AFTER the scan as well as before it, and if the root is no longer selected it drops any rows the interrupted scan managed to write before it noticed.
That uses the existing `store.remove_folder`, which is idempotent for an already-removed folder, so no store change was needed.

### The determinism

The race is forced, not raced for.
`ScanContext.scan_progress` publishes the real `Progress` handle before the run starts, so the test waits until that scan has processed at least one file and has not yet finished.
The removal then provably lands mid-scan.
The assertion also checks `processed < total`, so a scan that happened to complete early fails loudly instead of silently passing.

This is production observability rather than a test backdoor.
It surfaces through the same `IndexingState` the indexing status command already reports.

### The falsifier

`ctx.cancel_root(folder_id)` was removed from `unwatch`.
Nothing else changed.

    removing_a_folder_during_an_in_flight_scan_never_resurrects_records  FAILED
    records for a removed folder reappeared after remove_folder returned  left: 50  right: 0

Fifty records came back.

### Flake check

The race test ran three consecutive times green, and the restart test twice green.

## A structural change worth reviewing

Adding the exclusion as a parameter pushed `run_scan` to eight arguments, which clippy correctly rejected.
Rather than suppress the lint, the run controls are grouped into `indexer::ScanControl { progress, cancel, exclude }`, taking `run_scan` and `spawn_scan` to six arguments each.

This also avoided a second problem: the exclusion was first added as a field on `IndexOptions`, which broke a struct literal in `tests/backend_e2e.rs`, a file outside my ownership for this slice.
Grouping it into a parameter left that file untouched.
The controller owns git and that file, so it has no reason to review this change, but it should know `IndexOptions` gained no field.

## Test counts actually run

| Suite | Result |
| --- | --- |
| `backend_watcher` | 17 passed, 0 failed |
| `backend_lib` | 165 passed, 0 failed |
| `backend_e2e` | 25 passed, 0 failed |
| `namespace` | 6 passed, 0 failed |
| `backend_media_actions` | 8 passed, 0 failed |
| `cargo fmt --check` | exit 0 |
| `cargo clippy --all-targets --locked -D warnings` | exit 0 |

Not run: `backend_media_protocol`, `backend_media_e2e`, the spike and dispatch suites.
The coordinator's last results for those stand and no new claim is made.
No models, no ASR, no GUI, no downloads, no keychain, no process kills.

## Not proven

The feedback-loop claim is narrower than the test name suggests, as described above.

Cross-restart resume is proven by reopening the store in one process, not by launching and quitting a real application.

No Windows binary was built or run.
The private-directory exclusion is now exact-path based, which should behave the same there, but that is reasoning and not a test result.

No throughput or latency measurement was taken.
This work is correctness only, and a coarse root rescan still re-extracts every file in the root on each event.

A subtree that becomes temporarily unreadable during a rescan could still be reconciled as deletions.
That scenario was not constructed in this slice and remains open.

## Self-corrections

The first two private-directory falsifiers stayed green and were discarded. Details are in Gap 1.

My first race-test precondition asserted exactly one hit, but 400 fixture files shared the marker and search caps its result count, so the assertion saw 50 and failed before the race was ever exercised.
A falsifier run against that broken test was a false red and I discarded it rather than reporting it.

A first attempt at sharing the caller's cancel flag spawned a polling thread and then joined it, which would have deadlocked.
Replaced by passing the caller's `Arc` straight through.

A regex I used to patch call sites mangled argument order in four test call sites, including writing `with_vectors: progress.clone()`.
Rewritten by hand and re-verified.

clippy caught an unused test struct field and the argument-count problem.

## Verification hygiene

Both falsifiers were re-run against the final refactored code, not only against the earlier shape.
The working tree was hashed before each falsifier and read back afterwards.
All four source checksums are byte-identical to the pre-falsifier values, and a grep for falsifier markers in the sources comes back clean.