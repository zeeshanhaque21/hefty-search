# Native launch and fallback slice

Tracking: issue #12, follow-up to merged baseline PR #9.
The latest user instruction selects Space Bunny builders and fresh-context Space Bunny critics.

## Observed boundary

An unlocked-desktop run of the existing baseline artifact started its isolated backend but exposed no accessibility window.
The current configuration deliberately starts the panel hidden, so this alone is not proof of an unintended visibility defect.
Global shortcut ownership was not measured and no potentially reference-targeting hotkey was sent.
Source inspection shows shortcut registration failure only emits a message to the hidden panel.

## Scope and acceptance

Provide a reliable app-owned explicit launch/reopen route and visible fallback when the global shortcut cannot be registered.
Preserve Escape hide, tray toggle, settings behavior, and the intended background-panel lifecycle.
Do not fake keyboard registration or claim ownership without successful runtime registration.
First reproduce the production startup/failure branch with a failing regression, then repair the narrow responsible layer.
Run nearest tests and build an isolated current-source native artifact.
Inspect one actual native window and complete one real selected synthetic-library index/search flow before any expanded run.
No screenshot or helper-process inference substitutes for visibly inspected native rendering.

## Isolation

All scratch, fixtures, logs, screenshots, index data and build output belong under this worktree's .local/native-launch/.
Use only the implementation bundle identifier com.zeeshanhaque.heftysearch.
Never operate the installed reference app, reset permissions, export unrelated keys, or inspect unselected personal files.
Windows runtime and exact reference parity remain unverified by this slice.
