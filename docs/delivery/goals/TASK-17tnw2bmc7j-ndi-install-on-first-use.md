# Goal Contract — TASK-17tnw2bmc7j

## Identity

- Goal ID: TASK-17tnw2bmc7j
- Parent goal ID: NONE
- Title: Installers ship no NDI; the app loads only NDI's signed, official runtime and offers a user-started install
- Role: backend-engineer
- Status: GATE_REVIEW
- Execution engine: goal
- ClickUp task: https://app.clickup.com/t/17tnw2bmc7j
- Created: 2026-11-30T07:00:00Z
- Updated: 2026-11-30T09:30:00Z
- Maximum iterations: 8
- Independent verification required: yes

## Objective

The Windows, macOS and Linux installers contain no NDI runtime. The output host loads NDI
only from the location NDI's official runtime installer uses, and only after the file's code
signature is verified as NDI's. When the runtime is absent the Screens page says so and offers
an **Install NDI Runtime** button that downloads, verifies and visibly launches NDI's official
installer, then enables NDI without a restart.

## Baseline

Verified on origin/main 7a62505e: `tauri.conf.json` bundles `Processing.NDI.Lib.x64.dll`;
`tauri.macos.conf.json` bundles the vendored `libndi.dylib` (signed by Pewbeam Inc, not NDI);
`windows-installer.yml` fetches the redistributable and can silently run it on the build
machine; `video_sink.rs` pins the copy beside the executable and otherwise falls back to
grafton-ndi's default search in every build profile.

## Inputs and evidence sources

- Owner decision 2026-11-30 ("option 3"), relayed by the starting session.
- Security review of PR #463 (17tnw2bm4c4), three open items.
- grafton-ndi 3.0.0 source (`src/runtime.rs`, `src/sys/loader.rs`).
- NDI's public documentation for the runtime redistributables (cited in the PR).

## Scope

### In scope

- Installer configs, the Windows/macOS/Linux packaging workflows and their bundle checks.
- A new `selahcue-ndi-runtime` crate: official-path resolution, signature verification,
  bounded installer download, visible installer launch.
- `selahcue-desktop` runtime loading; operator commands and the Screens page NDI OUTPUT UI.
- `vendor/ndi` READMEs and Makefile comments.

### Non-goals

- NDI receive/discovery, other output types, auto-install during setup.

### Constraints

- Hosted CI is billing-blocked; local gates are the evidence.
- No silent install; no search-path fallback in release builds.
- Memory stays bounded (download size cap with a test that bites).

### Assumptions and unknowns

- UNKNOWN until verified: NDI's macOS Team ID; macOS installer format. Owner: this goal.

## Dependencies and approvals

- Downloading any NDI installer to confirm facts needs the user's approval.

## Completion predicate

All mandatory rows must be `PASS` for `VERIFIED_COMPLETE`.

| ID | Mandatory | Criterion | Verifier | Expected result | Evidence | Status |
|---|---|---|---|---|---|---|
| C-001 | yes | Installer configs list no NDI file | `scripts/check_windows_bundle.py --self-test`, `python3 scripts/test_macos_installer.py` | all tests pass | PR #475 + report https://claude.ai/artifact/NxGWfDvTAeUhVsAHxqxecp | PASS |
| C-002 | yes | Release loading uses only the verified official path | `cargo test -p selahcue-ndi-runtime` and `--release` | pass | PR #475 + report https://claude.ai/artifact/NxGWfDvTAeUhVsAHxqxecp; live release load of /usr/local/lib/libndi.dylib passed | PASS |
| C-003 | yes | Download is size-capped with a biting test | mutation of the cap makes the test fail | RED then GREEN | PR #475 + report https://claude.ai/artifact/NxGWfDvTAeUhVsAHxqxecp (Quinn mutation run) | PASS |
| C-004 | yes | Screens page shows not-installed state, button, link | `python3 scripts/operator_headless.py` | pass | 3284/3284, PR #475 + report https://claude.ai/artifact/NxGWfDvTAeUhVsAHxqxecp | PASS |
| C-005 | yes | Local gates pass | make check/clippy/test, operator clippy/test, ndi clippy, actionlint, validators, self-tests, launch reachability | all green | PR #475 + report https://claude.ai/artifact/NxGWfDvTAeUhVsAHxqxecp (pwsh/killpg-limited tests noted) | PASS |
| C-006 | yes | Independent review | Cody, Shadow, Quinn, Uma | no open blocking findings | PR #475 + report https://claude.ai/artifact/NxGWfDvTAeUhVsAHxqxecp | PASS |

Allowed criterion statuses: `PENDING`, `PASS`, `FAIL`, `BLOCKED`, `NOT_APPLICABLE`.

## Verification plan

- Focused verification: crate unit tests, bundle-check self-tests, headless operator gate.
- Broader regression verification: the local gates listed in C-005.
- Independent verifier: Cody, Shadow, Quinn, Uma, each in a worktree pinned to the head SHA.
- Required environment: macOS host with the pinned toolchain and the Windows MSVC target for `cargo check`.

## Iteration ledger

### Iteration 1

- Target criterion: C-001..C-005
- Hypothesis: one shared crate serves both the host (load) and the operator (status, install).
- Change or investigation: 66b4d50e (implementation), c6b24d4b (merge of origin/main 59304570).
- Verifier executed: local gates listed in C-005; headless gate; live release load.
- Result: PASS.
- New evidence: PR #475 description.
- Decision: iterate (independent review).

### Iteration 2

- Target criterion: C-006
- Hypothesis: independent review finds gaps the author's tests cannot.
- Change or investigation: Cody, Shadow, Quinn, Uma on c6b24d4b; fixes in 0ebc63e3, bcf946ce, 77d44809; each reviewer re-checked.
- Verifier executed: reviewer re-checks; mutation runs (9 mutations RED); gates re-run.
- Result: PASS, no open blocking findings. Open: Windows DLL signer confirmation, minimum version decision.
- New evidence: https://claude.ai/artifact/NxGWfDvTAeUhVsAHxqxecp
- Decision: gate-review

## Risks and rollback

- Risks: NDI changes its signer or install path; an existing user who relied on the bundled
  runtime must install NDI's runtime once.
- Rollback or recovery: revert the PR; the previous bundling returns.

## Pause and escalation conditions

- NDI's macOS Team ID cannot be confirmed from a public source: ask the user for the
  official NDI SDK for Apple.

## Final evaluation

- Validator command: `python3 ~/.claude/skills/goal/scripts/validate_goal_contract.py docs/delivery/goals/TASK-17tnw2bmc7j-ndi-install-on-first-use.md --completion`
- Validator result: see PR #475
- Independent verification result: Cody approve; Shadow pass with accepted risk; Quinn pass after fixes; Uma approve with changes (done)
- Terminal state: GATE_REVIEW (owner: Windows signer confirmation run, minimum-version decision, ready/merge instruction)
- Remaining failed or blocked criteria: none
- ClickUp final evidence comment: https://app.clickup.com/t/17tnw2bmc7j
