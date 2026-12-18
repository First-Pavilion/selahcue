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
    assert.equal(stripUrl('https://s.app/docs?a=1#install'), 'https://s.app/docs')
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
    assert.match(src, /beforeSend: .*scrubEvent\(event\)/)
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

describe('error reporting with the real SDK and a fake transport', () => {
  test('init sends nothing by itself, has no session integration, and scrubs a thrown error', async () => {
    const Sentry = await import('@sentry/vue')
    const { buildOptions } = await import('../src/lib/errorReporting.ts')
    const sent: unknown[] = []
    const app = { config: {}, mixin() {}, use() {} } as never
    Sentry.init({
      ...buildOptions(app, 'https://k@o1.ingest.sentry.io/1', { mode: 'production', release: 'r1' }),
      transport: () => ({
        send: async (envelope: unknown) => {
          sent.push(envelope)
          return {}
        },
        flush: async () => true,
      }),
    } as never)
    const client = Sentry.getClient()!
    assert.equal(client.getIntegrationByName('BrowserSession'), undefined, 'no per-page-view session')
    assert.equal(client.getOptions().tracesSampleRate, 0)
    await client.flush(2000)
    assert.equal(sent.length, 0, 'init alone must not send anything')

    Sentry.captureException(new Error('bad token for pastor@church.org at /reset?token=SECRET'))
    await client.flush(2000)
    const text = JSON.stringify(sent)
    assert.ok(sent.length >= 1, 'the error is sent')
    for (const leaked of ['SECRET', 'pastor@church.org']) assert.ok(!text.includes(leaked), leaked)
    await client.close(0)
  })

  test('scrubbing covers contexts, tags, transaction, stack paths and over-deep values', () => {
    const out = scrubEvent({
      contexts: { culture: { note: 'mail a@b.co' } },
      tags: { page: '/reset?token=SECRET' },
      transaction: '/verify?token=SECRET',
      exception: { values: [{ value: 'x', stacktrace: { frames: [{ abs_path: 'https://s.app/a.js?v=SECRET' }] }, mechanism: { data: { m: 'a@b.co' } } } as never] },
      extra: { a: { b: { c: { d: { e: { f: { g: { h: { i: 'a@b.co' } } } } } } } } },
    })
    const json = JSON.stringify(out)
    for (const leaked of ['SECRET', 'a@b.co']) assert.ok(!json.includes(leaked), leaked)
  })

  test('text scrubbing catches bare pairs and encoded emails but leaves prose alone', () => {
    assert.equal(scrubText('x token=abc&uid=7'), 'x token=[Filtered]&uid=7')
    assert.equal(scrubText('pastor%40church.org'), '[email]')
    assert.equal(scrubText('see item#3'), 'see item#3')
    assert.equal(scrubText('GET x access_token=SECRET ok'), 'GET x access_token=[Filtered] ok')
  })

  test('scrubbing long inputs with no match stays fast (the scrubber runs on the page thread)', () => {
    const started = performance.now()
    for (const ch of ['x', 'a', '1', '.']) scrubText(ch.repeat(100_000))
    assert.ok(performance.now() - started < 500, 'scrubText must be linear on long runs')
  })
})
