# Local-first desktop search implementation

Draft implementation of the approved personal-use cross-platform app.
Plans and RFCs live under docs/ and remain versioned with the code.

## Tracking

- Epic: #5
- Real portable inference: #2
- Encrypted index and native integrations: #3
- Search interface: #4
- Audio/video: #6
- Real macOS verification and independent review: #7
- Reference/remaining full parity: #8

## Model routing

Builders use opencode/space-bunny-free.
Independent reviewers use opencode/muse-spark-1.3-contributor-free.
Neither route is replaced with a paid gateway model.

## Evidence

Frontend typecheck, lint, 93 unit/component tests, and web build passed in the coordinator-run [development gate](https://github.com/zeeshanhaque21/hefty-search/blob/71cc194/docs/verification/002-frontend-gate.md).
Native application build and semantic end-to-end gates remain open.
Fresh [independent Muse UI review](https://github.com/zeeshanhaque21/hefty-search/blob/71cc194/docs/reviews/001-ui-review.md) is FAIL with nine defects assigned back to Space Bunny.
The passing frontend tests do not establish real indexing, native IPC, or semantic retrieval.
The first remote frontend CI run [failed on WIP regression-test type errors](https://github.com/zeeshanhaque21/hefty-search/actions/runs/37191268179); the active repair round must pass fresh CI and review.
The [progress page](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/progress.html) and [implementation status](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/STATUS.md) track open gates.

## Explicit limits

Windows runtime validation is deferred by the user, not passed.
Exact reference appearance is unverified while installed Hefty activation is blocked.
No proprietary app/model assets or licence bypass are included.
This PR does not close the epic until all required gates pass.
