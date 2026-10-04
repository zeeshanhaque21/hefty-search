# In-progress revision CI boundary

Date: 2026-10-04.

Frontend workflow run https://github.com/zeeshanhaque21/hefty-search/actions/runs/37214788315 failed for exact WIP commit 0376dc9df65194c94e0d4288b6cf09be42025e0b.
The failing component assertion could not find republished.jpg.
That snapshot includes the new failing corpus-publication refresh regression before the assigned implementation is complete.
The UI owner is retaining the assertion and implementing same-status revision refresh, not deleting the test or suppressing the failure.

The coordinator's preceding 209-unit/twelve-browser-test pass was executed before that new revision test and does not validate this exact WIP snapshot.
The earlier frontend workflow runs for c2634cb and 2b29969 also failed; neither is reported as a current exact-commit pass.
A later repaired snapshot must receive its own local gate and exact-commit remote result.

The coordinator's current console preflight still reports CGSSessionScreenIsLocked Yes and IOConsoleLocked Yes.
No desktop unlock, native rendering, OS keychain round trip, or external review capacity was inferred from passing helper/browser tests.
The no-mistakes status command still reports the repo is not initialized; no pipeline pass or parked-run recovery is claimed.
