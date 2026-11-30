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

Related references:

- `DEPLOYMENT.md` › Beta account and activation acceptance; Package and publish › Final packages.
- `docs/ops/DEPLOYMENT.md` §1 and §5 (unsigned beta, DEC-022) and §6e (crash reports).
- `docs/ops/UPDATER-KEY-CUSTODY.md` (signed updates; Windows installs, macOS and Linux notify only).
- `docs/decisions/DECISION-LOG.md`: DEC-020 (beta grant until 5 May 2027), DEC-021 (NDI runtime
  installed by the user), DEC-022 (unsigned installers).
