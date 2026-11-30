# SelahCue — Deployment & Configuration Keys

All hosts, secrets, and environment-specific configuration are supplied via **environment variables** — never hard-coded, never committed. This file documents **the keys** (names, purpose, whether secret, defaults). It contains **no secret values**; provide those per environment (a local `.env` that is git-ignored, your orchestrator's secret store, or the CI/host env).

**Status legend:** `WIRED` = read by the current code today · `PLANNED` = designed, not yet implemented · `DROPPED` = superseded/abandoned, kept for history · `SECRET` = never log, never commit, treat as a credential.

Grounding: [DEC-004](docs/decisions/DECISION-LOG.md) (licensing/offline entitlement), [DEC-005](docs/decisions/DECISION-LOG.md) (offline = license window), **[DEC-007](docs/decisions/DECISION-LOG.md) (traditional email/password auth, SelahCue-owned — SUPERSEDES the Logto/OIDC direction of DEC-006/ADR-0022)** / [ADR-0023](docs/architecture/adr/ADR-0023-customer-auth-email-password.md). Related ops doc: [docs/ops/WINDOWS-INSTALLER.md](docs/ops/WINDOWS-INSTALLER.md). **All `SELAHCUE_OIDC_*` / `LOGTO_*` keys below are `DROPPED` (never wired) per DEC-007.**

---

## 1. Platform API — Django (`implementation/api`)

### 1a. Core (WIRED — read in `selahcue_api/settings.py`)

> **The names below are exactly what the API reads, and `implementation/api/tests/test_deployment_env_docs.py` fails when this table and `settings.py` disagree** (a documented name nothing reads, a variable the API reads that has no row here, or a stale name in any default column or sentence of §1a–1e). It runs under `make api-check` and the weekly scheduled CI run, and in CI on any commit that changes these docs together with a file the workflow does not ignore; a docs-only commit does not start CI at all, because the workflow ignores `docs/**` and `**.md`, so run `make api-check` yourself when you edit this file. The API does **not** read `DJANGO_SECRET_KEY`, `DJANGO_DEBUG` or `DATABASE_URL`; setting them does nothing. The only operator-set names with a Django prefix are `DJANGO_ALLOWED_HOSTS` and `DJANGO_CSRF_TRUSTED_ORIGINS`.

| Key | Required | Secret | Default | Purpose |
|---|---|---|---|---|
| `ENVIRONMENT` | **prod: yes** | no | `dev` | `dev`, `staging` or `prod`. **When genuinely unset, an absent/empty `SECRET_KEY` plus any non-local `DJANGO_ALLOWED_HOSTS` entry refuses startup.** Local-only defaults still select dev, and explicit `dev` remains supported. The local host set is exactly `localhost`, `127.0.0.1`, `::1` (also `[::1]`) and `testserver`; wildcard/suffix entries are non-local. A configured raw key is outside this narrow guard. Any value other than exact `dev` makes the API refuse to start when `SECRET_KEY` is empty or public. It also refuses enabled `DEBUG` or `SELAHCUE_TRUST_ACTOR_HEADERS` outside exact `dev`, selects the mail defaults (`dev` points at mailhog, anything else expects real SMTP), and is the switch for the TLS-proxy warning (`selahcue_accounts.W002`) and the eager-Celery refusal. |
| `SECRET_KEY` | **prod: yes** | **SECRET** | empty ⇒ `selahcue-dev-only-insecure-key` in `dev` only | Django secret key. **Also the HMAC pepper** for license-key + device-token + account-session fingerprints (`apps/*/services.py::_fingerprint`) — rotating it invalidates existing key/token fingerprints, so treat as long-lived + backed up. The dev key, and the `replace-me-with-a-fresh-key` placeholder that earlier copies of `implementation/api/.env.sample` carried, are public (they are in this repository's history). When `ENVIRONMENT` is not `dev` the API **refuses to start**, with an error naming `SECRET_KEY`, if it is empty, is the dev key or is that placeholder (letter case, whitespace, matched ASCII quotes and invisible format characters such as a BOM, zero-width space or joiner, or soft hyphen are ignored when comparing). A short or weak key is not refused. |
| `DEBUG` | no | no | `false` | Debug mode (`1`/`true`/`yes`/`on` are true, ignoring case and surrounding whitespace; anything else, including unset, is false). **Startup refuses a true value whenever `ENVIRONMENT` is not exactly `dev`, including staging.** In dev it also gates the GraphQL IDE/introspection, zeroes HSTS and supplies the default for `SELAHCUE_TRUST_ACTOR_HEADERS`. |
| `DJANGO_ALLOWED_HOSTS` | **prod: yes** | no | `localhost 127.0.0.1 testserver` | Allowed Host headers, **space**-separated (commas are tolerated). Any non-local entry together with genuinely unset `ENVIRONMENT` and an absent/empty raw `SECRET_KEY` refuses settings import. See the `ENVIRONMENT` row for the exact local set. |
| `SELAHCUE_CORS_ALLOWED_ORIGINS` | as needed | no | `` (empty) | Comma-separated CORS origins. **Read but not enforced**: no CORS middleware is installed (the SPA is served same-origin), and `selahcue_accounts.W001` warns if it is set. |
| `SESSION_COOKIE_SECURE` | no | no | `true` when not DEBUG | Force secure session cookie. |
| `CSRF_COOKIE_SECURE` | no | no | `true` when not DEBUG | Force secure CSRF cookie. |
| `SECURE_HSTS_SECONDS` | no | no | `31536000` (prod) / `0` (debug) | HSTS max-age. |
| `SECURE_HSTS_INCLUDE_SUBDOMAINS` | no | no | `true` when not DEBUG | HSTS includeSubDomains. |
| `SECURE_HSTS_PRELOAD` | no | no | `true` when not DEBUG | HSTS preload. |
| `SELAHCUE_TRUST_FORWARDED_PROTO` | **prod behind a TLS proxy: yes** | no | `false` | Trust `X-Forwarded-Proto: https` (sets Django `SECURE_PROXY_SSL_HEADER`); on = `1`/`true`/`yes`/`on`, anything else off. Without it a browser `Origin: https://...` is refused by CSRF and HSTS is never sent. **Opt-in**: only where every route to Django goes through a proxy that overwrites the header, else a client can forge `https`. See `docs/ops/DEPLOYMENT.md` §6c. |
| `DJANGO_CSRF_TRUSTED_ORIGINS` | only if `Origin` differs from the forwarded `Host` | no | `` (empty) | Space- or comma-separated exact `https://host[:port]` origins (no `*`, no path); a bad entry refuses to boot. See `docs/ops/DEPLOYMENT.md` §6c. |
| `SELAHCUE_TRUST_ACTOR_HEADERS` | no | no | = `DEBUG` in dev; `false` elsewhere | **Dev/test bridge only** — trusts `X-SelahCue-Actor-*` headers as the caller identity, except `anonymous` (reserved for internal failed-confirm audit rows). **Startup refuses a true value whenever `ENVIRONMENT` is not exactly `dev`, including staging and explicit ingress opt-in.** False/unset is required outside dev. DEC-007/ADR-0023 replace this for customers with the opaque **account session token** (`Authorization: Bearer` / the `selahcue_account_session` cookie); staff IdP is still pending. |
| `SELAHCUE_ENABLE_ADMIN_CATALOGUE` | no | no | `false` | Enables the gated admin catalogue query and price/grant/rename mutations in exact `dev` only. **Startup refuses true outside exact `dev`; the service also refuses non-dev use.** Keep false/unset in every shared deployment until the separately reviewed real staff authenticator is implemented. This flag does not authenticate staff or enable production pricing. |
| `SELAHCUE_BETA_PLAN_CODE` | no | no | `` (empty) | Code of the catalogue plan granted to every self-service church during the public beta (production: `BETA`). The grant is created at registration, or at first activation for earlier orgs, and sits on top of the normal Free licence. **Empty switches the beta off**, as does an unknown code (one warning logged, never an error). Needs `SELAHCUE_BETA_ENDS_AT` too. |
| `SELAHCUE_BETA_ENDS_AT` | no | no | `` (empty) | ISO-8601 instant when the beta grants end, **exclusive** (production: `2027-05-06T00:00:00+00:00`). Naive values are read as UTC. Empty or unparseable switches the beta off; no grant is created at or after this instant. |
| `SELAHCUE_TRUSTED_PROXY_COUNT` | **prod behind a proxy: yes** | no | `0` | Number of **your own** proxies in front of Django, for the rate limiter's client-IP lookup (`X-Forwarded-For`). Too high is a limiter bypass, too low shares one bucket. See `docs/ops/DEPLOYMENT.md` §6b. |
| `SELAHCUE_ENTITLEMENT_SIGNING_KEY` | **prod: yes** | **SECRET** | — (none, on purpose) | Ed25519 seed (32 bytes, base64) signing offline entitlement manifests (DEC-004). No default and no dev fallback: unset, `GET /v1/entitlements/manifest` fails rather than serving an unsigned manifest. See `docs/ops/DEPLOYMENT.md` §6a. |
| `SENTRY_DSN` | no | **SECRET** | `` (empty) | Sentry error reporting (17tnw2bme8h). Empty = off: the SDK is never imported and nothing is sent. Personal data is scrubbed before sending. Set in staging/prod only. See `docs/ops/DEPLOYMENT.md` §6e. |
| `SENTRY_ENVIRONMENT` | no | no | the `ENVIRONMENT` value | Sentry environment tag. |
| `SENTRY_RELEASE` | no | no | `selahcue-api@<package version>` | Sentry release tag (for example the image tag or git sha). |
| `FRONTEND_BASE_URL` | prod: yes | no | `http://localhost:2000` | Base URL of the web surface that hosts `/verify` and `/reset`; the transactional emails link to it. |


#### Provider process configuration

| Key | Required | Secret | Default | Purpose |
|---|---|---|---|---|
| `SELAHCUE_PROVIDER_PROCESS_ROLE` | for provider work | no | `maintenance` | Exact case-sensitive role. Use `web` for WSGI/ASGI with public cloud requested, `usage` for the `provider_usage` worker, `provisioner` for the `provider_provisioning` worker or operator, and `maintenance` for beat or the `celery` worker. The `notes` role is reserved for Task7 integration. |
| `SELAHCUE_CLOUD_STT_ENABLED` | for web STT admission | no | `false` | Requests Deepgram admissions. Web requires a complete local admission policy and a wrapping keyring. |
| `SELAHCUE_CLOUD_NOTES_ENABLED` | for future public notes | no | `false` | Requests OpenAI notes admissions. Web refusing this flag and the notes worker refusing boot are expected until Task7 integrates qualified policy and its dedicated content store. Usage, provisioner and beat can continue. |
| `SELAHCUE_PROVIDER_PROVISIONING_ENABLED` | for new allocations | no | `false` | Requests new provisioning. The provisioner must have a complete local creation scope. Task4 applies admission, capacity and action gates. A recovery-only provisioner can start with this flag off. |
| `SELAHCUE_BEAT_PROVIDER_PROVISIONING_ENABLED` | no | no | `false` | Beat only. Schedules `providers.sweep` every five seconds on `provider_provisioning`. Enable after its dedicated worker is deployed and verified. |
| `SELAHCUE_BEAT_PROVIDER_USAGE_ENABLED` | no | no | `false` | Beat only. Schedules `usage.sweep` every minute on `provider_usage`. Enable after its dedicated worker is deployed and verified. May run with public admission disabled. |
| `SELAHCUE_PROVIDER_KEYRING_FILE` | for STT web and provisioner | secret file path | empty | Absolute path of schema v1 JSON with an active key ID and up to eight canonical unpadded base64url AES-256 keys. |
| `SELAHCUE_PROVIDER_USAGE_CREDENTIALS_FILE` | for usage | secret file path | empty | Absolute path of schema v1 reader credentials matching every parent in the usage-local policy. |
| `SELAHCUE_PROVIDER_PROVISIONING_CREDENTIALS_FILE` | for provisioner | secret file path | empty | Absolute path of schema v1 administrative credentials matching every parent in the provisioner-local policy. |
| `SELAHCUE_PROVIDER_DEPLOYMENT_POLICY_FILE` | for active provider roles | no | empty | Absolute path of schema v1 role-local parent policy and observed-records accounting acceptance receipt. |

The five flags default to false when unset or empty. Valid spellings are `1`, `true`, `yes`, `on`, `0`, `false`, `no` and `off`, ignoring case and surrounding whitespace. Invalid nonempty values, including whitespace-only values, refuse startup. The error names the setting and omits the value. Disabled web, maintenance and beat require no provider mounts. Explicit usage and provisioner workers still require their own mounts with public flags off. Use separate read-only mounts from trusted parent directories. Files must be regular, readable by the runtime UID and have no group/world permission bits. Worker queue sets must match the role exactly. Use a separate beat process. Production Compose passes the two scheduling flags only to beat. Their values are independent of public admission and provider creation flags. [Schedule verification and rollback](DEPLOYMENT.md#scheduled-work)

**The cloud AI on/off switch is deliberately not an environment variable** (17tnw2bmdc9, DEC-023). These flags say whether a deployment *can* run cloud AI; whether churches *may* use it is a database row that staff change with `python manage.py set_cloud_ai`, globally or for one organisation, without a redeploy. It defaults to off. [Cloud AI switch](DEPLOYMENT.md#cloud-ai-switch-server-side-no-redeploy)

Before enabling work, compare the actual role policies, their acceptance receipt and all normalized metadata for shared parents. Each web STT parent needs a usage parent with the matching reader credential. Each web parent eligible for new allocation needs a corresponding create-capable provisioner scope and credential. When Task7 is integrated, each admitted notes parent needs a matching notes role policy and custody configuration. For example, a web STT parent absent from usage must block enablement even when every scope shared by those roles agrees. A usage-only historical parent can remain configured for reconciliation. Local startup validates only its own inputs. Restart affected processes to load changed configuration.

### 1b. Database (WIRED — `settings.py::_database_config`)

> The API does **not** read a `DATABASE_URL` DSN. `settings.py` reads the discrete `SQL_*` variables (the First Pavilion house convention). With `SQL_ENGINE` unset it falls back to bundled SQLite only in exact `dev`. Every other `ENVIRONMENT` refuses a missing/blank or SQLite engine and a missing/blank or exact public-default database password at settings import. In production configure Postgres: the DEC-004 device instance-limit guard uses `select_for_update`, which SQLite silently no-ops, so the limit is only enforced on a row-locking backend.

| Key | Required | Secret | Default | Purpose |
|---|---|---|---|---|
| `SQL_ENGINE` | **prod: yes** | no | `django.db.backends.sqlite3` in dev only | Django database backend. Outside exact `dev`, settings import refuses an unset/blank engine or one ending in `sqlite3`, naming `SQL_ENGINE` and `ENVIRONMENT`. Configure `django.db.backends.postgresql` for deployment. |
| `SQL_DATABASE` | **prod: yes** | no | SQLite file path / `selahcue` (Postgres) | Database name (the file path for SQLite). |
| `SQL_USER` | **prod: yes** | no | `postgres` | Postgres user. |
| `SQL_PASSWORD` | **prod: yes** | **SECRET** | `postgres` in dev only | Outside exact `dev`, settings import refuses an unset/blank password or exact `postgres`, naming `SQL_PASSWORD` and `ENVIRONMENT` without logging the value. Whitespace-only is blank; configured values are preserved verbatim, with no strength or case-normalization policy. Dev retains the default for non-SQLite configurations. |
| `SQL_HOST` | **prod: yes** | no | `localhost` | Postgres host. |
| `SQL_PORT` | no | no | `5432` | Postgres port. |
| `DB_CONN_MAX_AGE` | no | no | `60` | Persistent-connection lifetime (seconds) for non-SQLite engines. |

### 1c. Customer account auth (WIRED — DEC-007 / ADR-0023, `apps/accounts/services.py` + `settings.py`)

Traditional email/password auth. All keys are optional (the code falls back to the documented defaults via `getattr`); set them per environment to tune. The **HMAC pepper for session/credential-token fingerprints is `SECRET_KEY`** (§1a) — rotating it invalidates all live account sessions + email-verify/reset tokens (users re-login / re-request), so treat as long-lived.

| Key | Required | Secret | Default | Purpose |
|---|---|---|---|---|
| `SELAHCUE_THROTTLE_REGISTER_GLOBAL` | no | no | `500` | Global signup claims per fixed hour, checked before the source budget. |
| `SELAHCUE_THROTTLE_REGISTER_IP` | no | no | `20` | Signup claims per trusted source per fixed hour. |
| `SELAHCUE_THROTTLE_RESET_CONFIRM_TRACE_NAMED` | no | no | `6000` | Shared hourly allowance for failed reset-confirm audit rows naming accounts. |
| `SELAHCUE_RESET_CONFIRM_TRACE_NAMED_DEGRADED_CEILING` | no | no | `600` | Hourly named trace allowance per worker during a cache outage. |
| `ACCOUNT_SESSION_TTL_SECONDS` | no | no | `2592000` (30 days) | Absolute account-session lifetime (DEC-007). `refreshSession` rotates + extends. Independent of — never shortens — the offline device-entitlement window. |
| `ACCOUNT_EMAIL_VERIFY_TTL_SECONDS` | no | no | `86400` (24h) | Email-verification token lifetime. |
| `ACCOUNT_PASSWORD_RESET_TTL_SECONDS` | no | no | `3600` (1h) | Password-reset token lifetime. |
| `ACCOUNT_LOGIN_LOCKOUT_THRESHOLD` | no | no | `5` | Failed logins before a per-user soft lockout. A locked account is refused with the **same `UNAUTHENTICATED`** as any failed login (never a distinct code — that would be an account-existence oracle). Durable (DB-backed on `CustomerUser`), bounded by user count — no in-memory growth. |
| `ACCOUNT_LOGIN_LOCKOUT_SECONDS` | no | no | `900` (15 min) | Lockout duration once the threshold trips. |
| `ACCOUNT_MIN_PASSWORD_LENGTH` | no | no | `10` | Minimum password length at signup / reset. |
| `ACCOUNT_RESEND_MIN_SECONDS` | no | no | `0.4` | Constant-time floor for the resend-verification mutation; keep it above the slowest branch. `0` disables padding and is for tests only. |
| `ACCOUNT_RESET_REQUEST_MIN_SECONDS` | no | no | `0.1` | Floor for allowed password-reset requests, after the real commit and synchronous broker publish. Reference healthy PostgreSQL/Redis study: slowest branch 29.121ms, leaving >70ms at this default. Measure your deployment and raise this above its slowest branch when the shared rate-limited overrun warning fires. Refused budgets never pad; allowed degraded responses still do, so cache outages retain the request-thread cost even when the fallback send ceiling is spent. `0` is for tests only. |

> **Native-client sign-in has its own app-level per-IP budget** (86ak5t1gw, ADR-0029): `POST /v1/sessions` is limited by `SELAHCUE_THROTTLE_SESSION_LOGIN` and `POST /v1/activations:with-session` by `SELAHCUE_THROTTLE_ACTIVATION` (its own bucket, same budget as the enrollment-key route). Both budgets are `(10, 60)` = 10 requests per minute per client IP. These two native budgets are fixed values in `selahcue_api/settings.py`. Bootstrap sign-in refuses admission during a limiter outage. Both depend on `SELAHCUE_TRUSTED_PROXY_COUNT` being set to the real proxy depth behind a reverse proxy, otherwise every caller shares the proxy's address. **An edge rule keyed on `/graphql/account` does not cover these paths — extend any such rule to `/v1/sessions` and `/v1/activations:with-session`.**

> Browser login uses the edge limit and durable per-user lockout. Browser signup checks a global Redis budget and then the trusted source. A source refusal consumes global credit, and cache outages return `RATE_LIMITED` before password hashing, database or mail work. The four signup and named trace environment settings take integer counts per fixed hour (1 through 2147483647). Unset or blank restores each default. [Signup admission and reset trace operations](docs/ops/DEPLOYMENT.md#signup-admission)

> **Email delivery** goes out over SMTP using the `MAIL_*` and `DEFAULT_*` keys in §1e (mailhog in `dev`). The provider choice (DEC-007) is still open; whichever it is, it is configured through those keys.

### 1d. Customer identity via OIDC/Logto (DROPPED — superseded by DEC-007)

The `SELAHCUE_OIDC_*` and `LOGTO_MGMT_*` relying-party keys (Logto-issued access-token validation, JWKS/introspection, M2M management) are **abandoned** per DEC-007 — never wired. Retained here only so old deploy configs referencing them are understood as no-ops. See §1c for the replacement.

### 1e. Background work, cache and mail (WIRED — `settings.py`)

Redis db **1** is the cache/throttle store and db **2** is the Celery broker; keep them separate. Operational detail: `docs/ops/DEPLOYMENT.md` §6b.

| Key | Required | Secret | Default | Purpose |
|---|---|---|---|---|
| `CELERY_BROKER_URL` | **prod: yes** | **SECRET** (may carry a password) | `redis://redis:6379/2` | Celery broker (Redis db 2). |
| `CELERY_BROKER_SOCKET_CONNECT_TIMEOUT` | no | no | `0.5` (seconds) | Redis broker connection timeout. Allowed `0.05` to `10`; invalid values refuse startup. |
| `CELERY_BROKER_SOCKET_TIMEOUT` | no | no | `0.5` (seconds) | Redis broker per-command timeout. Allowed `0.05` to `10`; email publishing does not reconnect or retry on the request thread. See DEPLOYMENT §6b. |
| `CELERY_RESULT_BACKEND` | **prod: yes** | **SECRET** (may carry a password) | `redis://redis:6379/2` | Celery result backend. |
| `CELERY_TASK_ALWAYS_EAGER` | no | no | `false` | Run tasks inline in the web process. Test/debug lever: **the API refuses to start with it on when `ENVIRONMENT` is `prod`.** |
| `CELERY_TASK_EAGER_PROPAGATES` | no | no | = `CELERY_TASK_ALWAYS_EAGER` | Re-raise task exceptions in the caller while eager. |
| `CACHE_URL` | **prod: yes** | **SECRET** (may carry a password) | `` (empty ⇒ per-process LocMemCache) | Redis cache for the throttle counters, db **1** (never the broker's db 2). Unset is unusable across web workers. |
| `CACHE_SOCKET_CONNECT_TIMEOUT` | no | no | `0.5` (seconds) | How long the cache waits to open a connection to Redis. Allowed `0.05` to `10`; anything else refuses to boot. |
| `CACHE_SOCKET_TIMEOUT` | no | no | `0.5` (seconds) | How long the cache waits for Redis to answer one command. Allowed `0.05` to `10`; anything else refuses to boot. |
| `CACHE_CIRCUIT_FAILURE_THRESHOLD` | no | no | `3` | Consecutive cache budget failures before this worker bypasses Redis. Integer `1` to `100`; blank uses default. See ops §6b. |
| `CACHE_CIRCUIT_COOLDOWN` | no | no | `5` (seconds) | Bypass duration before exactly one recovery probe. Finite `0.1` to `60`; blank uses default. See ops §6b. |
| `MAIL_HOST` | **prod: yes** | no | `selahcue_mailhog` in `dev`, empty otherwise | SMTP host. |
| `MAIL_PORT` | no | no | `1025` in `dev`, `587` otherwise | SMTP port (TLS is on outside `dev`). |
| `MAIL_USERNAME` | prod: yes | no | `` (empty) | SMTP username. |
| `MAIL_PASSWORD` | prod: yes | **SECRET** | `` (empty) | SMTP password. |
| `DEFAULT_FROM_EMAIL` | prod: yes | no | `noreply@selahcue.com` | Sender address; use your verified sending domain. |
| `DEFAULT_EMAIL` | no | no | `info@firstpavitech.com` | Read into `settings.DEFAULT_EMAIL`; nothing in the API uses it today. |

#### Pilot registration callbacks (P13 — disabled until configured)

These server-only n8n callbacks are separate from licensed-device downloads. No collection is enabled by adding these rows. Final owner/retention/notice and protected dedicated Sheet evidence are mandatory before enabling. Exact setup/recovery rules: `docs/release/pilot-registration/README.md`.

| Key | Required | Secret | Default | Purpose |
|---|---|---|---|---|
| `SELAHCUE_PILOT_REGISTRATION_ENABLED` | no | no | `false` | Enables only fully configured authenticated callbacks; disabled returns 404. |
| `SELAHCUE_PILOT_N8N_TOKEN` | when pilot enabled | **SECRET** | empty | Dedicated server callback Bearer token, 32–256 non-whitespace ASCII characters; never browser/form/source. |
| `SELAHCUE_PILOT_RECEIPT_KEY` | when pilot enabled | **SECRET** | empty | Separate short-lived receipt signing key; never a provider key or Django key fallback. |
| `SELAHCUE_PILOT_FINGERPRINT_KEY` | when pilot enabled | **SECRET** | empty | Separate payload/destination HMAC key; rotation requires allocation/binding reconciliation. |
| `SELAHCUE_PILOT_SHEET_ID` | when pilot enabled | no | empty | Dedicated private Google spreadsheet identifier. |
| `SELAHCUE_PILOT_SHEET_TAB` | when pilot enabled | no | empty | Dedicated structurally protected tab; no inserts/sorts/deletes or other writers. |
| `SELAHCUE_PILOT_SHEET_ROW_CAPACITY` | when pilot enabled | no | empty | Actual precreated final row index, including header; application bound 2–100000. Allocations are never recycled. |
| `SELAHCUE_PILOT_APPROVED_NOTICE_VERSIONS` | when pilot enabled | no | empty | Explicit space/comma-separated approved notice IDs; draft values rejected. |
| `SELAHCUE_PILOT_COLLECTION_OWNER` | when pilot enabled | no | empty | Approved record owner; not invented by this implementation. |
| `SELAHCUE_PILOT_RETENTION_DAYS` | when pilot enabled | no | empty | Approved 1–3650-day retention; expired attempts cannot issue receipts. Disposal must preserve row layout/valid allocation history. |
| `SELAHCUE_PILOT_SHEET_LAYOUT_PROTECTED` | when pilot enabled | no | `false` | Operator attestation backed by protection/access evidence; this flag does not itself protect Google Sheets. |
| `SELAHCUE_PILOT_RECEIPT_TTL_SECONDS` | when pilot enabled | no | empty | Explicit 30–3600-second receipt lifetime anchored once at confirmation; retry never extends expiry. |
| `SELAHCUE_PILOT_EXPIRES_AT` | when pilot enabled | no | empty | Fixed timezone-aware pilot end; owner choice 2027-04-30T23:59:59Z, not six months from each build/retry. |


#### Pilot private-download grant (P12 — disabled, real signer pending P10)

No grant is live by adding these settings. Registration policy, exact server-declared verified P11 manifest, P10 real signer and private-read proof remain mandatory. The service has no production fake signer. See `docs/release/pilot-download-grants.md`.

| Key | Required | Secret | Default | Purpose |
|---|---|---|---|---|
| `SELAHCUE_PILOT_GRANT_ENABLED` | no | no | `false` | Grant callback admission only; real signer remains required. |
| `SELAHCUE_PILOT_GRANT_N8N_TOKEN` | when enabled | **SECRET** | empty | Dedicated 32–256-character printable ASCII token, distinct from all P13 keys. |
| `SELAHCUE_PILOT_GRANT_STORAGE_TARGET` | when enabled | no | empty | Approved opaque private storage destination identifier; no client bucket selection. |
| `SELAHCUE_PILOT_GRANT_DOWNLOAD_ORIGIN` | when enabled | no | empty | Exact lowercase HTTPS signing origin, no path, userinfo or port. |
| `SELAHCUE_PILOT_GRANT_COHORT_ID` | when enabled | no | empty | Exact promoted manifest cohort identifier. |
| `SELAHCUE_PILOT_GRANT_MANIFEST_PATH` | when enabled | no | empty | Absolute server-owned regular JSON snapshot path; final symlinks refused. |
| `SELAHCUE_PILOT_GRANT_MANIFEST_SHA256` | when enabled | no | empty | SHA256 of exact consumed promoted manifest bytes. |
| `SELAHCUE_PILOT_GRANT_MAX_TTL_SECONDS` | when enabled | no | empty | Explicit integer1–300 seconds, further limited by anchored receipt/artifact/cohort expiry. |
| `SELAHCUE_PILOT_GRANT_SIGNED_QUERY_KEYS` | when enabled | no | empty | Space/comma-separated provider signature field allowlist; no PII/receipt/redirect fields. |
| `SELAHCUE_PILOT_GRANT_REQUIRED_PLATFORMS` | no | no | `Windows Ubuntu macOS` | Server-only space/comma-separated exact platform set: full Windows/Ubuntu/macOS or explicit Windows-only. Blank, duplicate, unknown and all other partial sets refuse. |
| `SELAHCUE_PILOT_GRANT_SIGNING_REQUIREMENTS` | when enabled | no | empty | Strict JSON object with exactly the declared required platform keys and approved signing states. Windows requires explicit `authenticode_verified` or `unsigned_pilot_approved`; macOS requires Developer ID/notarized/stapled. No unsigned default. |

---

## 2. Logto — self-hosted IdP service (DROPPED — superseded by DEC-007)

> **This entire section is abandoned per DEC-007** (traditional email/password auth, no self-hosted IdP). No Logto service is deployed and none of these env vars are used. Kept for history; the runbook `docs/ops/LOGTO-COOLIFY-DEPLOYMENT.md` is likewise superseded.

The IdP is self-hosted (DEC-006). These are Logto's own env vars — see the Logto self-hosting docs for the complete set; the load-bearing ones:

| Key | Required | Secret | Purpose |
|---|---|---|---|
| `LOGTO_DB_URL` (Logto's `DB_URL`) | yes | **SECRET** | Postgres DSN for Logto's own database (separate from the Platform API DB). |
| `LOGTO_ENDPOINT` (`ENDPOINT`) | yes | no | Public base URL Logto serves from (must match the OIDC issuer host). |
| `LOGTO_ADMIN_ENDPOINT` (`ADMIN_ENDPOINT`) | yes | no | Admin console URL. |
| `LOGTO_PORT` / `LOGTO_ADMIN_PORT` | no | no | Listen ports (default 3001 / 3002). |
| `LOGTO_TRUST_PROXY_HEADER` (`TRUST_PROXY_HEADER`) | prod: yes | no | Set when behind a TLS-terminating reverse proxy. |
| `LOGTO_POSTGRES_PASSWORD` | **prod: yes** | **SECRET** | Password for Logto's dedicated Postgres user; the password component of `LOGTO_DB_URL`. |

> Logto's **OIDC signing keys + cookie keys are stored in its Postgres** (`logto_configs`), not as env vars — protect the DB and rotate via the Logto CLI (see runbook §7). No key material is set through the environment.

### 2a. Logto backup / hosting (PLANNED — DevOps, Coolify-managed backups)

Coolify-managed encrypted offsite backups of the Logto Postgres (identity + signing keys are a system of record). See [docs/ops/LOGTO-COOLIFY-DEPLOYMENT.md](docs/ops/LOGTO-COOLIFY-DEPLOYMENT.md) §5–§6.

| Key | Required | Secret | Purpose |
|---|---|---|---|
| `LOGTO_BACKUP_S3_BUCKET` | prod: yes | no | Offsite S3-compatible bucket for Logto Postgres backups (separate account/region). |
| `LOGTO_BACKUP_S3_REGION` | prod: yes | no | Region of the backup bucket. |
| `LOGTO_BACKUP_S3_ACCESS_KEY_ID` | prod: yes | **SECRET** | Access key id for the backup bucket (least-privilege writer). |
| `LOGTO_BACKUP_S3_SECRET_ACCESS_KEY` | prod: yes | **SECRET** | Secret access key for the backup bucket. |
| `LOGTO_BACKUP_ENCRYPTION_KEY` | no | **SECRET** | Passphrase/key to encrypt backup dumps when not relying solely on storage-side SSE. |

**DevOps owner decisions (task 86ajy7aa3):** hosting **region**, TLS/reverse-proxy, backups + upgrade path, and **identity-data retention/deletion** (FR-176/FR-177, cross-border transfer) — align with the privacy posture. Full runbook: [docs/ops/LOGTO-COOLIFY-DEPLOYMENT.md](docs/ops/LOGTO-COOLIFY-DEPLOYMENT.md).

---

## 3. Desktop app (`implementation/desktop`)

### 3a. WIRED (read via `std::env::var` in the Rust workspace)

| Key | Required | Secret | Purpose |
|---|---|---|---|
| `SELAHCUE_CLOUD_URL` | for cloud-live | no | HTTPS base URL of the SelahCue-hosted cloud service (Providers & Privacy / AI notes; operator `--features cloud-live`). Absent/empty ⇒ cloud is not configured. Invalid or non-HTTPS ⇒ hosted cloud is disabled with a fixed diagnostic that never prints the configured URL. |
| `SELAHCUE_PASSPHRASE` | no | **SECRET** | Passphrase deriving the at-rest DB encryption key (Argon2id) when no OS keychain path is used (`selahcue-desktop/src/keys.rs`). |
| `SELAHCUE_STT_MODEL` | no | no | **Development builds only.** Path to a local Whisper model file to load instead of the pinned download; needs `SELAHCUE_STT_MODEL_SHA256`. A release build (`--release`, `make launch RELEASE=1`, the installer) ignores it, prints one line on stderr and uses the pinned, hash-checked model (17tnw2b0prh). Never set it on a production machine. |
| `SELAHCUE_STT_MODEL_SHA256` | with `SELAHCUE_STT_MODEL` | no | **Development builds only.** SHA-256 the `SELAHCUE_STT_MODEL` file must match. It proves the file is the one you meant, not that SelahCue ships it, which is why release builds ignore the pair. |
| `SELAHCUE_STT_CACHE` | no | no | Override the on-device STT model cache directory. Never point it at shared or network storage: the model file there is hashed once and then reopened by path to load, so anyone who can write to that directory can change the model that is loaded. |
| `SELAHCUE_SMOKE` | no | no | Test/smoke-run flag. |

> Runtime secrets the desktop *stores* (not env): the SelahCue account/session token and provider tokens live in the **OS keychain** (`KeyringSecretStore`), never in env or files.

The hosted cloud boundary requires HTTPS even for a loopback address. A refused value prints
`SELAHCUE_CLOUD_URL must be an HTTPS URL; hosted cloud is disabled`, without its userinfo or
query. Existing presentation/offline operation continues. `LicensingClient::new` is fallible:
callers must handle its fixed configuration error before attempting sign-in or activation.
The normal `ReqwestTransport::new` validates HTTPS before every GET/POST and also configures
reqwest with `https_only(true)`; it still follows no redirects, uses OS certificate roots and
ring, and keeps the existing connect/request deadlines.

Plain HTTP is available **only through the explicitly named test constructors**
`LicensingClient::new_for_loopback_tests` and `ReqwestTransport::new_for_loopback_tests`.
They admit HTTP only for parsed loopback IPv4/IPv6 addresses or literal `localhost`, never
arbitrary hosts or loopback-looking domain suffixes. They are for local test fixtures, are not
selected by an environment switch, and are never used by normal operator/cloud wiring. TLS,
redirect, proxy and wire tests retain their existing assertions; loopback HTTP fixtures opt in
explicitly. This is unrelated to the abandoned OIDC callback below.

### 3b. OIDC native client (DROPPED — superseded by DEC-007)

> **Abandoned per DEC-007.** The desktop no longer uses OIDC/PKCE; it signs in against the account GraphQL surface and stores the returned opaque **account session token** in the OS keychain (`account_token`, via `KeyringSecretStore`). None of the `SELAHCUE_OIDC_*` keys below are used.

The desktop is a **PUBLIC OIDC client** → Authorization Code + **PKCE**, **no client secret**. Proposed keys (baked into the build/config, not user secrets):

| Key | Required | Secret | Purpose |
|---|---|---|---|
| `SELAHCUE_OIDC_ISSUER` | yes | no | Logto issuer URL (same host as the API's issuer). |
| `SELAHCUE_OIDC_CLIENT_ID` | yes | no (public client) | The desktop app's Logto application id. **No client secret** — PKCE only. |
| `SELAHCUE_OIDC_REDIRECT_URI` | yes | no | Loopback (`http://127.0.0.1:<port>/callback`) or custom-scheme (`selahcue://auth/callback`) redirect. |

---

## Handling rules

- **Never commit secrets.** Keep real values in a git-ignored `.env` (or the host/orchestrator secret store). This file lists keys only.
- **Rotate with care:** `SECRET_KEY` doubles as the fingerprint HMAC pepper — rotating it invalidates issued license-key/device-token fingerprints (plan a migration if ever rotated).
- **Prod must-set:** `ENVIRONMENT` (`staging` or `prod`; **genuinely unset with an empty key and any non-local allowed host refuses settings import**; local-only defaults and explicit `dev` remain available, while a configured raw key is outside this narrow guard), `SECRET_KEY` (a fresh random value: when `ENVIRONMENT` is not `dev` the API refuses to start if it is empty, the dev key or the old `.env.sample` placeholder), `DEBUG` unset or `0`, `DJANGO_ALLOWED_HOSTS`, `SQL_ENGINE=django.db.backends.postgresql` with `SQL_DATABASE`, `SQL_USER`, `SQL_PASSWORD` and `SQL_HOST`, `CACHE_URL` (without it the rate-limit counters live in each web worker's own memory and reset on every restart, so the per-IP and per-address limits barely limit anything), `CELERY_BROKER_URL`, `CELERY_RESULT_BACKEND`, `MAIL_HOST`, `MAIL_USERNAME`, `MAIL_PASSWORD`, `DEFAULT_FROM_EMAIL`, `FRONTEND_BASE_URL`, `SELAHCUE_ENTITLEMENT_SIGNING_KEY`, and `SELAHCUE_TRUST_ACTOR_HEADERS` unset/false. Behind a TLS-terminating proxy also `SELAHCUE_TRUST_FORWARDED_PROTO` and `SELAHCUE_TRUSTED_PROXY_COUNT`, set exactly as their rows describe (the proxy must overwrite `X-Forwarded-Proto` and be the only route to Django; the count must be exact, because a count that is too high lets a client bypass the rate limiter). Every row above marked `prod: yes` belongs on this list; a test fails if one is missing.
- **Desktop is a public OIDC client** — it holds no client secret; PKCE + redirect validation carry the security (see the ADR-0022 security review, task 86ajy7aqw).
- Add new keys here in the same turn you add the `os.getenv`/`env::var` read, so this stays the single source of truth. For the API this is checked: `implementation/api/tests/test_deployment_env_docs.py` fails when a documented name is not read, when the API reads a name with no row here, and when a name in §1a–1e or `docs/ops/DEPLOYMENT.md` §6 is stale. Run it with `make api-check`; CI runs it on the weekly schedule and on commits that also change a file CI does not ignore, but a docs-only commit does not start CI.

### Provisioning policy publication

The provider deployment policy accepts an optional `creation_budgets` array. Each entry has
`provider` (`deepgram` or `openai`), `create_per_hour` and `create_per_day`. Use whole nonnegative
integers and at most one entry per provider. New creation requires positive global and parent
hourly and daily limits. Absent or zero global limits prevent new allocations. When provisioning
is disabled, eligible existing mappings can still be reused and the provisioner can perform
metadata recovery and previously authorized cleanup.

Install and migrate the API, then restart each role with its mounted policy files. An explicitly
initialized operator provisioner publishes the configured policy through `publish_provider_policy`.
Pass an empty cleanup authorization tuple unless the deployment has separately approved lifecycle
evidence for each authorized parent. Omitted global or parent policies preserve previously
published rows. Publish explicit zero budgets or remove the scope's create capability to revoke
create authority. Publishing changed parent policy starts a new inventory scan.

Allow the `provider_provisioning` worker to complete inventory before checking matching policy
digests, capacity and operator authority. Set production budgets only after provider lifecycle
and capacity qualification, and enable provisioning separately. No provider administration call
runs during application startup or policy publication.
