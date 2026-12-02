# Public beta W8 acceptance evidence: index

ClickUp [17tnw2bmxd8](https://app.clickup.com/t/17tnw2bmxd8) (Public Beta W8). Go/no-go: **12 Dec 2026**;
launch 15 Dec 2026 (DEC-020). Owner-run acceptance for the public beta installers, the reliability
soak and METRIC-006. Each document records its own results; this page only links them.

| Evidence | Document | Who runs it | State |
|---|---|---|---|
| Windows 11 installed-app acceptance | [beta-installed-app-checklist-windows.md](beta-installed-app-checklist-windows.md) | Owner, by hand, clean machine | Checklist ready; not yet run |
| macOS installed-app acceptance (Apple Silicon, Intel, Rosetta) | [beta-installed-app-checklist-macos.md](beta-installed-app-checklist-macos.md) | Owner, by hand, clean Mac | Checklist ready; not yet run |
| Ubuntu 24.04 installed-app run | Ubuntu evidence document (filename to be linked when it lands) | Separate W8 branch | In progress elsewhere |
| Soak (METRIC-003: 12 h memory growth under 5%) | [soak-runbook.md](soak-runbook.md) (lands on the soak branch; link resolves after merge) | Separate W8 branch | In progress elsewhere |
| METRIC-006 time to first slide (≤10 min) | [metric-006-time-to-first-slide-protocol.md](metric-006-time-to-first-slide-protocol.md) | Owner plus at least 3 new participants | Protocol ready; pass rule awaits owner ratification |

## Known gaps against PRD MVP

The checklists expose these gaps. The source predicts each related row fails or is N/A. They are
listed so the go/no-go weighs them knowingly, not so they block running the checklists.

| PRD | Gap | Evidence in source | Checklist rows |
|---|---|---|---|
| FR-019, FR-020, FR-021, FR-024 (songs) | No song editor (lyric sections, copyright/CCLI fields, section jump) and no public-domain hymn bundle. Songs can only be decks of text slides; a Song plan item cannot link content. | `dist/app.js` (link control only for `scripture` / `slide_group`); About & Licensing › SONG COPYRIGHT & CCLI ("isn't in this build yet") in `dist/index.html` | W-C2/C3, M-C2/C3 |
| FR-049 (lower-third content types) | No lower-third items or templates. Only the built-in `lower-third` theme on an output, or a virtual alpha NDI feed. | `selahcue-present/src/theme.rs` `BUILTIN_NAMES`; `dist/app.js` `PLAN_ADD_KINDS` | W-C10, M-C10 |
| FR-075 (crash-loop breaker) | No resume / start-clean choice after the breaker trips; the notice tells the operator to relaunch, and Storage & Backups now says the same (DEC-024). | `dist/app.js` crash-loop notice; `dist/index.html` Storage & Backups › Crash-loop protection | W-H7, M-H7 |
| FR-041 (display reconnection restore) | No hot-plug restore; SIGNAL LOST only when the window has no monitor at all. The output-lost card now tells the operator to reassign the display in Screens & Outputs (DEC-024). | `selahcue-desktop/src/main.rs` `OutputTelemetry::signal_label`; ADR-0004 spike S4 | W-D4/D5, M-D4/D5 |
| FR-155 (signed updates), release readiness | The updater is not configured: no release key, feed URL or download page, so the About page shows "Updates are not configured in this build." | `selahcue-operator/src/updater/trust.rs` (`RELEASE_UPDATE_PUBLIC_KEYS = &[]`, `RELEASE_UPDATE_FEED_URL = None`, `DOWNLOAD_PAGE_URL = None`); `docs/ops/UPDATER-KEY-CUSTODY.md` | W-G0, M-G0 |

Related references:

- `DEPLOYMENT.md` › Beta account and activation acceptance; Package and publish › Final packages.
- `docs/ops/DEPLOYMENT.md` §1 and §5 (unsigned beta, DEC-022) and §6e (crash reports).
- `docs/ops/UPDATER-KEY-CUSTODY.md` (signed updates; Windows installs, macOS and Linux notify only).
- `docs/decisions/DECISION-LOG.md`: DEC-020 (beta grant until 5 May 2027), DEC-021 (NDI runtime
  installed by the user), DEC-022 (unsigned installers).
