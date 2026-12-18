/**
 * What the marketing site's Sentry reports are allowed to contain.
 *
 * `/verify` and `/reset` are reached as `?token=<single-use credential>` (see
 * `auth/tokenParam.ts`), and the account pages hold a signed-in person's details, so an error
 * report must never carry a URL query, a fragment, a user, a cookie or a request body.
 * `scrubEvent` is the `beforeSend` hook and does not trust the SDK options to have kept
 * those out; `scrubBreadcrumb` is the same rule for the navigation and fetch trail.
 *
 * Pure and dependency-free (no `@sentry/*` import) so it runs under `node --test`, and so the
 * Sentry chunk is never needed just to reason about it. Behaviour mirrors the API's
 * `error_reporting.py` and `docs/ops/DEPLOYMENT.md` section 6e.
 */

export const FILTERED = '[Filtered]'
export const EMAIL_MARKER = '[email]'

// Bounded quantifiers: an unbounded local part is quadratic on a long run with no `@`.
const EMAIL_RE = /[A-Za-z0-9._%+-]{1,64}@[A-Za-z0-9-]{1,63}(?:\.[A-Za-z0-9-]{1,63}){0,8}\.[A-Za-z]{2,24}/g
// `?` glued to the text before it: keep what precedes it, drop the query (`/reset?token=...`).
const QUERY_RE = /(?<=\S)\?[^\s#"'<>)\]]+/g
// A credential-looking `name=value` pair even with no `?` in front (`token=abc&uid=7`).
const PAIR_RE = /\b[\w-]{0,32}(?:token|password|passwd|secret|key|code|auth|session)=[^\s&#"']+/gi
const ENCODED_AT_RE = /%40/gi

/**
 * Redact an email address (also percent-encoded), an attached query string and credential-looking
 * `name=value` pairs from free text. A `#word` is NOT touched here (`item#3` is prose); fragments
 * are removed from URLs by `stripUrl`.
 */
export function scrubText(text: string): string {
  return text
    .replace(ENCODED_AT_RE, '@')
    .replace(EMAIL_RE, EMAIL_MARKER)
    .replace(QUERY_RE, '')
    .replace(PAIR_RE, (m) => `${m.slice(0, m.indexOf('='))}=${FILTERED}`)
}

/** A URL reduced to origin and path: no query, no fragment, no credentials. */
export function stripUrl(url: string): string {
  try {
    const parsed = new URL(url, 'http://placeholder.invalid')
    const absolute = /^[a-z][a-z0-9+.-]*:/i.test(url)
    return absolute ? `${parsed.origin}${parsed.pathname}` : parsed.pathname
  } catch {
    return scrubText(url)
  }
}

/** Past the depth limit a value is dropped, not passed through unscrubbed. */
function scrubValue(value: unknown, depth: number): unknown {
  if (typeof value === 'string') return scrubText(value)
  if (value === null || typeof value !== 'object') return value
  if (depth <= 0) return FILTERED
  if (Array.isArray(value)) return value.map((item) => scrubValue(item, depth - 1))
  const out: Record<string, unknown> = {}
  for (const [key, inner] of Object.entries(value)) out[key] = scrubValue(inner, depth - 1)
  return out
}

interface BreadcrumbLike {
  message?: string
  data?: Record<string, unknown>
}

export function scrubBreadcrumb<T extends BreadcrumbLike>(crumb: T): T {
  const next: BreadcrumbLike = { ...crumb }
  if (typeof next.message === 'string') next.message = scrubText(next.message)
  if (next.data) {
    const data: Record<string, unknown> = {}
    for (const [key, value] of Object.entries(next.data)) {
      if (key === 'url' || key === 'from' || key === 'to') {
        data[key] = typeof value === 'string' ? stripUrl(value) : value
      } else {
        data[key] = scrubValue(value, 8)
      }
    }
    next.data = data
  }
  return next as T
}

interface EventLike {
  user?: unknown
  server_name?: unknown
  request?: { url?: string; query_string?: unknown; cookies?: unknown; data?: unknown; headers?: Record<string, string> }
  message?: string
  exception?: { values?: { value?: string }[] }
  breadcrumbs?: BreadcrumbLike[]
  extra?: Record<string, unknown>
  contexts?: Record<string, unknown>
  tags?: Record<string, unknown>
  transaction?: string
}

// Headers worth keeping for triage that identify no person; everything else is dropped.
const ALLOWED_HEADERS = new Set(['accept', 'user-agent'])

export function scrubEvent<T extends EventLike>(event: T): T {
  const next: EventLike = { ...event }
  delete next.user
  delete next.server_name
  if (next.request) {
    const request = { ...next.request }
    if (typeof request.url === 'string') request.url = stripUrl(request.url)
    delete request.query_string
    delete request.cookies
    delete request.data
    if (request.headers) {
      const headers: Record<string, string> = {}
      for (const [name, value] of Object.entries(request.headers)) {
        if (ALLOWED_HEADERS.has(name.toLowerCase())) headers[name] = value
      }
      request.headers = headers
    }
    next.request = request
  }
  if (typeof next.message === 'string') next.message = scrubText(next.message)
  // The whole exception (message, stack frames' paths, mechanism data), not just its message.
  if (next.exception) next.exception = scrubValue(next.exception, 8) as EventLike['exception']
  if (next.breadcrumbs) next.breadcrumbs = next.breadcrumbs.map((b) => scrubBreadcrumb(b))
  if (next.extra) next.extra = scrubValue(next.extra, 8) as Record<string, unknown>
  if (next.contexts) next.contexts = scrubValue(next.contexts, 8) as Record<string, unknown>
  if (next.tags) next.tags = scrubValue(next.tags, 8) as Record<string, unknown>
  if (typeof next.transaction === 'string') next.transaction = /^(\/|[a-z][a-z0-9+.-]*:)/i.test(next.transaction) ? stripUrl(next.transaction) : scrubText(next.transaction)
  return next as T
}
