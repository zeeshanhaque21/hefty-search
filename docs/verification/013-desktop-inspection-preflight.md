# Native desktop inspection preflight

Date: 2026-10-04.

The coordinator loaded the version-matched Orca computer-use guide and successfully queried its macOS capabilities.
The provider reports screenshot, accessibility observation, click, typing, and keyboard-action support.
An ioreg console-state check reported IOConsoleLocked = Yes and CGSSessionScreenIsLocked = Yes.
The locked console blocks trustworthy native-window accessibility and screenshot verification.
No application hang, permission defect, or native UI pass is inferred from that environment state.

The user must unlock the desktop before a native-window inspection can be accepted.
Independent compilation, transport tests, model checks, and synthetic fixture verification can continue meanwhile.
The legitimately installed reference application's separate activation failure remains unresolved; unlocking the desktop does not establish reference access.

The draft PR body was reread after WIP push 892ba82 and retains the current backend/inference/UI evidence links and explicit reference/Windows boundaries.
No PR image rendering was verified during this preflight.
no-mistakes still reports that the repository is not initialized, rather than a parked or passing pipeline.
