# Deployment keys and credentials

Every secret, certificate and licensed payload SelahCue needs to build and ship, and exactly how to
obtain each one.

- **Build/design detail** lives elsewhere: `docs/ops/WINDOWS-INSTALLER.md` and
  `docs/superpowers/specs/2026-08-13-macos-dmg-build-design.md`. This document is about
  *credentials*.
- Keep private signing material and credentials outside git. Store them in the intended Actions,
  runtime or release-operator secret store.

## Status at a glance

| What | Needed for | Who supplies | State |
|------|-----------|--------------|-------|
| Apple Developer ID (6 secrets) | Future Developer ID signing and notarization | Owner | Waived for the public beta (DEC-022) |
| macOS NDI SDK (`libndi.dylib`) | Mac NDI build dependency | Owner | Stage the licensed universal SDK locally |
| Windows NDI runtime | NDI broadcast in the Windows build | — | **Self-provisioning in CI**; nothing to do |
| Windows code-signing cert | Authenticode signing | Owner | Record the final package's observed signature status |
| Django API env vars | Running the Platform API | Owner | Deployment-time |
| Sentry DSNs (API runtime, desktop build, website build) | Crash and error reporting (§6e) | Owner | Off until set |

The translation publication workflow already references Actions secrets. Installer upload uses
separate scoped credentials held by the release operator.
[Translation workflow](../../.github/workflows/publish-translations.yml) ·
[Installer publication](../../DEPLOYMENT.md#publisher-and-website-cutover)

---

## 1. Apple Developer ID — macOS signing and notarization

For the public beta the owner waived Apple Developer ID and notarization (DEC-022, 2026-11-30). Inspect the final
package and disclose **ad-hoc signed application, unsigned DMG, no Apple Developer ID signature or notarization**.
Record Gatekeeper behaviour and the native and Rosetta coverage.
[macOS package inspection](../delivery/evidence/public-release-macos-20261114.md)

The six secrets below use Tauri v2's names for a future Developer ID and notarization setup.

| Secret | Example / format |
|--------|------------------|
| `APPLE_CERTIFICATE` | base64 blob of a `.p12` file (a few KB — well within the secret size limit) |
| `APPLE_CERTIFICATE_PASSWORD` | the password you set when exporting the `.p12` |
| `APPLE_SIGNING_IDENTITY` | `Developer ID Application: Your Org (ABCDE12345)` |
| `APPLE_ID` | `you@example.com` |
| `APPLE_PASSWORD` | `abcd-efgh-ijkl-mnop` (app-specific — **not** your Apple ID password) |
| `APPLE_TEAM_ID` | `ABCDE12345` (10 characters) |

### 1.1 Prerequisite: Apple Developer Program

Enrol at [developer.apple.com/programs](https://developer.apple.com/programs/) — **$99/year**.
Enrolment is not instant; organisation accounts need a D-U-N-S number and can take days. There is no
way to notarize without it.

> For an organisation account, only the **Account Holder** can create a Developer ID certificate.
> If you are on a team without that role, see §1.7 for the App Store Connect API alternative.

### 1.2 `APPLE_SIGNING_IDENTITY` — create the certificate

You need a **Developer ID Application** certificate. This is a specific type — "Apple Development"
and "Apple Distribution" certificates will *not* notarize.

Easiest route, in Xcode:

> Settings → Accounts → select your team → Manage Certificates → **+** → **Developer ID Application**

It installs straight into your login keychain. Then read back the exact identity string:

```bash
security find-identity -v -p codesigning
```

Copy the full quoted name, e.g. `Developer ID Application: Your Org (ABCDE12345)`. That whole string
is `APPLE_SIGNING_IDENTITY`.

### 1.3 `APPLE_CERTIFICATE` and `APPLE_CERTIFICATE_PASSWORD` — export it

CI has no keychain, so the certificate travels as a base64-encoded `.p12`:

1. Open **Keychain Access** → **login** keychain → **My Certificates**.
2. Find the "Developer ID Application: …" entry and expand it — it **must** show a private key
   underneath. Without the key it cannot sign.
3. Right-click the certificate → **Export** → format **Personal Information Exchange (.p12)**.
4. Set a strong password. That password is `APPLE_CERTIFICATE_PASSWORD`.

Encode it:

```bash
base64 -i DeveloperID.p12 | pbcopy   # now on your clipboard as APPLE_CERTIFICATE
```

Then delete the `.p12` from disk — it is a signing key, and anything signed with it is attributed to
you.

### 1.4 `APPLE_ID`

The email address of the Apple account enrolled in the Developer Program.

### 1.5 `APPLE_PASSWORD` — app-specific password

**Not your Apple ID password.** Apple rejects account passwords for notarization.

> [appleid.apple.com](https://appleid.apple.com) → Sign-In and Security → **App-Specific Passwords**
> → **+** → name it something like `selahcue-notarize`

You get a `xxxx-xxxx-xxxx-xxxx` string, shown **once**. Copy it immediately.

### 1.6 `APPLE_TEAM_ID`

> [developer.apple.com/account](https://developer.apple.com/account) → Membership details → **Team ID**

It is also the 10-character code in parentheses at the end of your signing identity.

### 1.7 Alternative: App Store Connect API key

If the app-specific password route is blocked (common on organisation accounts where the Apple ID
lacks the right role), Tauri also accepts an API key. Supply these *instead of* `APPLE_ID`,
`APPLE_PASSWORD` and `APPLE_TEAM_ID`:

| Secret | Where |
|--------|-------|
| `APPLE_API_ISSUER` | App Store Connect → Users and Access → Integrations → Issuer ID |
| `APPLE_API_KEY` | the key ID of a generated key |
| `APPLE_API_KEY_PATH` | path to the downloaded `AuthKey_<id>.p8` on the runner |

The `.p8` downloads **once** and cannot be retrieved again.

### 1.8 Renewal

Developer ID certificates last 5 years; app-specific passwords do not expire but are revoked if the
Apple ID password changes; **Developer Program membership lapses annually and takes notarization
with it.** An expired membership fails the build at the notarization step, not at signing.

---

## 2. NDI SDK

### macOS — owner-supplied

The NDI SDK for Apple is licence-gated and cannot be fetched unattended (it returns HTTP 403 to
scripted downloads — this is why the Windows job takes a different route).

1. Download the **NDI SDK for Apple** from [ndi.video](https://ndi.video/for-developers/ndi-sdk/)
   (accept the licence; they email a link).
2. Install it on the build host, then stage it locally.
   ```bash
   scripts/fetch_ndi_sdk.sh              # auto-detects /Library/NDI SDK for Apple
   ```
3. Check the staged dylib for both `x86_64` and `arm64` slices and the `@rpath` install name.
   Capture its exact input digest in the build receipt.

### Windows — nothing to do

CI self-provisions: it downloads the **public** NDI runtime redistributable, generates an import
library from the DLL's exports, and builds against that. No licence-gated download, no secret.

### Redistribution

Both platforms ship the NDI runtime unmodified and must not rename it. Installer docs carry the
attribution: *"NDI® is a registered trademark of Vizrt NDI AB."*

---

## 3. macOS SDK build input

The current source tracks no macOS SDK dylib in Git LFS. Use the locally staged SDK in §2
and record the exact licensed input and final-package inspection.
[macOS packaging baseline](../delivery/evidence/public-release-macos-20261114.md)

---

## 4. Adding secrets to GitHub

Repository → Settings → Secrets and variables → Actions → **New repository secret**. Or:

```bash
gh secret set APPLE_CERTIFICATE < cert.b64
gh secret set APPLE_CERTIFICATE_PASSWORD
gh secret set APPLE_SIGNING_IDENTITY
gh secret set APPLE_ID
gh secret set APPLE_PASSWORD
gh secret set APPLE_TEAM_ID
```

Secrets are write-only — you cannot read one back to check it, only overwrite it. A typo surfaces as
a build failure, so verify each value before setting it.

---

## 5. Windows code signing

Record actual Authenticode status on the final NSIS package and the installed binaries.
Test SmartScreen behaviour with a browser-downloaded package on clean Windows. The public beta
ships unsigned (owner decision DEC-022, 2026-11-30); disclose it on the download and support pages.
[Windows package acceptance](../../DEPLOYMENT.md#final-packages)

---

## 6. Platform API (Django) runtime environment

Not GitHub secrets — environment variables on whatever host runs `implementation/api`. Defaults are
development-safe, which means **an unset production variable is usually the insecure choice**.

Key names follow the **First Pavilion house convention** — the same ones yharah-logistics uses
(`api/.env.sample` there). A full sample lives at `implementation/api/.env.sample`; its `SECRET_KEY` is blank on purpose, so a copy of it boots only in `dev` (where blank means the dev key) and is refused everywhere else until you set a real one.

| Variable | Default | Production |
|----------|---------|-----------|
| `ENVIRONMENT` | `dev` | **Required: `staging` / `prod`.** Genuinely unset with an absent/empty raw `SECRET_KEY` and any non-local `DJANGO_ALLOWED_HOSTS` entry refuses settings import. Local-only defaults still select dev; explicit `dev` and a configured raw key remain outside that narrow guard. See the precise boundary below. It also gates the mail backend, the `SECRET_KEY` check below, and refusal of enabled `DEBUG` or `SELAHCUE_TRUST_ACTOR_HEADERS` outside exact `dev` |
| `SECRET_KEY` | dev-only fallback | **Required, and not a public value. The app refuses to boot when `ENVIRONMENT != dev` and this is empty, equals the dev key, or equals the `replace-me-with-a-fresh-key` placeholder that earlier copies of `.env.sample` carried (letter case, whitespace, matched ASCII quotes and invisible format characters such as a BOM, zero-width space or joiner, or soft hyphen are ignored when comparing).** It is also the HMAC pepper for licence-key, device-token and account-session fingerprints: rotating it invalidates them all |
| `DEBUG` | `0` | **Startup refuses true outside exact `dev`, including staging.** Leave `0` or unset; see below |
| `DJANGO_ALLOWED_HOSTS` | `localhost 127.0.0.1 testserver` | **Required. Space-separated** (commas tolerated). Non-local entries trigger the omitted-environment/empty-key guard described below |
| `SQL_ENGINE` | `…backends.sqlite3` in dev only | **Startup refuses unset/blank or SQLite outside exact `dev`**, naming `SQL_ENGINE` and `ENVIRONMENT`. Configure `django.db.backends.postgresql`; row-locking is required, see below |
| `SQL_DATABASE` / `SQL_USER` / `SQL_HOST` / `SQL_PORT` | SQLite path / `postgres` / `localhost` / `5432` | **Required** for Postgres |
| `SQL_PASSWORD` | `postgres` in dev only | **Startup refuses unset/blank or exact `postgres` outside exact `dev`**, naming `SQL_PASSWORD` and `ENVIRONMENT` without echoing the value |
| `DB_CONN_MAX_AGE` | `60` | Tune to your pooling |
| `CELERY_BROKER_URL` | `redis://redis:6379/2` | Point at the real Redis |
| `CELERY_BROKER_SOCKET_CONNECT_TIMEOUT` | `0.5` (seconds) | Redis broker TCP connect timeout; allowed `0.05` to `10`, invalid values refuse startup. See §6b |
| `CELERY_BROKER_SOCKET_TIMEOUT` | `0.5` (seconds) | Redis broker per-command timeout; allowed `0.05` to `10`, invalid values refuse startup. See §6b |
| `CELERY_RESULT_BACKEND` | `redis://redis:6379/2` | Point at the real Redis |
| `SELAHCUE_BEAT_PROVIDER_PROVISIONING_ENABLED` | `false` | Beat only. Enable the five-second provisioning sweep after verifying the dedicated `provider_provisioning` worker. |
| `SELAHCUE_BEAT_PROVIDER_USAGE_ENABLED` | `false` | Beat only. Enable the minutely usage sweep after verifying the dedicated `provider_usage` worker. |
| `CACHE_URL` | empty → LocMemCache | **Set it.** `redis://…/1` — db **1**, never the broker's db 2. See §6b |
| `CACHE_SOCKET_CONNECT_TIMEOUT` | `0.5` (seconds) | Leave the default. How long the cache waits to open a connection to Redis. Allowed `0.05` to `10`; anything else refuses to boot. See §6b |
| `CACHE_SOCKET_TIMEOUT` | `0.5` (seconds) | Leave the default. How long the cache waits for Redis to answer one command. Allowed `0.05` to `10`; anything else refuses to boot. See §6b |
| `CACHE_CIRCUIT_FAILURE_THRESHOLD` | `3` | Integer `1` to `100`; consecutive cache errors before this worker bypasses the store. See §6b |
| `CACHE_CIRCUIT_COOLDOWN` | `5` (seconds) | Finite `0.1` to `60`; bypass duration before a single recovery probe. See §6b |
| `SELAHCUE_THROTTLE_REGISTER_GLOBAL` | `500` | Global signup claims per fixed hour, checked before the source budget. |
| `SELAHCUE_THROTTLE_REGISTER_IP` | `20` | Signup claims per trusted source per fixed hour. |
| `SELAHCUE_THROTTLE_RESET_CONFIRM_TRACE_NAMED` | `6000` | Shared hourly allowance for failed reset-confirm audit rows naming accounts. |
| `SELAHCUE_RESET_CONFIRM_TRACE_NAMED_DEGRADED_CEILING` | `600` | Hourly named trace allowance per worker during a cache outage. |
| `SELAHCUE_TRUSTED_PROXY_COUNT` | `0` | Number of *your own* proxies in front of Django. See §6b |
| `SELAHCUE_TRUST_FORWARDED_PROTO` | `0` (off) | Set `1` (or `true`/`yes`/`on`) behind a TLS-terminating proxy that overwrites `X-Forwarded-Proto`, else browser CSRF fails and HSTS is never sent. Opt-in because the header is forgeable, and it makes HSTS live. See §6c |
| `DJANGO_CSRF_TRUSTED_ORIGINS` | empty | Exact `https://host[:port]` origins (no `*`, no path), only if the browser `Origin` differs from the forwarded `Host`. A bad entry refuses to boot. See §6c |
| `MAIL_HOST` / `MAIL_PORT` / `MAIL_USERNAME` / `MAIL_PASSWORD` | mailhog on `:1025` in dev | **Required** to send email |
| `DEFAULT_FROM_EMAIL` / `DEFAULT_EMAIL` | SelahCue defaults | Set to your verified sending domain |
| `SENTRY_DSN` | empty | Sentry error reporting. **Empty = off**: the SDK is never imported and nothing is sent. Set it in staging/prod only, never locally. Events are scrubbed of personal data before they leave the process; see §6e |
| `SENTRY_ENVIRONMENT` | the `ENVIRONMENT` value | Sentry environment tag. Leave unset unless one `ENVIRONMENT` needs splitting. See §6e |
| `SENTRY_RELEASE` | `selahcue-api@<package version>` | Sentry release tag; pass the image tag or git sha if you want releases per deploy. See §6e |
| `SELAHCUE_CORS_ALLOWED_ORIGINS` | empty | Leave empty. It is read but **not enforced**: no CORS middleware is installed (the SPA is served same-origin), and `selahcue_accounts.W001` warns if it is set |
| `SELAHCUE_TRUST_ACTOR_HEADERS` | follows `DEBUG` in dev; false elsewhere | **Startup refuses true outside exact `dev`, including staging and explicit opt-in.** See below |
| `SELAHCUE_ENABLE_ADMIN_CATALOGUE` | false | **Keep false/unset in every shared deployment. Startup and the service refuse enablement outside exact `dev`.** The admin catalogue slice is mergeable before staff sign-in, but must remain disabled in production until that authenticator passes security review. This flag is not authentication. |
| `SELAHCUE_ENTITLEMENT_SIGNING_KEY` | **none** | **Required** to issue offline entitlements. See §6a |
| `SECURE_HSTS_SECONDS` | `31536000` when debug is off | Start with `300` and both subdomain and preload flags off, as in production Compose. Ramp up after HTTPS verification. See §6c. |
| `ACCOUNT_SESSION_TTL_SECONDS` | 30 days | Policy choice |
| `ACCOUNT_EMAIL_VERIFY_TTL_SECONDS` | 24 hours | Policy choice |
| `ACCOUNT_PASSWORD_RESET_TTL_SECONDS` | 1 hour | Policy choice |
| `ACCOUNT_LOGIN_LOCKOUT_THRESHOLD` | `5` | Policy choice |
| `ACCOUNT_LOGIN_LOCKOUT_SECONDS` | `900` | Policy choice |
| `ACCOUNT_MIN_PASSWORD_LENGTH` | `10` | Policy choice |

> **`SQL_ENGINE` must be Postgres in production, not merely preferred.** The DEC-004 device
> instance limit is enforced with `select_for_update`, which SQLite silently no-ops
> (`has_select_for_update = False`). On SQLite two concurrent activations can both observe
> `active_devices = 0` and exceed `device_limit`. The guard is not wrong — it simply has no
> effect without a row-locking backend.

Database validation runs at settings import, including under gunicorn/uwsgi without system
checks. Any `ENVIRONMENT` other than exact `dev` refuses missing/whitespace-only `SQL_ENGINE`
or an engine ending in `sqlite3`; it also refuses missing/whitespace-only `SQL_PASSWORD` or the
exact public default `postgres`. The guard does not restrict all other backends to an allowlist
or impose a password-strength policy. Password values are not normalized or logged. Exact dev
retains SQLite fallback and the existing non-SQLite password default; no database data is changed
by these checks. Configure Postgres and a real password before starting a deployed API.

The omitted-environment guard runs when settings are imported, including under gunicorn or
uwsgi; it does not rely on `manage.py check`. It refuses only the conjunction of genuinely
unset `ENVIRONMENT`, absent/empty raw `SECRET_KEY`, and at least one non-local
`DJANGO_ALLOWED_HOSTS` entry. The local set is exactly `localhost`, `127.0.0.1`, `::1`
(including Django's bracketed `[::1]` spelling), and `testserver`. Wildcards, suffix patterns,
and other addresses are non-local. A mixed local/non-local list is refused too.

This uses option (a) from [17tnw2b9d9y](https://app.clickup.com/t/17tnw2b9d9y): it works for every settings entry point without
assuming Coolify uses a particular Dockerfile, while keeping bare local development available.
It is a narrow omission guard, not a universal deployment detector: explicit `dev` and a
configured nonempty raw key retain their existing behavior. Set `ENVIRONMENT=staging` or
`ENVIRONMENT=prod` and a real key in deployed environments; those modes also select the real
SMTP defaults and enable the TLS-proxy warning.

Generate a secret key:

```bash
python -c "import secrets; print(secrets.token_urlsafe(64))"
```

> **`DEBUG` and the actor-header bridge are dev-only.** Startup raises an actionable error
> naming the flag and environment if either `DEBUG` or `SELAHCUE_TRUST_ACTOR_HEADERS` is true
> when `ENVIRONMENT` is anything other than exact `dev`. This includes staging: an explicit
> bridge opt-in is refused even behind an ingress that strips identity headers. In dev the
> bridge follows `DEBUG` unless explicitly overridden; debug also enables the GraphQL IDE and
> introspection and zeroes HSTS. The bridge rejects `anonymous`, which remains available only
> for internally generated failed-confirm audit actors. Keep both flags false/unset outside dev;
> production staff identity integration remains a separate prerequisite.

---

## 6a. Entitlement signing key (Platform API)

`SELAHCUE_ENTITLEMENT_SIGNING_KEY` — the Ed25519 private seed that signs offline entitlement
manifests (DEC-004). **It has no default**, and unlike `SECRET_KEY` it has no dev fallback either: if it is unset,
`GET /v1/entitlements/manifest` fails loudly rather than serving an unsigned manifest. A
well-known dev fallback would let anyone forge an entitlement and void the offline model.

For the current public release, obtain the authorised matching seed from restricted storage.
It must decode from standard base64 to 32 bytes. Verify its derived raw public key and ID
`c75d9ded` against the final packaged trust. A new independent seed will fail verification
with those packages. If custody of the matching seed cannot be verified, pause rollout and
qualify a coordinated rotation.

Store the seed in the API runtime environment and a restricted recovery store. Exercise
acceptance of a matching manifest and refusal of an untrusted signature on each final package.
[Signer inspection and release checks](../../DEPLOYMENT.md#entitlement-signing-key)

### Rotation

The `key_id` in each envelope is derived from the public key (first 8 hex of its SHA-256), so
clients select the right key without a registry:

1. Generate the new seed; derive its public key and `key_id`.
2. Ship a desktop release whose trusted-key set contains **both** the old and new public keys.
3. Wait for adoption — manifests signed by the old key keep verifying throughout.
4. Switch `SELAHCUE_ENTITLEMENT_SIGNING_KEY` on the server to the new seed.
5. Drop the old public key in a later release.

Never sign with two keys at once; the envelope carries exactly one signature. Rotation is
**not** a revocation mechanism — an already-issued manifest stays valid until the licence
expires (DEC-005), regardless of key changes.

---

## 6b. Ops requirements — ingress, throttling and Redis

The deployment remains responsible for stripping identity headers, edge flood protection and
shared Redis. The startup guards in §6 refuse the dev identity bridge outside dev; those guards
do not replace the edge and Redis controls below.

### The ingress must strip inbound `X-SelahCue-*` headers

Strip inbound identity headers at the edge and verify a forged header does not survive to
Django. Keep `SELAHCUE_TRUST_ACTOR_HEADERS` false/unset in every shared deployment, including
staging. **Stripping does not permit enabling the bridge outside dev:** startup refuses it.

The dev bridge cannot distinguish a caller's identity headers from headers an ingress added.
When enabled locally it trusts caller-selected identities and staff permissions, so use it only
in a trusted local development environment. It rejects the `anonymous` kind; internal
failed-confirm audit rows still use that kind. Real customer session authentication takes
precedence over the bridge. Production staff identity integration remains separate.

### Per-IP flood protection belongs at the edge

The app carries a fixed-window rate limiter on the `/v1` device-auth endpoints (activation,
licence refresh, entitlement manifest and native account sign-in). It uses endpoint and client
IP budgets in `SELAHCUE_THROTTLE_*`. Apply connection and request-rate limits at the edge
on both public origins for reachable routes. Include `/graphql/account`, `POST /v1/sessions`,
`POST /v1/activations:bound-with-session`, `POST /v1/activations:with-session` and the
other reachable device routes. Verify edge limits and Django's client IP on both origins.
[Coolify ingress procedure](../../DEPLOYMENT.md#deploy-and-verify-the-platform)

It runs *inside* Django, so a request must be accepted, routed and middleware-processed before it
can be refused — a flood large enough to matter has already consumed a worker slot by then. It
also permits ordinary device traffic during Redis outages. Native bootstrap sign-in and
browser signup require successful cache admission before password work. Ingress connection
and request-rate limits protect the worker slots before a request reaches Django.

`SELAHCUE_TRUSTED_PROXY_COUNT` ties the two together. It is the count of **your own** proxies
between the client and Django, and it defaults to `0`, meaning the limiter keys on `REMOTE_ADDR`
and ignores `X-Forwarded-For` entirely. Raise it only to the real number of hops you control:
the header is caller-supplied, so a count that is too high makes the limiter read an attacker-
controlled value and hands out a fresh budget per request — one header, limiter gone. Too low is
merely inaccurate (everyone behind the proxy shares a bucket); too high is a bypass.

### Signup admission

`registerCustomerUser` checks valid input against a fixed global window (500 per hour), then a
window for the trusted source (20 per hour). Missing request context shares one fixed source
bucket. Both checks precede password hashing, database work and mail. Source refusals still
consume global credit. Each global window can start at most its limit in new source keys.
A full window or an unavailable cache returns the same `RATE_LIMITED` GraphQL error for
existing and new email addresses. Restore Redis to recover signup during a store outage.

The signup limits and the two named trace aggregate limits in the environment table accept
integer claims per hour from 1 through 2147483647. Unset or blank uses the documented defaults.
An invalid value stops settings startup. To roll back tuning, restore the prior values (or
remove overrides for defaults) and recreate the API workers. Shared counters retain their
original expiry. Reverting to a release predating these limits restores the previous unbounded
signup and named trace behavior.

### Redis must not be publicly reachable

Bind it to the private network, or require auth and TLS if it must cross one. It has no
authentication by default and no per-key authorisation at all.

It holds two things that matter. Db **1** is the throttle counters: write access is enough to
zero anyone's budget, or to set every counter past its limit and 429 the whole device fleet. Db
**2** is the Celery broker: queued messages are task names plus arguments, and anyone who can
write to that queue can make the worker execute any registered task with arguments of their
choosing — including the transactional-email tasks, which carry credential tokens. Read access
alone exposes those tokens in flight.

Keep the two on separate databases as configured. `CACHE_URL` ends in `/1` and the Celery URLs
end in `/2` so that a `FLUSHDB` on either — during an incident, say, to clear a poisoned queue —
cannot take the other with it.

### A Redis that stops answering must not stall requests

The outage policy takes effect once the cache operation times out. A Redis that is **up but wedged** — a failing node, a network partition, memory pressure
— still accepts the connection and then never replies. With no socket timeout the app waits forever
for that reply, so the limiter never gets to fail open: every request that spends a throttle budget
is held for as long as Redis stays wedged, and a cache fault becomes a full API outage.

Routes that spend a budget, and how many:

- **One budget:** `POST /v1/activations`, `POST /v1/activations:bound`, `POST /v1/sessions`,
  `POST /v1/activations:with-session`, `POST /v1/activations:bound-with-session`,
  `POST /v1/license:refresh`, `GET /v1/entitlements/manifest`, and the GraphQL mutations
  `verifyEmail` and the source check for `confirmPasswordReset`. A failed confirm may also
  consult one anonymous trace budget or two named trace budgets.
- **Two budgets:** the GraphQL mutation `registerCustomerUser`.
- **Three budgets:** the GraphQL mutations `requestPasswordReset` and `resendVerificationEmail`.

The cache connection therefore carries two timeouts, in seconds, both read from the environment:

| Variable | Default | Allowed range | What it bounds |
|----------|---------|---------------|----------------|
| `CACHE_SOCKET_CONNECT_TIMEOUT` | `0.5` | `0.05` to `10` | Opening the TCP connection to Redis, and nothing after it |
| `CACHE_SOCKET_TIMEOUT` | `0.5` | `0.05` to `10` | Waiting on Redis for anything once the TCP connection is open: each command, and on a new connection the handshake too |

- **Per-process cache circuit (17tnw2b2kab).** After `CACHE_CIRCUIT_FAILURE_THRESHOLD`
  consecutive budget-store errors (default `3`), that worker skips store access for
  `CACHE_CIRCUIT_COOLDOWN` seconds (default `5`). A successful counter operation, including a
  real denial, resets the consecutive error count. The threshold accepts integers `1` to `100`;
  cooldown accepts finite seconds `0.1` to `60`. Blank uses the default; invalid values refuse
  startup with a diagnostic naming only the setting. These operational limits prevent a typo
  from making every transient error open the circuit indefinitely or allowing an excessive
  run of failing requests before protection starts. Tune against measured traffic and recovery.
  After cooldown exactly one request probes Redis; concurrent requests continue to receive
  the existing unavailable outcome. Success closes the circuit; failure starts a fresh cooldown.
  Calls already in flight may still finish; their older results cannot close or extend a newer
  outage. No circuit lock is held during Redis I/O. State is a few counters, a timestamp and a
  lock per worker, shared across identities; restart clears it. Workers recover independently.
  Bypassed checks retain the unavailable outcome, caller-specific admission and degraded mail
  ceilings, plus the existing once-per-minute outage report. They do not consume a Redis budget.
  The first three sequential stalls still pay the socket timeout; cooldown traffic does not.
  This circuit does not detect a slow store that keeps answering within its socket timeout.
  Celery broker publication is a separate connection and ticket; it has no cache circuit.
- **Healthy Redis: nothing changes.** A healthy Redis answered one command in a few milliseconds
  (26 ms at worst in this change's performance review), so the default is at least 19 times the
  worst healthy sample.
- **A stalled Redis is treated exactly like a down one.** The call raises, the throttle **permits
  the request** with two exceptions. Browser signup returns `RATE_LIMITED`. Native bootstrap
  login (`POST /v1/sessions`) returns 429 before password
  work when its budget cannot be checked (17tnw2b1wq9; see the API README). Already activated
  devices and other native routes retain their existing fail-open availability. The degraded
  send ceilings apply (`SELAHCUE_RESEND_DEGRADED_SEND_CEILING`,
  `SELAHCUE_RESET_SEND_DEGRADED_CEILING`), and the same one-line `rate-limit store unavailable`
  warning is logged (once a minute per worker; for a stall it names `TimeoutError`).
- **Degraded mail is a per-worker send-claim ceiling (17tnw2b1x1p).**
  `SELAHCUE_RESEND_DEGRADED_SEND_CEILING` and `SELAHCUE_RESET_SEND_DEGRADED_CEILING`
  are separate `(limit, window_seconds)` code settings in `settings.py`, both defaulting to
  `(20, 3600)`; they are not environment variables. If the cache budget is unavailable,
  each worker claims from its own in-process fixed window. The effective fleet ceiling is
  **limit × number of workers**, for each endpoint's configured window: with four workers,
  the default permits up to80 claims per hour for resend and separately80 for reset requests.
  This is not a coordinated rolling-hour fleet cap: windows start independently, and a
  worker restart clears its in-process state. Every valid call claims a unit, including an
  unknown address, so actual emails may be fewer than claims. When the ceiling is spent,
  no token is minted and no email sent; browser callers still receive the normal
  `accepted:true`, and existing links remain usable. Raising either setting increases
  outage-time exposure. Restore the shared store to restore shared budgets. Native bootstrap
  `POST /v1/sessions` retains its distinct429-before-password-work outage refusal; activated
  devices and the other native routes retain their existing fail-open policy.
- **IP cache-key privacy and root-key rotation (17tnw2b1x1p).** Native route IP budgets and
  the five browser IP scopes (registration, verify email, resend verification, request reset and confirm
  reset) store `ip:v1:` plus an HMAC-SHA256 digest of the already-resolved source bucket.
  Django's `salted_hmac` derives dedicated key material as SHA256 of the purpose
  `selahcue_api.apps.throttling.ip_bucket.v1` followed by the configured `SECRET_KEY`.
  This separates IP-cache identities from credential, email and audit HMAC purposes without
  adding a separately provisioned secret. The underlying identity still unwraps mapped IPv4,
  shares each IPv6/64 and trusts forwarded headers only under `SELAHCUE_TRUSTED_PROXY_COUNT`.
  Hashing does not change those groups or fix an incorrect proxy count.

  Rotating `SECRET_KEY` changes all these IP keys at once, so their budgets reset once;
  the existing secret-keyed per-address mail budgets reset too. `SECRET_KEY_FALLBACKS`
  is not consulted for these identities. Fixed global counters, actor-digest counters and
  fixed/account failed-confirm trace allowances keep their existing keys and counts: they
  do not reset merely because the root key changed. Old counter entries retain their original
  expiry and are not migrated or cleared. The initial move from raw IP keys to this versioned
  format likewise starts fresh IP budgets once; legacy raw-IP keys expire on their existing
  TTLs. This change does not erase historical cache logs. The credential/session invalidation
  effects of root-key rotation described in section6 remain unchanged.
- **What a bad Redis costs a request.** The timeout applies to each Redis *command*, not to each
  budget. The configured Redis backend now spends one positive-window budget with one bounded
  EVAL (17tnw2b1wvf): three budgets on an accepted reset/resend request mean three budget
  round trips, both for first hits and existing counters. The former separate `EXISTS`
  network check is replaced by an expiry check inside the script. It accesses one validated,
  versioned cache key, creates new counters with expiry in the same write, retains existing
  fixed deadlines and repairs persistent counters without resetting their count. It uses no
  loops or script-cache loading/retry. Redis ACLs must permit EVAL and its fixed PTTL,
  SET, `EXPIRE` and `INCR` commands; a refused script follows the existing unavailable-store
  policy and reporting. Generic/local caches keep their existing cache API path.

  Connection setup is separate: the current client sends two `CLIENT SETINFO` commands and
  a `SELECT` on a fresh connection (three additional observed control round trips). Those
  handshake commands, and with a `rediss://` URL the TLS handshake itself, run under
  `CACHE_SOCKET_TIMEOUT`, not the connect timeout: redis-py applies the read timeout as soon
  as the TCP connect returns (checked against redis-py 6.4.0 with a listener that accepts and
  never speaks TLS: it gave up at the read timeout, not the connect timeout).
  - **Stalled** (accepts, never answers): the first network operation times out, preserving
    the existing unavailable-store/circuit and caller policies. At the default timeout this
    costs about 0.5 s per attempted budget before circuit suppression; a three-budget request
    may pay about 1.5 s while that worker's circuit is still closed. It may fail during setup
    before the budget script reaches Redis. No timed-out command is retried.
  - **Slow but answering** (every reply just under the timeout): the command-count bound
    implies up to about 0.5 s per budget or 1.5 s for three budgets, plus about 1.5 s if a new
    connection pays all three handshake replies. These are bounds from command counts and
    the configured timeout, not new latency measurements. The earlier pre-optimization
    multi-command latency samples do not describe this single-script path.

  A shared `/v1` throttle **denial** also reads the existing counter's PTTL on the primary
  to provide `Retry-After` (17tnw2b1wqc). That is one extra command under the same socket timeout:
  up to about 0.5 s more at the defaults if Redis becomes slow after the counter decision.
  Allowed and fail-open requests do not pay it. If this metadata read fails, the response remains
  429 with a full-window retry hint; no new key, counter write or retry is introduced.

  It is a ceiling, not a retry: a timed-out call is not repeated.
- **Allowed range.** Each variable must be from `0.05` to `10` seconds, inclusive; a blank value
  means the default. Anything else makes the API refuse to start, with an error naming the
  variable, even when `CACHE_URL` is unset. Each end of the range exists to stop a typo that
  would otherwise switch the protection off while the app starts and looks healthy:
  - Too small (`0.001`, `1e-9`): working calls start timing out and the limiter fails open for no
    fault of Redis's. `0` is not "no timeout" either: redis-py reads it as non-blocking, so every
    call fails at once. The floor is about twice the worst healthy sample above.
  - Too big: `1e10` or `1e308` is rejected by Python's socket layer on every call, so the limiter
    fails open forever with only the once-a-minute warning to show for it; `86400` is a 24-hour
    wait and `500` (milliseconds typed as seconds) holds a request for minutes. The ceiling is
    ten seconds because a three-budget route can spend nine commands, which at 10 s each is
    90 s for one request.
- **Supported timeout channels.** Set timeouts only through `CACHE_SOCKET_CONNECT_TIMEOUT`
  and `CACHE_SOCKET_TIMEOUT` above. The API refuses to start if `CACHE_URL` contains the query
  option `socket_connect_timeout` or `socket_timeout`, including percent-encoded option names,
  blank values and values inside the allowed range. Redis URL query options otherwise override
  the backend's validated settings, so even an in-range URL timeout is refused to keep one
  authoritative channel. Remove the option from the URL and set the corresponding environment
  variable instead. The error names the option and supported variables without echoing the URL,
  credentials or query value. A malformed URL that the parser cannot read also refuses startup
  with a fixed syntax diagnostic, suppressing the parser exception that can contain credentials.
  Other query options and well-formed URLs without timeout options retain their existing behavior;
  an unset `CACHE_URL` still selects the local memory cache.
- **Tuning.** Keep the defaults unless you have measured a reason not to. Raise a timeout only when
  the slowest healthy round trips you can measure on your own Redis (including, on `rediss://`, the
  TLS and handshake round trips of a reconnect, which all count against `CACHE_SOCKET_TIMEOUT`)
  come within a few times of 0.5 s; a managed or TLS Redis that needs it is likely to be well served
  by a value between `0.2` and `5`. Raising a timeout multiplies every figure above, so stay as low
  as the measurements allow, even with the circuit bypass, and keep the
  timeout times the commands a route spends (up to 9, rarely a few more, on a three-budget route;
  12 on a fresh connection) below any request timeout your host or proxy enforces. Size threads or
  workers for arrival rate times the added latency.
- **API worker limits.** The API image starts two synchronous Gunicorn workers with 30-second
  worker and graceful shutdown timeouts. Each worker serves one request at a time. Keep downstream
  timeouts within the web and ingress budgets and size workers against measured latency and
  concurrency. Development Compose uses Django's `manage.py runserver`.
- **Alert on it.** Failing open is now quiet inside the app: the only in-app signal is one WARNING
  per worker per minute (`rate-limit store unavailable (TimeoutError)`, plus `limiter unavailable`
  when a mail send is skipped). This repo configures no `LOGGING`, and Sentry (§6e, when
  `SENTRY_DSN` is set) turns WARNING lines into breadcrumbs on a later error, never into events
  of their own, so those lines reach only whatever collects your process output: page on them there. It is also visible from outside:
  during an outage signup and native bootstrap login refuse admission, while fail-open
  routes can continue past their shared limits.
- **The task broker has its own socket limits (17tnw2b2k4x).** The two broker timeout
  variables in the API environment table use the same inclusive 0.05–10 second validation as
  the cache, with 0.5 second defaults. They configure Kombu's Redis transport through the Python setting
  `CELERY_BROKER_TRANSPORT_OPTIONS` (not another environment variable);
  cache settings do not configure the broker. Set them using the explicit environment variables.
  Kombu does not accept socket-timeout or retry options in the Redis broker URL query; these
  unsupported query options cannot override the transport settings and publishing fails safely.
  Email publishing opens a dedicated connection and sets connection retries to zero and publish
  retries off. This avoids waiting for a pooled producer and bounds a completely silent broker
  to one read timeout after connecting, plus request/database/password work and scheduler jitter.
  Redis command retries on timeout are disabled. These email callers consume no task results,
  so each email publish sets `ignore_result=True`. This prevents Celery from subscribing to the
  independent `CELERY_RESULT_BACKEND` before sending: broker socket limits do not configure that
  result client's socket limits. Email task defaults, global result settings, worker reconnect
  and unrelated task-publisher retry/result policies are unchanged. The per-message result flag
  applies only to emails submitted through this sender.
- **A socket timeout is per command, not a request deadline.** An answering-but-slow broker can
  perform several bounded reads (authentication, CLIENT SETINFO, SELECT, PING, queue declaration,
  and publish); TLS handshakes use the read timeout. DNS resolution is controlled by the host's
  resolver, not these socket limits. Keep those cumulative costs below the host/proxy request
  budget. There is still no application-server request deadline in this repository.
- **A failed publish has an unknown delivery outcome.** A lost response can follow a successful
  enqueue. The sender does not automatically retry, does not return broker errors or account
  existence to callers, and logs only the fixed task name and exception type, at most once per
  process per minute. Alert on `email delivery unconfirmed`. The existing accepted response
  confirms processing, not email delivery; the request acknowledgements explain checking the
  inbox and requesting another link if nothing arrives. Account and token commits remain intact,
  so a user can use the existing resend/reset flows. Do not infer guaranteed delivery from an
  accepted request or silently replay uncertain publishes. The reset timing-floor follow-up
  remains separate: finite broker waits alone do not equalise registered/unknown response times.


### The failed password-reset confirm trace (86ak5r2pt)

A failed `confirmPasswordReset` past the source throttle can write an audit row
(`customer_user.password_reset_confirm_failed`, result DENIED). The row carries the outcome,
a random attempt ID, the account ID if known and a keyed daily source pseudonym.

- Anonymous failures share `SELAHCUE_THROTTLE_RESET_CONFIRM_TRACE` (1000 per hour). In a cache
  outage each worker uses `SELAHCUE_RESET_CONFIRM_TRACE_DEGRADED_CEILING` (200 per hour).
- Named failures first spend `SELAHCUE_THROTTLE_RESET_CONFIRM_TRACE_NAMED` (6000 per hour across
  workers), then `SELAHCUE_THROTTLE_RESET_CONFIRM_TRACE_ACCOUNT` (60 per account per hour).
  An account-level refusal consumes aggregate credit. This order bounds account-key creation.
- A failed cache claim switches the remaining checks to local accounting. Each worker first
  spends `SELAHCUE_RESET_CONFIRM_TRACE_NAMED_DEGRADED_CEILING` (600 per hour), then
  `SELAHCUE_RESET_CONFIRM_TRACE_ACCOUNT_DEGRADED_CEILING` (30 per account per hour).
  The local table holds 1024 account windows and reclaims expired entries. While full, it
  preserves each incumbent's count. Untracked accounts also need credit from the shared
  200-per-hour outage ceiling used for anonymous rows. An exhausted incumbent skips its row.
  Local windows start independently, reset on worker restart and add capacity per worker
  during outages. A switch between Redis and local accounting can spend both allowances.
- Allowance is charged before the audit insert. A failed insert still consumes credit.
  `could not write the audit row` counts lost writes. `skipped N audit row(s)` counts
  suppressed writes and lists up to 20 affected account IDs. Each worker emits a first
  report immediately, then flushes on the next event after a minute. Alert on
  `named_aggregate_cap_hit` in the skip summary. It marks any aggregate refusal in that
  interval, even if an account-level refusal was reported as the first reason. The caller
  receives the normal reset response and retains the usual token retry semantics.

To find the rows from a known address: `python manage.py failed_reset_confirms --ip <address>
[--date YYYY-MM-DD]`. It prints account ids, so **do not run it in CI or put its output in a log
that is kept**. A pseudonymised address is still personal data. Rotating `SECRET_KEY` makes older
rows unfindable by address (the pseudonym is recomputed from the current key only;
`SECRET_KEY_FALLBACKS` is not consulted); the rows stay until retention removes them
(17tnw2b9dp1).

---

## 6c. Ops requirements — Django behind a TLS-terminating proxy

In production TLS ends at the edge and Django receives plain HTTP. Django is not told otherwise
unless you tell it, and when it is not told, two things fail without any error at boot:

- **Browser account and admin mutations are refused with 403.** A browser served over TLS sends
  `Origin: https://<host>`; Django's CSRF check compares that with `http://<host>` (because
  `request.is_secure()` is false) and refuses it, even with a valid `csrftoken` cookie and
  `X-CSRFToken` header. Sign-in, sign-up and every other `/graphql/account` mutation break for
  every real browser. (17tnw2b1wtr)
- **HSTS is never sent.** `SecurityMiddleware` emits `Strict-Transport-Security` only over a
  request it believes is secure, so `SECURE_HSTS_SECONDS` and its siblings do nothing.

`manage.py check` now warns about this (`selahcue_accounts.W002`) whenever `ENVIRONMENT` is not
`dev`, `DEBUG` is off and the flag below is off. It is a Warning, never an Error: a Django that
terminates TLS itself needs no proxy, and can silence it with
`SILENCED_SYSTEM_CHECKS = ['selahcue_accounts.W002']`.

The fix is two environment variables on the API host:

| Variable | Default | Production |
|----------|---------|-----------|
| `SELAHCUE_TRUST_FORWARDED_PROTO` | `0` (off) | `1` **only if** every route to Django goes through a proxy that overwrites `X-Forwarded-Proto`. See below |
| `DJANGO_CSRF_TRUSTED_ORIGINS` | empty | Only when the browser's `Origin` differs from `<scheme>://<Host header>`. See below |

**Accepted spellings of `SELAHCUE_TRUST_FORWARDED_PROTO`.** On: `1`, `true`, `yes`, `on`, in any
letter case and with surrounding whitespace ignored. Anything else is off, including unset,
empty, `0`, `false`, `off`, `no` and near-misses such as `y`, `t`, `enabled` or `2`. A typo
therefore fails closed: you keep the original 403 rather than silently trusting a header.

**`DJANGO_CSRF_TRUSTED_ORIGINS` entries are exact origins.** Separate entries with a comma or any
whitespace (space, tab, newline); empty entries are ignored and duplicates are merged. Each entry
must be `https://host` or `https://host:port`: no `*` or wildcard subdomain, no path, no query,
no credentials, and no trailing slash (one is forgiven and removed, since a browser's `Origin`
never has a path). The host is lowercased. `http://` is accepted only when `DEBUG` is on. The
API also refuses, at boot, entries that no browser `Origin` can ever equal, so they cannot sit
there silently never matching: the default port (`:443` on https, `:80` on http; write the origin
without it), port `0`, a backslash anywhere, and a non-ASCII host (use the punycode `xn--` form,
which is what a browser sends). A host with a leading dot (`https://.example.com`), a trailing dot
or an empty label (`a..b`) is refused too: Django reads a leading-dot host as "this domain and
every subdomain", so it would behave as the wildcard the previous rule forbids. A bad entry makes
the API refuse to boot with an error naming the variable and the entry (a pasted
`https://user:secret@host` is shown as `https://***@host`, never with the password), so a typo
cannot silently weaken or disable the check. The only intended value is the SPA's own public
origin; every entry is a cross-origin trust grant.

`SELAHCUE_TRUST_FORWARDED_PROTO=1` sets Django's `SECURE_PROXY_SSL_HEADER` to
`("HTTP_X_FORWARDED_PROTO", "https")`. Django then reads the header like this: it takes the
**first** comma-separated element, strips surrounding whitespace, and compares it to `https`
**case-sensitively**. So `https`, ` https ` and `https, http` count as secure; `HTTPS`, `http`,
`http, https`, an empty value, any other junk and an absent header all leave the request insecure.
That first-element rule is why rule 1 below matters: a proxy that *appends* to the header instead
of replacing it lets the client's own first value win.

### Why it is off by default

`X-Forwarded-Proto` is an ordinary request header. If a client can reach Django without passing
through a proxy that **replaces** the header, it can send `https` itself and be believed: Django
would treat a plain-HTTP request as secure (HSTS, the CSRF origin comparison and secure-redirect
logic all read it). So the app never assumes a proxy exists. It is a separate switch from
`SELAHCUE_TRUSTED_PROXY_COUNT` (§6b) on purpose: that one decides how many `X-Forwarded-For`
entries to believe for rate limiting, this one decides whether to believe a different header, and
turning on the first must not quietly decide the second. Local development leaves it off.
Production Compose explicitly enables it for the single trusted Traefik hop.

### What the proxy must do before you turn it on

1. **Overwrite `X-Forwarded-Proto` at the edge.** In production Compose, Traefik routes both the
   API hostname and the website's `/graphql/*` straight to Django. Website pages go to nginx.
   Confirm the edge sets the scheme and controls forwarded client addresses on each Django route.
2. **Make the proxy the only public path.** Keep Django and any intermediate nginx GraphQL proxy
   on private networks. Leave every Coolify Domains field empty so Compose's guarded routes are
   the ones used. Confirm the staff graph returns 404 on both public origins.
3. **Forward the public Host.** Keep `DJANGO_CSRF_TRUSTED_ORIGINS` empty when the browser's HTTPS
   Origin matches the forwarded Host. If an alternate proxy changes the Host or drops a
   non-default port, configure the exact trusted browser origins.
4. **Check trusted depth on every path.** Compose sets `SELAHCUE_TRUSTED_PROXY_COUNT=1`
   because both Django routes go directly through Traefik. This count is process-wide. In the
   alternate nginx GraphQL layout, nginx sets `X-Forwarded-Proto` from the trusted edge and
   appends a hop to the client IP chain. If that route and the direct native route share Django,
   use trusted ingress to normalise both forwarded chains to the same verified depth. If they
   require different depths, route them to separate API services and set the correct count for
   each service. Verify the effective client IP and forwarded scheme on each route. Trust
   forwarded headers only from verified upstream addresses and keep direct access to the origin
   closed. Keep Traefik's `forwardedHeaders.insecure` off.

### HSTS ramp-up

Django emits HSTS when it recognises the request as secure. The production Compose starts with a
five-minute, host-only policy. Set the ramp-up values explicitly in other deployment layouts
before enabling forwarded HTTPS trust.

1. Verify both public HTTPS routes and confirm every subdomain in scope serves valid HTTPS before
   enabling `includeSubDomains`.
2. Start with `SECURE_HSTS_SECONDS=300`, `SECURE_HSTS_INCLUDE_SUBDOMAINS=0` and
   `SECURE_HSTS_PRELOAD=0`. Watch for breakage, then increase the duration in steps up to
   `31536000` seconds.
3. Enable `SECURE_HSTS_INCLUDE_SUBDOMAINS` only once step 1 is true for every subdomain, and
   `SECURE_HSTS_PRELOAD` on only when you have decided, on purpose, to submit the domain to the
   browser preload list. Removal from that list takes months.
4. **Rollback.** Turning the flag off, or setting `SECURE_HSTS_SECONDS=0`, only makes Django stop
   *sending* the header. It does not send `max-age=0`, so browsers that already cached a policy keep
   enforcing it until its `max-age` runs out. The in-app way to shorten what browsers hold is to
   deploy `SECURE_HSTS_SECONDS=1` together with `SECURE_HSTS_INCLUDE_SUBDOMAINS=0` and
   `SECURE_HSTS_PRELOAD=0`: every returning browser replaces its stored policy with a one-second,
   host-only one on its next API response over HTTPS. Django sends this header on API responses;
   the SPA requests `/graphql/csrf` lazily, so visitors who only browse pages may retain the old
   policy. Serve the shorter policy at the TLS edge for coverage of those page responses too.
   Leave it in place for as long as the old `max-age` (so returning visitors pick it up), and
   only then turn the flag off. A true
   `Strict-Transport-Security: max-age=0` must be served by the edge. Starting small (step 2) is
   what keeps this recoverable; a policy already on the preload list cannot be rolled back this way.

### Origin and Referer

Exercise the browser's matching HTTPS Origin, CSRF cookie and header on an actual
`/graphql/account` mutation. For secure requests without Origin, Django can fall back to
Referer. The alternate nginx GraphQL proxy suppresses Referer, so scripts using that
route need an explicit `Origin: https://<host>` with the CSRF cookie and header. In the
primary Compose layout, verify how Traefik handles Referer on the direct routes and excludes
token-bearing values from edge logs. The native `/v1` device and session routes are CSRF-exempt.

### Verify after deploying

- `curl -si https://<host>/graphql/csrf` shows `Strict-Transport-Security` (with the values you
  chose in the HSTS section above).
- Sign in from a browser: the `/graphql/account` POST returns 200, not 403.
- Django: `curl -si http://<django-internal-host>:8000/graphql/csrf -H 'X-Forwarded-Proto: https'`
  from outside the proxy is **unreachable** (rule 2). If it answers, the flag is unsafe in that
  environment until that is fixed.
- In the alternate layout, the marketing nginx container: `curl -si http://<marketing-container-or-host-port>/graphql/csrf
  -H 'X-Forwarded-Proto: https'` from outside the edge must be unreachable, or must not return
  `Strict-Transport-Security`. If it answers as secure, anyone who can reach the container can
  claim https.
- For the alternate layout, optionally rehearse the nginx map without the stack: run the image with `nginx -t` against
  `implementation/marketing/nginx.conf`, and a server that echoes `$selahcue_client_proto`, then
  send no header, `https`, `http` and a junk value; expect `http`, `https`, `http`, `http`. The
  map's shape and those outcomes are also pinned by `tests/test_nginx_forwarded_proto.py` in the API
  suite.

Verify the edge and nginx log rules independently on `/verify` and `/reset` using synthetic
tokens. nginx's safe logger does not control Traefik's logs. Include the CSRF-exempt
`POST /v1/sessions`, `POST /v1/activations:bound-with-session` and
`POST /v1/activations:with-session` in the edge checks.

---

## 6d. Database migrations — deploy order (Platform API)

The production Compose runs its one-off migration from the release image before
starting the new API, worker and beat. Verify the migration plan and record the actual
frontier using the order in the
[Coolify runbook](../../DEPLOYMENT.md#deploy-and-verify-the-platform).

Most migrations only add things and can run beside the running release. A **column drop cannot**.
The first one is `selahcue_accounts` 0004, which removes `CustomerOrg.device_limit`
(ClickUp 86ak5mn0m). Measured on Postgres 16.2 with 10,002 organisations and 32,000 keys:

- The `ALTER` takes an `ACCESS EXCLUSIVE` lock for about 3 ms and rewrites nothing.
- The **previous** release cannot run against the migrated schema: every organisation read
  fails (`column selahcue_accounts_customerorg.device_limit does not exist`), including the join
  device activation uses, and so does creating an organisation.
- The **new** release cannot create an organisation against the old schema (the column is
  `NOT NULL` with no database default), so the new code must not run before the migration.
- The `ALTER` waits for any open transaction that touched the table, and while it waits every
  ordinary query on that table queues behind it. An idle reader holding the table for 3 s held
  up organisation traffic for 2.67 s.

**Deploy a release that drops a column, in this order:**

1. Stop the old instances.
2. Migrate, with a short lock timeout so a long reader cannot queue all organisation traffic:
   `PGOPTIONS='-c lock_timeout=5000' python manage.py migrate` (5 s; if it times out, nothing was
   changed, so find the long reader and run it again).
3. Start the new release.

**Roll back** the same migration by migrating down **before** starting the old image:
`PGOPTIONS='-c lock_timeout=5000' python manage.py migrate selahcue_accounts 0003`. This puts the
column back (about 12 ms) with the value 1 for every organisation; the old release only displays
it in the admin console, and activation never read it. Only then start the old image.

**If the API ever runs more than one instance at once during a deploy** (a rolling or blue/green
release), a column drop must be split into two releases: the first makes the column nullable (or
gives it a database default) and stops reading it, the second drops it. Delaying the drop alone
does not work, because of the `NOT NULL` point above.

---

## 6e. Error reporting (Sentry) — Platform API and desktop app

ClickUp 17tnw2bme8h. Crash and error reporting goes to Sentry from two places: the Platform API
(the `sentry-sdk` Python package) and the desktop app (a Rust panic hook plus the existing
crash-loop journal, sent by the operator console). **Both are off unless a DSN is configured**,
and both scrub personal data before anything leaves the machine. Performance tracing is off in
both: errors and crashes only.

**Desktop crash reporting is opt-in and off by default** (ADR-0011, Observability: off-device
diagnostics are "opt-in only, default-off, disclosed"; threat model T19). Nothing is collected or
sent from a church's computer until someone turns **Send crash reports** on in Settings →
Security, and that choice is saved. The API side is server-side operational monitoring of our own
service, gated only by the DSN; ADR-0011 is scoped to the desktop app's Rust core and does not
address server-side error monitoring.

### Settings

| Where | Setting | Default | Effect |
|-------|---------|---------|--------|
| API runtime env | `SENTRY_DSN` | empty | Empty = off: `sentry_sdk` is never imported, no client, no network. Set in staging/prod only. |
| API runtime env | `SENTRY_ENVIRONMENT` | the `ENVIRONMENT` value | Environment tag on every API event. |
| API runtime env | `SENTRY_RELEASE` | `selahcue-api@<package version>` | Release tag on every API event. |
| Desktop **build** env | `SELAHCUE_SENTRY_DSN` | unset | Baked into the operator at compile time (`option_env!`). Unset = the build can never send. Debug builds never send even when it is set. |
| Desktop operator settings | **Send crash reports** (Settings → Security) | **Off** (opt-in, ADR-0011) | The user's opt-in; the choice is saved. Until it is on, nothing is collected or sent. Read again before every send; turning it off also deletes reports waiting to be sent. |

Production Compose (`implementation/docker-compose.prod.yml` and `docker-compose.prod-external-db.yml`) passes the three API variables
through `x-api-env`, each defaulting to empty. The DSN is a project key, not a password, but
never commit one (anyone holding it can file events into the project).

**Desktop installers require the DSN.** `scripts/crash_report_dsn.py` stops an installer build
when `SELAHCUE_SENTRY_DSN` is missing or is not the `selahcue-desktop` project's DSN, and checks
that the built operator contains it. Moving to another Sentry project means changing that script in
a reviewed pull request.
The Windows and Ubuntu workflows read it from the GitHub Actions **repository variable**
`SELAHCUE_SENTRY_DSN`. For the macOS DMG, export it in the shell that runs
`scripts/build_macos_installer.py`. The value can be extracted from any installer and appears in
those workflows' logs, so treat the desktop DSN as public: if someone abuses it, rate-limit or
rotate it in Sentry. A new DSN reaches only builds made after the change.

**Sentry project settings to turn on** (defence in depth, owner action): *Prevent Storing of IP
Addresses*, *Data Scrubber* and *Use Default Scrubbers* on both projects, and pick the data region
(EU or US) deliberately: it decides where reports are stored for the privacy policy.

### What crash reports contain

This is the list the privacy policy cites (`docs/legal/PRIVACY-POLICY-PLATFORM-DRAFT.md` §3.12).
The code that enforces it is `implementation/api/selahcue_api/error_reporting.py` (API) and
`implementation/desktop/crates/selahcue-crash/src/lib.rs` (desktop); change all three together.

Both scrubbers work by rule on text a program wrote, so they are **designed to remove** personal
data, not guaranteed to: an error message can still carry a fragment of the text the program was
handling when it failed (for example a word from a file name or a slide that matched no rule).

**Platform API error reports contain:** the error type and message; the stack trace (for each
frame: the function, module, file path inside the server image, line number, and a few source
lines around it, for our own server code and for the open-source libraries it uses); the HTTP
method and the URL path **without** its query string; the `Accept`, `Content-Length`,
`Content-Type` and `Host` request headers; the environment and release tags; the server runtime
(Python and Django versions, operating system). Messages from the request's earlier log lines and
HTTP calls may ride along as breadcrumbs, scrubbed the same way.

**Removed before sending (API):** the signed-in user (id, email, username), the client IP address,
request bodies (passwords, sermon text, anything posted), cookies and session tokens, the
`Authorization` header and every other request header not listed above (including
`X-Forwarded-For`, `User-Agent` and the `X-SelahCue-*` headers), URL query strings and fragments
(reset and verification tokens), the server host name, local variables in stack frames,
background-task arguments and command-line arguments. In any text that remains (an error message,
a log line, a breadcrumb), these are replaced by a marker: anything after a `?` that is attached to
the word before it (`?[Filtered]`), a bare `name=value&name=value` string and a single
`token=`/`password=`/`key=`-style value (`[Filtered]`), email addresses (`[email]`), and IPv4 and
IPv6 addresses (`[ip]`).

**Desktop crash reports contain only:** what kind of crash it was (a panic, or a crash loop of N
unstable launches in a minute); which process crashed (operator console or output window); the
scrubbed panic message, shortened to 512 characters; the stack, as function names and, where the
build carries debug information, the source **file name** (never its folder) and line number; the
operating system family (`windows`, `macos`, `linux`) and CPU architecture; the app version; the
time of the crash.

**Removed from a desktop panic message before it is even written to disk:** double-quoted text and
backticked text (how Rust prints a string value, so a song line, verse, plan item or transcript in
an error is removed whole; std's own backticked code names such as `` `Result::unwrap()` `` are
kept), file and folder paths including ones with spaces (from the start of the path to the end of
the line or the next `)`, `,` or `;`; a Rust source location keeps only its file name and line), the
user's home folder, user name and computer name (ignoring case, including non-ASCII names; the
computer name is read from the operating system), email addresses, `Bearer` tokens, IPv4 and IPv6
addresses with or without a port, and long lists of numbers (a byte dump, which is text in
disguise).

**Never added to a desktop report:** file contents, the user's account or licence details, and any
install or device identifier: the only per-install id the app has is the licensing fingerprint,
which is linked to the church account, so it is deliberately not sent. Sentry sees the network
address the report is sent from; the projects must have *Prevent Storing of IP Addresses* on.

**When desktop reports are collected and sent: only after the user opts in.** Crash reports are
off by default. With no choice made, or after turning them off, a crash captures and writes
nothing and nothing is sent. After the user turns **Send crash reports** on in Settings → Security
(the choice is saved), a crash is written to a small local folder (`crash-reports` in the app data
directory; at most 8 reports of at most 32 KiB each, extra ones are dropped) and sent the next time
the operator console starts, only if the build has a DSN, is a release build, and the user is still
opted in at that moment, and at most 5 a day (counted in `crash-reports-sent` next to the consent
file; reports over the limit are dropped). Turning **Send crash reports** off deletes any waiting
reports.

**Known limits** (accepted for the beta): a report is deleted from disk as it is picked up for
sending, and a failed send is not retried, so a crash during a network outage is lost. The
desktop envelope is posted with `Content-Type: application/json` (the shared HTTPS client has no
other content type); Sentry's envelope endpoint is expected to accept it, which the staging check
below confirms. Scrubbing is by rule, as said above.

**Marketing website error reports (browser).** Off unless `MARKETING_SENTRY_DSN` is set when the
website image is **built** (compose passes it as the `VITE_SENTRY_DSN` build argument; a browser
DSN ships inside the bundle, so it is public by design, and still never committed). Off means the
SDK chunk is never downloaded and nothing is sent. On, the page reports uncaught errors and
unhandled promise rejections only: no tracing, no Session Replay, no logs, and no per-page-view
session pings (the SDK's default session integration is removed; a visitor who hits no error
contacts Sentry not at all). A report contains the
error type and message, the stack (minified function and file names, line and column), the page
path **without** query string or fragment, the browser and operating system family, and the
environment (`production`) and release (`RELEASE_TAG`) tags. Removed before sending (`src/lib/errorScrub.ts`):
the user, cookies, request bodies and every request header except `Accept` and `User-Agent`,
URL queries and fragments (the `?token=` on `/verify` and `/reset`), typed-input breadcrumbs, and
in any remaining text email addresses, anything after an attached `?` and `name=value` credential pairs (`token=`, `access_token=`, `password=`); a `#fragment` is removed from URL fields, not from prose. `nginx.conf`
allows the Sentry ingest host in `connect-src` for this and nothing else.

**Release gate (owner/legal): do not set `MARKETING_SENTRY_DSN` until the privacy policy says so.**
Website error reports go to Sentry (a US processor) with no opt-in step. Before a DSN is set,
`docs/legal/PRIVACY-POLICY-PLATFORM-DRAFT.md` sections 1, 3.5, 3.12, 4.3 and 6.1 and the published
privacy page must name website error reports, what they contain and the legal basis; today they
name Sentry only for the API and opt-in desktop reports and show Google Fonts as the only third
party the browser contacts. The DSN must also belong to the Sentry org whose ingest host
`nginx.conf` allows (`o439349.ingest.us.sentry.io`), or the browser's CSP silently blocks every
report. Merging the code sends nothing: with the DSN empty the SDK is never loaded.

### Verify on staging

1. Set `SENTRY_DSN` to the staging project's DSN (and `ENVIRONMENT=staging`) in Coolify, and
   redeploy. This prints `True`:

   ```sh
   docker compose exec api python -c "import django; django.setup(); from django.conf import settings; print(settings.SENTRY_ENABLED)"
   ```

2. Trigger a test event without involving a user. The message is fixed; the API's test suite
   checks that it scrubs to the result in step 3 (`tests/test_error_reporting.py`):

   ```sh
   docker compose exec api python -c "import django; django.setup(); import sentry_sdk; sentry_sdk.capture_message('staging sentry check reset?token=abc for a@b.example from 203.0.113.9'); sentry_sdk.flush()"
   ```

3. In Sentry, open the event: environment `staging`, release `selahcue-api@...`, and the message
   reads exactly:

   ```text
   staging sentry check reset?[Filtered] for [email] from [ip]
   ```

   If any of the three values appears unscrubbed, unset `SENTRY_DSN` and redeploy before
   investigating.
4. Unset `SENTRY_DSN`, redeploy, and confirm step 1 prints `False`.

Desktop: build the operator in release mode with `SELAHCUE_SENTRY_DSN` set to the staging
project. Launch it once and confirm **Send crash reports** in Settings → Security is off; force a
panic in a scratch build and confirm nothing arrives. Turn **Send crash reports** on, force a
panic, relaunch, and check that the event arrives (this also confirms Sentry accepts the
`application/json` envelope) with no path, user name, computer name or quoted text in it. Then turn
**Send crash reports** off, repeat, and confirm nothing arrives.

---
### Mobile controller error reports (opt-in)

Same rule as the desktop app: **off by default, opt-in only** (ADR-0011). Three gates must all be
open before anything leaves the phone: the build was compiled with a DSN
(`flutter build ... --dart-define=SENTRY_DSN=<dsn>`, optionally `--dart-define=SENTRY_RELEASE=<tag>`;
without it the SDK is never started and the toggle is hidden), the person turned **Send crash
reports** on in Config → PREFERENCES (saved; turning it off stops the client, even if it was still
starting), and it is a release build (debug and profile builds never send, and do not show the
toggle). The mobile build's DSN is an owner-held build value like the desktop's.

**Dart-side errors only.** An uncaught Flutter or Dart error is reported with its type, scrubbed
message, stack, operating system and app version. No tracing, no Session Replay, no screenshots,
no view hierarchy, no user, no request, no breadcrumb data, and **no release-health sessions**.
The Sentry **native layer is switched off** (native crash handler including Android's NDK handler
via the manifest, ANR, iOS app-hang and watchdog reports, native breadcrumbs, session tracking): it builds events that bypass the scrubber and, on
Android, stamps a per-install user id. The consequence is that an operating-system level native
crash is **not reported** in this version; enabling it needs a device-verified scrubbing path first.

Removed before sending (`lib/models/error_reporting.dart`): the user, request, server name, extra
data, the Flutter framework's free-text error context, breadcrumb data, and in any remaining text
(message, exception, tags, mechanism data, breadcrumb messages) the pairing invite
(`selahcue://...` with its one-time token), IPv4 and IPv6 addresses including compressed forms (the
operator's LAN address), mDNS service names (they carry the church name), `.local` host names,
`Bearer` and `Basic` credentials, email addresses, URL queries and any 32+ character
credential-like string that contains a digit. The iOS privacy manifest declares *Crash Data*, not
linked, not tracking.

**Release gate (owner/legal): do not ship a build with a DSN until the mobile privacy documents
match.** `docs/legal/PRIVACY.md` states that no crash reporting exists and says itself that
sections 1 and 3 and the store forms must change before such a build ships; the store crosswalk
("Data Not Collected") and the platform policy draft (sections 3.12 and 6.1) must say that opted-in
error reports go to Sentry. Merging the code sends nothing: without a compiled-in DSN the SDK is
never started. Project settings to turn on for `selahcue-mobile`: *Prevent Storing of IP
Addresses* and *Data Scrubber*.

## 7. What must never be committed

- The `.p12` certificate, its password, or any exported private key.
- App-specific passwords and App Store Connect `.p8` keys.
- `SECRET_KEY`, `SQL_PASSWORD`, or any production database credentials.
- Keep the locally staged macOS SDK out of source control. Follow the build input and
  redistribution instructions in §2.

If a signing credential leaks, revoke the certificate at
[developer.apple.com](https://developer.apple.com/account/resources/certificates/list) immediately —
anything signed with it is attributed to you.


### API dependency installation (17tnw2az0kw)

The API Docker image installs the committed `implementation/api/uv.lock` with pinned uv0.13.4.
The dependency layer is wheel-only and includes the explicit locked setuptools build group; after
copying source, the final editable application build runs offline without build isolation.
`/opt/venv/bin` is on PATH, outside the compose source bind mount, so API and Celery imports work
from another working directory. Startup performs no dependency download. Do not add a pip install,
floating psycopg range or isolated build command to deployment/startup scripts. See the API README
for deliberate bootstrap, targeted updates, rollback and post-merge dependency graph verification.
