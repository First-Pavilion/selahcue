import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test, { describe } from 'node:test'
import { scrubBreadcrumb, scrubEvent, scrubText, stripUrl } from '../src/lib/errorScrub.ts'

const read = (rel: string) => readFileSync(new URL(rel, import.meta.url), 'utf8')

describe('error report scrubbing', () => {
  test('a URL keeps its path and loses query, fragment and credentials', () => {
    assert.equal(stripUrl('https://selahcue.app/reset?token=SECRET#x'), 'https://selahcue.app/reset')
    assert.equal(stripUrl('/verify?token=SECRET'), '/verify')
    assert.equal(stripUrl('https://u:p@selahcue.app/a?b=c'), 'https://selahcue.app/a')
  })

  test('text loses emails, attached queries and fragments but keeps questions', () => {
    assert.equal(scrubText('failed for pastor@church.org'), 'failed for [email]')
    assert.equal(scrubText('GET /reset?token=SECRET failed'), 'GET /reset failed')
    assert.equal(scrubText('see /docs#install now'), 'see /docs now')
    assert.equal(scrubText('why did it fail ?'), 'why did it fail ?')
  })

  test('an event drops user, cookies, body, query and unlisted headers', () => {
    const out = scrubEvent({
      user: { email: 'a@b.co', ip_address: '1.2.3.4' },
      server_name: 'host',
      request: {
        url: 'https://selahcue.app/verify?token=SECRET',
        query_string: 'token=SECRET',
        cookies: { sid: 'x' },
        data: { password: 'hunter2' },
        headers: { Accept: '*/*', Cookie: 'sid=x', Authorization: 'Bearer y', 'User-Agent': 'UA' },
      },
      exception: { values: [{ value: 'bad token for a@b.co at /reset?token=SECRET' }] },
      extra: { note: 'mail a@b.co' },
    })
    const json = JSON.stringify(out)
    for (const leaked of ['SECRET', 'a@b.co', 'hunter2', 'Bearer', 'sid=x', '1.2.3.4']) assert.ok(!json.includes(leaked), leaked)
    assert.equal(out.request?.url, 'https://selahcue.app/verify')
    assert.deepEqual(out.request?.headers, { Accept: '*/*', 'User-Agent': 'UA' })
    assert.equal('user' in out, false)
  })

  test('navigation and fetch breadcrumbs lose their query strings', () => {
    const crumb = scrubBreadcrumb({ category: 'navigation', data: { from: '/a?x=1', to: '/reset?token=SECRET', url: '/graphql?q=1' }, message: 'to /reset?token=SECRET' })
    assert.ok(!JSON.stringify(crumb).includes('SECRET'))
    assert.deepEqual(crumb.data, { from: '/a', to: '/reset', url: '/graphql' })
  })
})

describe('error reporting wiring', () => {
  test('is off unless a DSN is baked in, and never imported statically', () => {
    const main = read('../src/main.ts')
    assert.match(main, /if \(sentryDsn\) \{\s*void import\('\.\/lib\/errorReporting\.ts'\)/)
    assert.doesNotMatch(main, /^import .*errorReporting/m)
    assert.doesNotMatch(main, /^import .*@sentry/m)
  })

  test('reports errors only: no tracing, replay, logs or default PII', () => {
    // Comments may name what is off; only the code is checked.
    const src = read('../src/lib/errorReporting.ts').replace(/\/\*[\s\S]*?\*\/|\/\/.*$/gm, '')
    assert.match(src, /userInfo: false/)
    assert.match(src, /cookies: false/)
    assert.match(src, /httpBodies: \[\]/)
    assert.match(src, /urlQueryParams: false/)
    assert.match(src, /tracesSampleRate: 0/)
    assert.match(src, /beforeSend: \(event\) => scrubEvent\(event\)/)
    assert.doesNotMatch(src, /replay|browserTracing|enableLogs|profil/i)
  })

  test('CSP allows only the one Sentry ingest host, in every place it is repeated', () => {
    const nginx = read('../nginx.conf')
    const policies = nginx.match(/add_header Content-Security-Policy "[^"]+"/g) ?? []
    assert.ok(policies.length >= 2)
    for (const policy of policies) {
      assert.match(policy, /connect-src 'self' https:\/\/o\d+\.ingest\.us\.sentry\.io;/)
      assert.doesNotMatch(policy, /\*/)
    }
  })

  test('the DSN is a build argument defaulting to empty, never a committed value', () => {
    const dockerfile = read('../Dockerfile')
    const compose = read('../../docker-compose.prod.yml')
    assert.match(dockerfile, /ARG VITE_SENTRY_DSN=""/)
    assert.match(compose, /VITE_SENTRY_DSN: \$\{MARKETING_SENTRY_DSN:-\}/)
    for (const file of [dockerfile, compose, read('../../deploy/production.env.example')]) {
      assert.doesNotMatch(file, /https:\/\/[0-9a-f]{32}@/)
    }
  })
})
