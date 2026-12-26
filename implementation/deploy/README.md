# Production deploy on Coolify (Docker Compose)

The platform is one Coolify resource, deployed with Coolify's **Docker Compose** build pack. There
are two files, identical apart from the database, and a test keeps them that way:

- **Production:** `implementation/docker-compose.prod-external-db.yml`, with an
  [external PostgreSQL server](#external-postgresql) and no `db` service.
- **Staging:** `implementation/docker-compose.prod.yml`, with its own `db` service.

| Service | Image | Role |
|---|---|---|
| `api` | API image | Gunicorn on :8000 (default image command) |
| `worker` | API image | Celery maintenance worker on `celery`, concurrency two. Sends account mail. |
| `beat` | API image | Celery beat in the maintenance role. Run exactly one. |
| `migrate` | API image | One-off `manage.py migrate`. The app processes wait for it to succeed |
| `website` | marketing image | nginx serving the SPA on :80 |
| `db` (staging only) | `postgres:16-alpine` | PostgreSQL, volume `selahcue-pgdata` |
| `redis` | `redis:7-alpine` | Password-protected, cache in DB 1, broker/results in DB 2, AOF on volume `selahcue-redisdata` |

No service publishes a host port. Coolify's Traefik proxy reaches `api` and `website` over the
resource network. The API image processes run as `nobody`, with a read-only root filesystem,
every capability dropped and a writable `/tmp` only.

Everything in the Coolify runbook [`../../DEPLOYMENT.md`](../../DEPLOYMENT.md) still applies:
release prerequisites, entitlement key handling, acceptance, backups and rollback. This file
covers how this compose file maps onto that runbook.

## Routing lives in the compose file

Traefik labels on `api` and `website` define every router. **Leave each service's Domains field
empty in Coolify.** A domain set there makes Coolify generate a second router for the same
service, and that router has none of the rules below.

**Turn off "Escape special characters in labels"** (the resource's Advanced settings) before
the first deploy. Coolify enables it by default, and it escapes every `$` in the labels, so
Traefik receives the rules with the placeholders unfilled, for example
``Host(`${WEBSITE_DOMAIN:?set WEBSITE_DOMAIN}`)``. No request matches such a rule, so every
request gets Coolify's catch-all "No available server" page over Traefik's self-signed
certificate. The proxy log (`docker logs coolify-proxy`) shows Let's Encrypt refusing to issue a
certificate for `${api_domain:?set api_domain}`. Staging hit exactly this on 2026-12-25. After
changing the setting, redeploy so the labels are written again.

| Request | Goes to | Why |
|---|---|---|
| `https://API_DOMAIN/*` | `api:8000` | Native client and API traffic |
| `https://WEBSITE_DOMAIN/graphql/*` | `api:8000` directly | Same origin for the SPA, and one hop, like native traffic |
| `https://WEBSITE_DOMAIN/*` | `website:80` | The SPA |
| `/graphql/admin*` on either domain | rewritten to an unrouted path (Django 404) | Production staff auth does not exist yet |
| `http://` on either domain | 301 to `https://` | |

The API, website and website GraphQL routers strip the four `X-SelahCue-*` identity headers
the API reads (`Actor-Id`, `Actor-Kind`, `Org-Id`, `Staff-Permissions`). The dedicated staff
router rewrites the request to the unrouted path. If the API ever reads a new identity header,
add it to the `selahcue-strip-identity` middleware.

Both public Django routes use one Traefik hop, so Compose fixes
`SELAHCUE_TRUSTED_PROXY_COUNT=1` and `SELAHCUE_TRUST_FORWARDED_PROTO=1`. That holds because
Traefik replaces a client's `X-Forwarded-For`/`-Proto` unless its entrypoint trusts that client.
The trusted count applies to the entire Django process. If Cloudflare, a load balancer or the
alternate nginx route produces different trusted depths, normalise the chains at trusted ingress
or use separate API services with their own correct count. Verify forwarded headers and effective
client IP on both routes. [Proxy trust](../../docs/ops/DEPLOYMENT.md#6c-ops-requirements--django-behind-a-tls-terminating-proxy)

Compose passes the signup and named reset-trace hourly limits to the API image. Signup needs a healthy Redis cache. Restore the previous limits and recreate the API workers to roll back a tuning change. [Defaults and outage behavior](../../docs/ops/DEPLOYMENT.md#signup-admission)

The labels require Traefik entrypoints named `http` and `https` and a certificate resolver
named `letsencrypt`. Check the server's proxy configuration (Servers, then Proxy) before the
first deploy. Verify that the configured labels match. Start a new resource's HSTS at the
template values `300/0/0`. For the initial HSTS rollout, follow the
[HSTS ramp-up](../../docs/ops/DEPLOYMENT.md#6c-ops-requirements--django-behind-a-tls-terminating-proxy)
after verifying both HTTPS routes. Retain the approved policy on existing resources.

## First deploy

1. Point DNS for both domains at the production Coolify server.
2. Create a resource from the repository with build pack **Docker Compose**, base directory
   `/implementation` and compose location `/docker-compose.prod-external-db.yml` for production, or
   `/docker-compose.prod.yml` for a stack with its own database. Keep the selected branch
   free of pushes during setup. Set **Advanced → Deployment → Auto deploy → Manual deployments
   only** and confirm no automated workflow or integration uses the authenticated Deploy Webhook
   for this resource. Coolify builds `api` from `implementation/api` and `website` from the
   repository root. [Manual deployment control](../../DEPLOYMENT.md#manual-deployment-control)
3. Import [`production.env.example`](production.env.example) in Developer view only for a new
   resource with an empty variable list. In an existing or pre-populated resource, edit only
   the intended entries in Normal view and preserve the selected image references, database
   identity, HSTS and other overrides. Use Normal view for locked entries.
   Before the first build, set `SECRET_KEY`, `SELAHCUE_ENTITLEMENT_SIGNING_KEY`, `SQL_PASSWORD`,
   `REDIS_PASSWORD` and `MAIL_PASSWORD` to **Not available during build** and **Available in
   the container**. Verify their saved scopes by name without recording values, then lock any
   unlocked secret. Give `SQL_HOST`, `SQL_PORT`, `SQL_DATABASE` and `SQL_USER` the same runtime-only scope when they
   point at an external database, and keep the real host out of the repository and tickets.
   Compose inputs marked `:?` stop the deploy when empty. Use the
   [runtime environment procedure](../../DEPLOYMENT.md#runtime-environment) and
   [matching entitlement seed](../../DEPLOYMENT.md#entitlement-signing-key).
4. Leave every Domains field empty. Apply the edge controls below and review the migration plan.
   Rehearse [scheduled work](../../DEPLOYMENT.md#scheduled-work) in bounded isolated staging.
   Check the selected source ref against the recorded release commit, then have the owner
   select **Deploy** in Coolify.
5. Verify the deployed commit and image digests. Run the
   [platform checks](../../DEPLOYMENT.md#deploy-and-verify-the-platform) from the runtime
   containers and the `curl` checks from outside. Complete the
   [Free journey](../../DEPLOYMENT.md#free-account-and-activation-acceptance), including actual
   delivered email and native activation.

## External PostgreSQL

`docker-compose.prod-external-db.yml` reads `SQL_HOST`, `SQL_PORT`, `SQL_DATABASE`, `SQL_USER` and
`SQL_PASSWORD` from Coolify. An empty one stops the deploy. PostgreSQL 15 or later is required;
the test suite runs on 16. Use the server's direct port. A transaction-mode pooler refuses the migration's `PGOPTIONS`.

**Encryption.** Every API process sets `PGSSLMODE=require` and `PGCHANNELBINDING=require`. A server
without TLS is refused, and the login is tied to the server's certificate, so someone who intercepts
the connection cannot collect the password. The server must use SCRAM passwords (not MD5) and
end TLS itself: a proxy or pooler that ends TLS in front of it is refused. Allow only the production
server's address in the database firewall, and prefer a private network. Do not run this over the
public internet without certificate verification (`verify-full`), which needs the provider's CA
certificate mounted in the containers and is not set up here.

**A login for this database only.** [`create-external-database.sql`](create-external-database.sql)
creates one role and one database, both named `selahcue_prod`, and changes no other role or database.
Run it as the server's admin, as a file. Do not paste it into a `psql` prompt: there, an error does
not stop the next command, which could then run in a different database. From `implementation/`:

```sh
PGSSLMODE=require PGCHANNELBINDING=require \
  psql -X -v ON_ERROR_STOP=1 -h HOST -p PORT -U ADMIN -d postgres -f deploy/create-external-database.sql
```

If the database is reachable only from its own server or the API server, copy the file there. On the
database server, use the local socket. Leave out the two `PG...` settings, which would refuse it:

```sh
sudo -u postgres psql -X -v ON_ERROR_STOP=1 -d postgres < create-external-database.sql
```

Over the network, the admin login must use a SCRAM password over TLS, or the command is refused
before anything changes. The script asks for the new role's password without showing it, and stops at the first error.

- If it stops because the role or database **already existed**, find out what they are first.
- If **this run** created the role and then stopped, fix the cause, run
  `DROP ROLE selahcue_prod;` as the admin, and run the file again.

Then set these in Coolify: `SQL_HOST` and `SQL_PORT` for the server, `SQL_DATABASE=selahcue_prod`,
`SQL_USER=selahcue_prod` and the password as `SQL_PASSWORD`.

The admin owns the database, so the application can create and change its own tables but cannot drop
the database. The script grants the role nothing in any other database.
PostgreSQL's defaults still let every role connect to a database that has not had `CONNECT` revoked
from `PUBLIC`, and create temporary tables there. In a database that keeps the `public` schema
permissions from before PostgreSQL 15, it can also create permanent ones. It cannot read existing
tables unless they were granted to everyone. Changing those defaults affects the other databases'
users, so it is not part of this setup.

**Reaching the server.** `localhost` inside a container is the container itself, so never use it as
`SQL_HOST`. For a database that is another Coolify resource, turn on **Connect to Predefined Network**
for this stack and use the database's container name. Do that only if you trust every resource on
that network: they can then reach this stack's API and Redis directly, without the Traefik rules.
Confirm from the API container that `redis` still resolves to this stack's own Redis. For any other
server, use an address the containers can reach, preferably private. If the firewall or
`pg_hba.conf` needs a new entry, allow only the production server's address, and only the
`selahcue_prod` role and database (`hostssl` with `scram-sha-256`). Do not add a broad rule.

**Existing resource.** Changing a running resource from one file to the other does not move its data.
Stop the API, worker and beat, take a dump, and restore it into the empty database **as
`selahcue_prod`**, so that the application owns its tables:

```sh
PGSSLMODE=require PGCHANNELBINDING=require \
  pg_restore --host=HOST --port=PORT --username=selahcue_prod --dbname=selahcue_prod \
  --no-owner --no-privileges --exit-on-error --single-transaction "$backup_file"
```

Run `python manage.py migrate --check` against it before switching.

## Error reporting

Sentry is off until `SENTRY_DSN` is set (runtime-only scope, like the other secrets above).
Compose passes `SENTRY_DSN`, `SENTRY_ENVIRONMENT` and `SENTRY_RELEASE` to every API process,
each defaulting to empty. Events are scrubbed of personal data before they leave the container.
What a report contains, the Sentry project settings to turn on, and the staging check are in
[docs/ops/DEPLOYMENT.md section 6e](../../docs/ops/DEPLOYMENT.md#6e-error-reporting-sentry--platform-api-and-desktop-app).

## Every later deploy

Each deploy runs `migrate` before the new `api`, `worker` and `beat` start. The previous release
keeps serving while the migration runs. That is fine for additive migrations. **For a release
that drops a column (docs/ops/DEPLOYMENT.md section 6d), stop the resource in Coolify first,
then deploy.** Take a database backup before any deploy that migrates.

Recheck the manual trigger policy and runtime-only secret scopes before the owner deploys
the recorded commit. `API_IMAGE`, `WEBSITE_IMAGE` and
`RELEASE_TAG` set the image references. The Compose build declarations remain active. Verify how
Coolify resolves the images and record the actual deployed digests.

## Beat schedules

For the account stack, leave both `SELAHCUE_BEAT_PROVIDER_PROVISIONING_ENABLED` and
`SELAHCUE_BEAT_PROVIDER_USAGE_ENABLED` unset or `0`. Compose passes them only to beat.
Beat retains the usage retention, licence revocation and expired credential jobs on `celery`.

Set either input to `1` only after verifying the matching dedicated worker
(`provider_provisioning` or `provider_usage`). To disable a sweep, set its input to `0`, recreate
beat and reconcile pending messages before stopping the consumer. Follow the
[verification and rollback procedure](../../DEPLOYMENT.md#scheduled-work).

## Backups

**External database (production):** Coolify does not back it up. Turn on automatic backups at the
database server or provider. Take manual dumps as `selahcue_prod` or a superuser: another admin
cannot read the application's tables. Also keep a copy off that server, and rehearse a restore as below.

**Built-in database (`docker-compose.prod.yml`):** it lives in this resource (`selahcue-pgdata`), not in
a Coolify-managed database. Add a
Coolify **Scheduled Task** on the `db` container that writes a dump to storage you mount for
backups, and ship it off the server encrypted:

```sh
pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" -Fc -f /backups/selahcue-$(date -u +%Y%m%dT%H%M%SZ).dump
```

Back up `SECRET_KEY` and the matching entitlement seed in restricted storage outside Coolify.
Rotating `SECRET_KEY` invalidates credential fingerprints. Rotate the entitlement signer only
with compatible client trust.

### Isolated restore rehearsal

Provision a disposable PostgreSQL instance and volume on an isolated rehearsal host. Use the
same PostgreSQL major version as production. Bind this instance to loopback on the rehearsal host.
Create a `selahcue_restore_rehearsal` login role and make it the owner of a new empty database
named `selahcue_restore_rehearsal`. Use rehearsal-only credentials and connection settings.
The drill runs entirely outside the production Coolify resource. Keep the live database and its
writers running during the drill.

From the rehearsal host, check the exact destination before restoring. For the sample
commands, the disposable instance listens on `127.0.0.1:55432`. Compare the reported host,
port, database and connected role with the rehearsal inventory. Verify that the listed owner
of the target database is `selahcue_restore_rehearsal`, the database is empty and the instance
uses the disposable volume. Stop if any check fails or if any live connection is possible.

```sh
psql -X --host=127.0.0.1 --port=55432 \
  --username=selahcue_restore_rehearsal --dbname=selahcue_restore_rehearsal \
  --command='\conninfo' --command='\list selahcue_restore_rehearsal'
```

Set `backup_file` to the path of the selected dump copied into protected rehearsal storage.
Restore into the empty database.

```sh
backup_file='/restore-rehearsal/approved-selahcue-backup.dump'
pg_restore --host=127.0.0.1 --port=55432 \
  --username=selahcue_restore_rehearsal --dbname=selahcue_restore_rehearsal \
  --exit-on-error --single-transaction --no-owner --no-privileges "$backup_file"
```

Verify the restored migration frontier and expected data. Record the recovery point and time,
then dispose of the instance, volume and protected backup copy according to the backup retention
policy. For a deliberate live recovery, follow the
[rollback procedure](../../DEPLOYMENT.md#backup-rollback-and-recovery).

## Rehearse locally

Use isolated data, broker and volumes and set a stop time before starting. Stop the rehearsal
stack at the end.

```bash
cd implementation
cp deploy/production.env.example deploy/production.env   # gitignored; fill in test values
docker compose -f docker-compose.prod.yml --env-file deploy/production.env up -d --wait
```

The app comes up without a proxy. To exercise the routing, run Traefik v3 on the project network
with `http`/`https` entrypoints and a `letsencrypt` resolver, the way Coolify does.

## Not handled by this stack

- **Edge rate limiting and log rules.** Before opening sign-up, configure per-IP protection on
  both public origins for reachable routes. Include `/graphql/account`, `POST /v1/sessions`,
  `POST /v1/activations:bound-with-session`, `POST /v1/activations:with-session` and the
  other device routes in the [ingress procedure](../../DEPLOYMENT.md#deploy-and-verify-the-platform).
  Check actual client IP and verify edge and nginx log exclusions with synthetic tokens.
- **Cloud roles.** The stack supplies the beat schedule inputs. Dedicated provider workers
  and their role-specific settings and mounts require deployment wiring. See
  [the public cloud boundary](../../DEPLOYMENT.md#public-cloud-boundary) for the open requirements.
- **Network isolation.** Coolify attaches every service to the resource network, which has
  outbound access. The web process only needs the database and Redis.
